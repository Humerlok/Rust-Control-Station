//! The simulator service against a fake SITL: this test executable starts itself again as the
//! "simulator" (the ignored test `fake_sitl_process`, enabled by `FAKE_SITL_PORT`), which listens
//! on TCP like `--serial0 tcp:0`, sends heartbeats and answers SIM_* parameter reads and writes.
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::Duration,
};

use control_station_link::{
    LinkManager, LinkState, SitlBinary, SitlConfig, SitlError, SitlService, SitlStartRequest,
    SitlState,
};
use control_station_mavlink::{
    dialect::{
        MavAutopilot, MavModeFlag, MavParamType, MavState, MavType, HEARTBEAT_DATA,
        PARAM_VALUE_DATA,
    },
    encode, MavHeader, MavMessage, MavlinkVersion, Parser,
};
use control_station_sitl::{Home, SitlPlatform};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{Mutex, Notify},
};

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rcs-sitl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn config(dir: PathBuf, port: u16, crash: bool) -> SitlConfig {
    let mut config = SitlConfig::new(dir);
    config.base_port = port;
    config.connect_timeout = Duration::from_secs(20);
    config.launcher = Arc::new(move |_program: &Path, args: &[String]| {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["fake_sitl_process", "--exact", "--ignored", "--nocapture"])
            .env("FAKE_SITL_PORT", port.to_string())
            .env("FAKE_SITL_ARGS", args.join(" "));
        if crash {
            command.env("FAKE_SITL_CRASH", "1");
        }
        command
    });
    config
}

fn request(binary: &Path) -> SitlStartRequest {
    SitlStartRequest {
        binary: SitlBinary::Custom {
            path: binary.display().to_string(),
        },
        frame: "octa-quad".into(),
        model_path: None,
        param_path: None,
        home: Home {
            lat: -15.78,
            lon: -47.93,
            alt: 1172.0,
            heading: 90.0,
        },
        speedup: 1.0,
        wipe: true,
        settings: BTreeMap::from([
            ("wind_speed".to_owned(), 7.0),
            ("batt_capacity".to_owned(), 20.0),
        ]),
    }
}

async fn wait_until(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn starts_connects_applies_settings_and_failures_then_stops() {
    let port = free_port();
    let dir = temp_dir("run");
    let link = LinkManager::new();
    let service = SitlService::new(link.clone(), config(dir.clone(), port, false));
    let exe = std::env::current_exe().unwrap();

    let status = service.start(request(&exe)).await.expect("start");
    assert_eq!(status.state, SitlState::Running);
    assert_eq!(link.link_info().state, LinkState::Connected);
    assert!(status.pid.is_some());
    assert_eq!(status.frame.as_deref(), Some("Octa-quad X (coaxial X8)"));

    // The boot settings were written as defaults files, and the command line names them.
    let defaults = dir.join("run").join("defaults");
    let sim = std::fs::read_to_string(defaults.join("rcs-sim.parm")).unwrap();
    assert!(sim.contains("SIM_WIND_SPD 7"), "{sim}");
    // A pack capacity is also the autopilot's (mAh), so its remaining % moves with the simulated pack.
    assert!(sim.contains("SIM_BATT_CAP_AH 20"), "{sim}");
    assert!(sim.contains("BATT_CAPACITY 20000"), "{sim}");
    assert!(sim.contains("SIM_OPOS_LAT -15.78"), "{sim}");
    assert!(defaults.join("copter-octaquad.parm").is_file());
    wait_until("the fake to print its arguments", || {
        service
            .log()
            .iter()
            .any(|l| l.contains("FAKE SITL ARGS -M octa-quad"))
    })
    .await;

    // After connecting, the service probes the SIM_ parameters and applies the settings.
    wait_until("the settings to be applied", || {
        service.status().values.get("SIM_WIND_SPD") == Some(&7.0)
    })
    .await;
    let status = service.status();
    // Every parameter the fake has is found despite its boot stall and short read queue, and
    // nothing else.
    let mut expected: Vec<String> = fake_params()
        .iter()
        .map(|(n, _)| n.to_string())
        .filter(|n| n.starts_with("SIM_"))
        .collect();
    expected.sort();
    assert_eq!(status.available, expected);
    assert!(!status.available.contains(&"SIM_GPS_DISABLE".to_owned()));

    wait_until("the capacity to reach the autopilot", || {
        service.status().values.get("BATT_CAPACITY") == Some(&20000.0)
    })
    .await;
    service.set_control("batt_capacity", 30.0).await.unwrap();
    assert_eq!(service.status().values["SIM_BATT_CAP_AH"], 30.0);
    assert_eq!(service.status().values["BATT_CAPACITY"], 30000.0);
    service.set_control("wind_dir", 270.0).await.unwrap();
    assert_eq!(service.status().values["SIM_WIND_DIR"], 270.0);
    assert!(matches!(
        service.set_control("gps_jam", 1.0).await,
        Err(SitlError::UnknownControl(_))
    ));
    // The vehicle has no SIM_BARO_FREEZE: the failure is not available on this "build".
    assert!(matches!(
        service.set_failure("baro_freeze", true, None).await,
        Err(SitlError::NotAvailable(_))
    ));

    // GPS loss uses the newest name the vehicle has, and switching it off restores the value.
    service.set_failure("gps_loss", true, None).await.unwrap();
    assert_eq!(service.status().values["SIM_GPS1_ENABLE"], 0.0);
    assert_eq!(service.status().failures[0].id, "gps_loss");
    service.set_failure("motor", true, Some(4.0)).await.unwrap();
    assert_eq!(service.status().values["SIM_ENGINE_FAIL"], 4.0);
    service.clear_failures().await.unwrap();
    let status = service.status();
    assert!(status.failures.is_empty());
    assert_eq!(status.values["SIM_GPS1_ENABLE"], 1.0);
    assert_eq!(status.values["SIM_ENGINE_FAIL"], 0.0);
    assert!(matches!(
        service.set_param("ARMING_CHECK", 0.0).await,
        Err(SitlError::NotSimParam(_))
    ));

    // The user disconnects (or connects elsewhere): nothing is written until the link is back.
    assert_eq!(service.status().link, Some(link.link_info().description));
    link.disconnect();
    assert!(matches!(
        service.set_control("wind_speed", 2.0).await,
        Err(SitlError::Detached)
    ));
    service.reconnect().await.expect("reconnect");
    assert_eq!(link.link_info().state, LinkState::Connected);
    wait_until("the vehicle after reconnecting", || {
        link.selected_vehicle().is_ok()
    })
    .await;
    service.set_control("wind_speed", 2.0).await.unwrap();
    assert_eq!(service.status().values["SIM_WIND_SPD"], 2.0);

    service.stop().await;
    let status = service.status();
    assert_eq!(status.state, SitlState::Idle);
    assert!(status.pid.is_none());
    assert_eq!(link.link_info().state, LinkState::Disconnected);
    assert!(matches!(
        service.set_control("wind_speed", 1.0).await,
        Err(SitlError::NotRunning) | Err(SitlError::NotAvailable(_))
    ));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_simulator_that_dies_reports_its_last_output() {
    let port = free_port();
    let dir = temp_dir("crash");
    let link = LinkManager::new();
    let service = SitlService::new(link.clone(), config(dir.clone(), port, true));
    let exe = std::env::current_exe().unwrap();

    let error = service.start(request(&exe)).await.unwrap_err();
    assert!(matches!(error, SitlError::Exited(_)), "{error}");
    let status = service.status();
    assert!(
        status
            .error
            .as_deref()
            .unwrap_or("")
            .contains("failed to load model"),
        "{:?}",
        status.error
    );
    assert!(status.pid.is_none());
    assert_eq!(link.link_info().state, LinkState::Disconnected);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn missing_files_and_unknown_frames_are_refused_before_starting() {
    let dir = temp_dir("refuse");
    let service = SitlService::new(LinkManager::new(), config(dir.clone(), free_port(), false));
    let mut bad = request(Path::new("Z:/no/such/ArduCopter.exe"));
    assert!(matches!(
        service.start(bad.clone()).await,
        Err(SitlError::Missing(_))
    ));
    bad.binary = SitlBinary::Custom {
        path: std::env::current_exe().unwrap().display().to_string(),
    };
    bad.frame = "dodecacopter".into();
    assert!(matches!(
        service.start(bad.clone()).await,
        Err(SitlError::UnknownFrame(_))
    ));
    bad.frame = "x".into();
    bad.model_path = Some("Z:/no/model.json".into());
    assert!(matches!(
        service.start(bad).await,
        Err(SitlError::Missing(_))
    ));
    assert_eq!(service.status().state, SitlState::Idle);
    let _ = std::fs::remove_dir_all(dir);
}

/// SITL on Linux refuses an absolute model path, so the model is staged in the simulator's working
/// folder and the command line carries only that name.
#[tokio::test(flavor = "multi_thread")]
async fn the_model_is_staged_in_the_working_folder_and_passed_by_name() {
    let port = free_port();
    let dir = temp_dir("staged");
    let models = temp_dir("staged-models");
    // A name with a space and a comma: nothing of the user's path may reach SITL.
    let original = models.join("my model, v2.json");
    std::fs::write(&original, r#"{"num_motors": 8}"#).unwrap();
    let service = SitlService::new(LinkManager::new(), config(dir.clone(), port, false));
    let exe = std::env::current_exe().unwrap();
    let mut req = request(&exe);
    req.model_path = Some(original.display().to_string());

    service.start(req).await.expect("start");
    let staged = dir.join("run").join("instance0").join("model.json");
    assert_eq!(
        std::fs::read_to_string(&staged).unwrap(),
        r#"{"num_motors": 8}"#
    );
    wait_until("the fake to print its arguments", || {
        service
            .log()
            .iter()
            .any(|l| l.contains("FAKE SITL ARGS -M octa-quad:model.json -O"))
    })
    .await;
    assert!(original.is_file(), "the user's file is left where it is");
    service.stop().await;
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(models);
}

#[tokio::test]
async fn windows_builds_download_every_file_and_are_then_cached() {
    let dir = temp_dir("download");
    let mut cfg = config(dir.clone(), free_port(), false);
    cfg.platform = SitlPlatform::Windows;
    let fetched = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = fetched.clone();
    cfg.downloader = Arc::new(move |url, dest, progress| {
        seen.lock().unwrap().push(url.to_owned());
        progress(0, Some(4));
        std::fs::write(dest, b"fake").map_err(|e| e.to_string())?;
        progress(4, Some(4));
        Ok(4)
    });
    let service = SitlService::new(LinkManager::new(), cfg);
    let catalog = service.catalog(false).await;
    assert_eq!(catalog.builds.len(), 3);
    assert!(catalog.builds.iter().all(|b| !b.cached));
    assert_eq!(catalog.frames.len(), 15);

    service.prepare("stable", false).await.unwrap();
    assert_eq!(fetched.lock().unwrap().len(), 11);
    assert!(fetched.lock().unwrap()[0].ends_with("CopterStable/ArduCopter.elf"));
    let catalog = service.catalog(false).await;
    assert!(
        catalog
            .builds
            .iter()
            .find(|b| b.build.id == "stable")
            .unwrap()
            .cached
    );
    // Cached: no second download.
    service.prepare("stable", false).await.unwrap();
    assert_eq!(fetched.lock().unwrap().len(), 11);
    assert!(dir.join("bin").join("stable").join("cygwin1.dll").is_file());
    assert!(matches!(
        service.prepare("4.5.7", false).await,
        Err(SitlError::UnknownBuild(_))
    ));
    let _ = std::fs::remove_dir_all(dir);
}

// ---- The fake simulator -------------------------------------------------------------------

/// Parameters this "build" lacks (an older name, and a failure it cannot simulate).
const FAKE_ABSENT: [&str; 2] = ["SIM_GPS_DISABLE", "SIM_BARO_FREEZE"];

/// Like a real build: every SIM_* parameter the page uses, except [`FAKE_ABSENT`].
fn fake_params() -> Vec<(&'static str, f32)> {
    let mut params = vec![
        ("SIM_WIND_DIR", 180.0),
        ("SIM_GPS1_ENABLE", 1.0),
        ("SIM_GPS1_NUMSATS", 10.0),
        ("SIM_SPEEDUP", 1.0),
        // The autopilot's own battery capacity (mAh), not a SIM_ parameter.
        ("BATT_CAPACITY", 3300.0),
    ];
    for name in control_station_sitl::all_params() {
        if !FAKE_ABSENT.contains(&name) && !params.iter().any(|(n, _)| *n == name) {
            params.push((name, 0.0));
        }
    }
    params
}

fn name_of(raw: &[u8]) -> String {
    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).into_owned()
}

#[test]
#[ignore = "only runs as the child process of the SITL tests"]
fn fake_sitl_process() {
    let Ok(port) = std::env::var("FAKE_SITL_PORT") else {
        return;
    };
    println!(
        "FAKE SITL ARGS {}",
        std::env::var("FAKE_SITL_ARGS").unwrap_or_default()
    );
    if std::env::var("FAKE_SITL_CRASH").is_ok() {
        println!("PANIC: failed to load model");
        std::process::exit(3);
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async move {
        let listener = TcpListener::bind(("127.0.0.1", port.parse::<u16>().unwrap()))
            .await
            .unwrap();
        // What SITL prints once it listens; the service waits for it instead of probing the port.
        println!("SERIAL0 on TCP port {port}");
        let params = Arc::new(Mutex::new(fake_params()));
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let params = params.clone();
            tokio::spawn(async move {
                let (mut reader, writer) = stream.into_split();
                let writer = Arc::new(Mutex::new(writer));
                let sequence = Arc::new(AtomicU8::new(0));
                let frame = {
                    let sequence = sequence.clone();
                    move |message: MavMessage| {
                        encode(
                            MavHeader {
                                system_id: 1,
                                component_id: 1,
                                sequence: sequence.fetch_add(1, Ordering::Relaxed),
                            },
                            &message,
                            MavlinkVersion::V2,
                        )
                    }
                };
                {
                    let (writer, frame) = (writer.clone(), frame.clone());
                    tokio::spawn(async move {
                        loop {
                            let heartbeat = MavMessage::HEARTBEAT(HEARTBEAT_DATA {
                                custom_mode: 0,
                                mavtype: MavType::MAV_TYPE_OCTOROTOR,
                                autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                                base_mode: MavModeFlag::empty(),
                                system_status: MavState::MAV_STATE_STANDBY,
                                mavlink_version: 3,
                            });
                            if writer
                                .lock()
                                .await
                                .write_all(&frame(heartbeat))
                                .await
                                .is_err()
                            {
                                return;
                            }
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    });
                }
                // Like ArduPilot: parameter reads wait in a queue of 20 (more are dropped) served in
                // order, and the booting firmware goes quiet for a while: here at first, and again
                // right after its first answer, so reads sent meanwhile pile up and answers arrive
                // late.
                let reads: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
                let reads_ready = Arc::new(Notify::new());
                {
                    let (reads, reads_ready) = (reads.clone(), reads_ready.clone());
                    let (writer, frame, params) = (writer.clone(), frame.clone(), params.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        let mut stalled_once = false;
                        loop {
                            let next = reads.lock().await.pop_front();
                            let Some(name) = next else {
                                reads_ready.notified().await;
                                continue;
                            };
                            let table = params.lock().await.clone();
                            let Some(index) = table.iter().position(|(n, _)| *n == name) else {
                                continue;
                            };
                            let (name, value) = table[index];
                            let message = MavMessage::PARAM_VALUE(PARAM_VALUE_DATA {
                                param_value: value,
                                param_count: table.len() as u16,
                                param_index: index as u16,
                                param_id: name.into(),
                                param_type: MavParamType::MAV_PARAM_TYPE_REAL32,
                            });
                            if writer
                                .lock()
                                .await
                                .write_all(&frame(message))
                                .await
                                .is_err()
                            {
                                return;
                            }
                            if !stalled_once {
                                stalled_once = true;
                                tokio::time::sleep(Duration::from_millis(2000)).await;
                            }
                            tokio::time::sleep(Duration::from_millis(2)).await;
                        }
                    });
                }
                let mut parser = Parser::new();
                let mut buf = [0u8; 2048];
                loop {
                    let Ok(n) = reader.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    for packet in parser.push(&buf[..n]) {
                        let reply = match &packet.message {
                            MavMessage::PARAM_REQUEST_READ(r) => {
                                let mut queue = reads.lock().await;
                                if queue.len() < 20 {
                                    queue.push_back(name_of(&r.param_id[..]));
                                    reads_ready.notify_one();
                                }
                                None
                            }
                            MavMessage::PARAM_SET(s) => {
                                let name = name_of(&s.param_id[..]);
                                let mut table = params.lock().await;
                                table.iter().position(|(n, _)| *n == name).map(|i| {
                                    table[i].1 = s.param_value;
                                    (i, table.clone())
                                })
                            }
                            _ => None,
                        };
                        if let Some((index, table)) = reply {
                            let (name, value) = table[index];
                            let message = MavMessage::PARAM_VALUE(PARAM_VALUE_DATA {
                                param_value: value,
                                param_count: table.len() as u16,
                                param_index: index as u16,
                                param_id: name.into(),
                                param_type: MavParamType::MAV_PARAM_TYPE_REAL32,
                            });
                            if writer
                                .lock()
                                .await
                                .write_all(&frame(message))
                                .await
                                .is_err()
                            {
                                return;
                            }
                        }
                    }
                }
            });
        }
    });
}
