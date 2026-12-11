//! Joystick service against a fake vehicle over UDP loopback and a fake input source the tests
//! drive by hand. Real time, with tolerant bounds (the service ticks every 50 ms).
#![allow(deprecated)] // the gimbal button sends the (superseded but widely implemented) DO_MOUNT_CONTROL
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use control_station_joystick::{
    AxisSource, ButtonAction, ButtonConfig, ChannelConfig, InputSnapshot, JoystickConfig,
};
use control_station_link::{
    ConnectionConfig, DeviceInfo, InputSource, JoystickService, LinkManager, ParamReader,
    ParamWriter, Timing,
};
use control_station_mavlink::{
    dialect::{
        MavAutopilot, MavCmd, MavModeFlag, MavResult, MavState, MavType, COMMAND_ACK_DATA,
        COMMAND_LONG_DATA, HEARTBEAT_DATA, MANUAL_CONTROL_DATA, RC_CHANNELS_OVERRIDE_DATA,
    },
    encode, MavHeader, MavMessage, MavlinkVersion, Parser,
};
use tokio::net::UdpSocket;

const DEVICE: &str = "Test Stick";
const ROLL: u32 = 1;
const PITCH: u32 = 2;
const THROTTLE: u32 = 3;

// ---- fake vehicle ----

struct Vehicle {
    received: Arc<Mutex<Vec<(Instant, MavMessage)>>>,
    /// Answer every command with DENIED instead of ACCEPTED.
    deny: Arc<AtomicBool>,
    /// Keep sending heartbeats.
    alive: Arc<AtomicBool>,
}

fn frame(system_id: u32, sequence: &AtomicU8, message: &MavMessage) -> Vec<u8> {
    encode(
        MavHeader {
            system_id,
            component_id: 1,
            sequence: sequence.fetch_add(1, Ordering::Relaxed),
        },
        message,
        MavlinkVersion::V2,
    )
}

fn heartbeat() -> MavMessage {
    MavMessage::HEARTBEAT(HEARTBEAT_DATA {
        custom_mode: 0,
        mavtype: MavType::MAV_TYPE_QUADROTOR,
        autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
        base_mode: MavModeFlag::empty(),
        system_status: MavState::MAV_STATE_STANDBY,
        mavlink_version: 3,
    })
}

impl Vehicle {
    /// `systems`: the system ids that send heartbeats (the first one is the one commands are
    /// acknowledged as).
    async fn start(gcs_port: u16, systems: &[u32]) -> Self {
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let target = format!("127.0.0.1:{gcs_port}");
        let vehicle = Self {
            received: Arc::new(Mutex::new(Vec::new())),
            deny: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(true)),
        };
        let sequence = Arc::new(AtomicU8::new(0));
        for system in systems.iter().copied() {
            let (tx, seq, target, alive) = (
                socket.clone(),
                sequence.clone(),
                target.clone(),
                vehicle.alive.clone(),
            );
            tokio::spawn(async move {
                loop {
                    if alive.load(Ordering::Relaxed) {
                        tx.send_to(&frame(system, &seq, &heartbeat()), &target)
                            .await
                            .ok();
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            });
        }
        let first = systems[0];
        let (rx, log, deny) = (socket, vehicle.received.clone(), vehicle.deny.clone());
        tokio::spawn(async move {
            let mut parser = Parser::new();
            let mut buf = [0u8; 2048];
            while let Ok(n) = rx.recv(&mut buf).await {
                for packet in parser.push(&buf[..n]) {
                    if let MavMessage::COMMAND_LONG(c) = &packet.message {
                        let result = if deny.load(Ordering::Relaxed) {
                            MavResult::MAV_RESULT_DENIED
                        } else {
                            MavResult::MAV_RESULT_ACCEPTED
                        };
                        let ack = MavMessage::COMMAND_ACK(COMMAND_ACK_DATA {
                            command: c.command,
                            result,
                            ..COMMAND_ACK_DATA::default()
                        });
                        rx.send_to(&frame(first, &sequence, &ack), &target)
                            .await
                            .ok();
                    }
                    log.lock().unwrap().push((Instant::now(), packet.message));
                }
            }
        });
        vehicle
    }

    fn overrides(&self) -> Vec<(Instant, RC_CHANNELS_OVERRIDE_DATA)> {
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(at, m)| match m {
                MavMessage::RC_CHANNELS_OVERRIDE(o) => Some((*at, o.clone())),
                _ => None,
            })
            .collect()
    }

    fn manuals(&self) -> Vec<MANUAL_CONTROL_DATA> {
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(_, m)| match m {
                MavMessage::MANUAL_CONTROL(c) => Some(c.clone()),
                _ => None,
            })
            .collect()
    }

    fn command_longs(&self, command: MavCmd) -> Vec<COMMAND_LONG_DATA> {
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(_, m)| match m {
                MavMessage::COMMAND_LONG(c) if c.command == command => Some(c.clone()),
                _ => None,
            })
            .collect()
    }
}

fn is_release(o: &RC_CHANNELS_OVERRIDE_DATA) -> bool {
    o.chan1_raw == 0 && o.chan8_raw == 0 && o.chan9_raw == 65_534 && o.chan18_raw == 65_534
}

async fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let start = tokio::time::Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn pause(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

// ---- fake input ----

struct FakeState {
    present: bool,
    snapshot: InputSnapshot,
    /// While set, the reading's freshness time stops at this instant (a dead reader).
    frozen: Option<Instant>,
}

#[derive(Clone)]
struct FakeInput {
    state: Arc<Mutex<FakeState>>,
}

impl FakeInput {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState {
                present: true,
                snapshot: InputSnapshot::default(),
                frozen: None,
            })),
        }
    }

    fn axes(&self, axes: &[(u32, f32)]) {
        self.state.lock().unwrap().snapshot.axes = axes.iter().copied().collect::<BTreeMap<_, _>>();
    }

    fn buttons(&self, buttons: &[u32]) {
        self.state.lock().unwrap().snapshot.buttons = buttons.iter().copied().collect();
    }

    fn present(&self, present: bool) {
        self.state.lock().unwrap().present = present;
    }

    fn freeze(&self, frozen: bool) {
        self.state.lock().unwrap().frozen = frozen.then(Instant::now);
    }
}

impl InputSource for FakeInput {
    fn devices(&self) -> Vec<DeviceInfo> {
        if !self.state.lock().unwrap().present {
            return Vec::new();
        }
        vec![DeviceInfo {
            name: DEVICE.into(),
            axis_codes: vec![ROLL, PITCH, THROTTLE],
            button_codes: vec![0, 1, 2, 3, 4],
        }]
    }

    fn snapshot(&self, device: &str) -> Option<(InputSnapshot, Instant)> {
        let state = self.state.lock().unwrap();
        (state.present && device == DEVICE).then(|| {
            (
                state.snapshot.clone(),
                state.frozen.unwrap_or_else(Instant::now),
            )
        })
    }
}

// ---- rig ----

struct Rig {
    link: LinkManager,
    service: JoystickService,
    vehicle: Vehicle,
    input: FakeInput,
    writes: Arc<Mutex<Vec<(String, f64)>>>,
    params: Arc<Mutex<BTreeMap<String, f64>>>,
}

async fn rig_with(systems: &[u32], heartbeat_timeout: Duration) -> Rig {
    let link = LinkManager::with_timing(Timing {
        heartbeat_timeout,
        ..Timing::default()
    });
    link.connect(ConnectionConfig::Udp { port: 0 })
        .await
        .unwrap();
    let vehicle = Vehicle::start(link.local_port().unwrap(), systems).await;
    wait_until("vehicle", || link.telemetry().connected).await;
    let writes = Arc::new(Mutex::new(Vec::new()));
    let log = writes.clone();
    let writer: ParamWriter = Arc::new(move |name, value| {
        let log = log.clone();
        Box::pin(async move {
            log.lock().unwrap().push((name, value));
            Ok(value)
        })
    });
    let params = Arc::new(Mutex::new(BTreeMap::new()));
    let table = params.clone();
    let reader: ParamReader = Arc::new(move |name| table.lock().unwrap().get(name).copied());
    let input = FakeInput::new();
    let service = JoystickService::new(link.clone(), writer, Box::new(input.clone()))
        .with_param_reader(reader);
    let runner = service.clone();
    tokio::spawn(async move { runner.run().await });
    Rig {
        link,
        service,
        vehicle,
        input,
        writes,
        params,
    }
}

async fn rig() -> Rig {
    rig_with(&[1], Duration::from_secs(5)).await
}

fn axis(code: u32) -> ChannelConfig {
    ChannelConfig {
        source: AxisSource::Axis { code },
        reverse: false,
        expo: 0,
    }
}

fn base_config() -> JoystickConfig {
    let mut config = JoystickConfig {
        device: Some(DEVICE.into()),
        ..JoystickConfig::default()
    };
    config.channels[0] = axis(ROLL);
    config.channels[2] = axis(THROTTLE);
    config
}

fn button(code: u32, action: ButtonAction) -> ButtonConfig {
    ButtonConfig {
        button: Some(code),
        action,
    }
}

// ---- tests ----

#[tokio::test]
async fn overrides_carry_the_mixed_values_at_about_20_hz_and_ignore_unmapped_channels() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, -1.0)]);
    let mut config = base_config();
    config.channels[4].source = AxisSource::Pass;
    rig.service.start(config).unwrap();
    pause(1100).await;
    let frames = rig.vehicle.overrides();
    assert!(
        (15..=25).contains(&frames.len()),
        "{} override frames in 1.1 s",
        frames.len()
    );
    for (_, o) in &frames {
        assert_eq!((o.target_system, o.target_component), (1, 1));
        assert_eq!(o.chan1_raw, 1750, "roll at half deflection");
        assert_eq!(o.chan3_raw, 1000, "throttle at the bottom");
        assert_eq!(o.chan5_raw, 1500, "pass = trim");
        // Unmapped: ignore, never 0 (which would release the channel to the radio).
        for ignored in [
            o.chan2_raw,
            o.chan4_raw,
            o.chan6_raw,
            o.chan7_raw,
            o.chan8_raw,
        ] {
            assert_eq!(ignored, 65_535);
        }
        for ignored in [o.chan9_raw, o.chan12_raw, o.chan17_raw, o.chan18_raw] {
            assert_eq!(ignored, 0);
        }
    }
    // The UI sees the same values.
    let state = rig.service.status();
    assert!(state.running && !state.stale);
    assert_eq!(state.message, "Joystick active");
    assert_eq!(
        (state.channels[0], state.channels[1], state.channels[2]),
        (1750, 0, 1000)
    );
    assert_eq!(state.device.as_deref(), Some(DEVICE));
    rig.service.stop();
}

#[tokio::test]
async fn stopping_sends_a_release_burst_and_then_nothing() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 1.0), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    pause(300).await;
    rig.service.stop();
    assert!(!rig.service.status().running);
    assert_eq!(rig.service.status().message, "Joystick stopped");
    pause(400).await;
    let frames = rig.vehicle.overrides();
    let releases: Vec<_> = frames.iter().filter(|(_, o)| is_release(o)).collect();
    assert_eq!(releases.len(), 5, "a burst of 5 release frames");
    // The burst is the end of the stream and spaced ~20 ms.
    assert!(frames[frames.len() - 5..]
        .iter()
        .all(|(_, o)| is_release(o)));
    let span = releases[4].0.duration_since(releases[0].0);
    assert!(
        span >= Duration::from_millis(60) && span <= Duration::from_millis(300),
        "burst spans {span:?}"
    );
    let count = frames.len();
    pause(300).await;
    assert_eq!(
        rig.vehicle.overrides().len(),
        count,
        "nothing after the burst"
    );
}

#[tokio::test]
async fn a_second_start_does_not_double_the_stream() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    rig.service.start(base_config()).unwrap();
    pause(1000).await;
    let count = rig.vehicle.overrides().len();
    assert!((15..=25).contains(&count), "{count} frames");
}

#[tokio::test]
async fn stale_input_releases_once_and_resumes_by_itself() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    pause(300).await;

    rig.input.freeze(true);
    pause(700).await;
    let state = rig.service.status();
    assert!(state.running && state.stale);
    assert_eq!(state.message, "Released: input lost");
    let releases = || {
        rig.vehicle
            .overrides()
            .iter()
            .filter(|(_, o)| is_release(o))
            .count()
    };
    assert_eq!(releases(), 5, "released once per episode, as a burst");
    let during = rig.vehicle.overrides().len();
    pause(400).await;
    assert_eq!(
        rig.vehicle.overrides().len(),
        during,
        "the last stick value is not repeated"
    );

    rig.input.freeze(false);
    wait_until("resume", || {
        rig.vehicle.overrides().len() > during && !rig.service.status().stale
    })
    .await;
    assert_eq!(releases(), 5, "no further releases after resuming");
    let last = rig.vehicle.overrides().last().cloned().unwrap().1;
    assert_eq!(last.chan1_raw, 1750);
    rig.service.stop();
}

#[tokio::test]
async fn an_unfocused_window_counts_as_stale_input() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    pause(200).await;
    let before_focus = rig.vehicle.overrides().len();
    rig.service.set_input_focus(false);
    wait_until("stale", || rig.service.status().stale).await;
    assert_eq!(rig.service.status().message, "Released: window lost focus");
    pause(300).await;
    let count = rig.vehicle.overrides().len();
    let burst = rig.vehicle.overrides().split_off(before_focus);
    assert!(burst.iter().filter(|(_, o)| is_release(o)).count() >= 5);
    pause(300).await;
    assert_eq!(rig.vehicle.overrides().len(), count);
    rig.service.set_input_focus(true);
    wait_until("resume", || {
        !rig.service.status().stale && rig.vehicle.overrides().len() > count
    })
    .await;
    rig.service.stop();
}

#[tokio::test]
async fn losing_the_joystick_releases_and_stops() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    pause(200).await;
    rig.input.present(false);
    wait_until("stopped", || !rig.service.status().running).await;
    assert_eq!(
        rig.service.status().message,
        "Released: joystick disconnected"
    );
    wait_until("release burst", || {
        rig.vehicle
            .overrides()
            .iter()
            .filter(|(_, o)| is_release(o))
            .count()
            == 5
    })
    .await;
}

#[tokio::test]
async fn losing_the_vehicle_releases_and_stops() {
    let rig = rig_with(&[1], Duration::from_millis(600)).await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    pause(200).await;
    rig.vehicle.alive.store(false, Ordering::Relaxed);
    wait_until("stopped", || !rig.service.status().running).await;
    assert_eq!(rig.service.status().message, "Released: vehicle lost");
    wait_until("release burst", || {
        rig.vehicle
            .overrides()
            .iter()
            .filter(|(_, o)| is_release(o))
            .count()
            == 5
    })
    .await;
    // And nothing more is sent without a vehicle.
    let count = rig.vehicle.overrides().len();
    pause(300).await;
    assert_eq!(rig.vehicle.overrides().len(), count);
}

#[tokio::test]
async fn disconnecting_the_link_stops_the_service() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    pause(200).await;
    rig.link.disconnect();
    wait_until("stopped", || !rig.service.status().running).await;
    assert_eq!(rig.service.status().message, "Released: link lost");
    let error = rig.service.start(base_config()).unwrap_err();
    assert_eq!(error.to_string(), "no vehicle connected");
}

#[tokio::test]
async fn changing_the_vehicle_releases_the_one_that_was_overridden() {
    let rig = rig_with(&[1, 2], Duration::from_secs(5)).await;
    wait_until("two vehicles", || rig.link.telemetry().vehicles.len() == 2).await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, 0.0)]);
    let (selected, _) = rig.link.selected_vehicle().unwrap();
    let other = rig
        .link
        .telemetry()
        .vehicles
        .iter()
        .map(|v| (v.system_id, v.component_id))
        .find(|(system, _)| *system != selected.system_id)
        .unwrap();
    rig.service.start(base_config()).unwrap();
    pause(200).await;
    rig.link
        .select_vehicle(control_station_vehicle_state::VehicleId {
            system_id: other.0,
            component_id: other.1,
        });
    wait_until("stopped", || !rig.service.status().running).await;
    assert_eq!(rig.service.status().message, "Released: vehicle changed");
    wait_until("release burst", || {
        rig.vehicle
            .overrides()
            .iter()
            .filter(|(_, o)| is_release(o))
            .count()
            == 5
    })
    .await;
    for (_, o) in rig.vehicle.overrides() {
        assert_eq!(
            o.target_system, selected.system_id,
            "nothing is sent to the vehicle that was not overridden"
        );
    }
}

#[tokio::test]
async fn start_is_refused_without_a_vehicle_a_device_or_with_a_missing_one() {
    // No link at all.
    let link = LinkManager::new();
    let input = FakeInput::new();
    let writer: ParamWriter = Arc::new(|_, v| Box::pin(async move { Ok(v) }));
    let service = JoystickService::new(link, writer, Box::new(input));
    let error = service.start(base_config()).unwrap_err();
    assert_eq!(error.to_string(), "no vehicle connected");
    assert!(!service.status().running);

    let rig = rig().await;
    let mut none = base_config();
    none.device = None;
    assert_eq!(
        rig.service.start(none).unwrap_err().to_string(),
        "no joystick selected"
    );
    let mut unknown = base_config();
    unknown.device = Some("Nope".into());
    assert_eq!(
        rig.service.start(unknown).unwrap_err().to_string(),
        "joystick not found"
    );
    rig.input.present(false);
    assert_eq!(
        rig.service.start(base_config()).unwrap_err().to_string(),
        "joystick not found"
    );
    assert!(!rig.service.status().running);
    pause(300).await;
    assert!(
        rig.vehicle.overrides().is_empty(),
        "a refused start sends nothing"
    );
}

/// A DataFlash log with one ATT record: enough for the replay to start and report a vehicle.
fn tiny_log() -> Vec<u8> {
    fn fmt(kind: u8, length: u8, name: &str, format: &str, labels: &str) -> Vec<u8> {
        let mut out = vec![0xA3, 0x95, 128, kind, length];
        for (text, size) in [(name, 4), (format, 16), (labels, 64)] {
            let mut bytes = text.as_bytes().to_vec();
            bytes.resize(size, 0);
            out.extend(bytes);
        }
        out
    }
    let mut log = fmt(128, 89, "FMT", "BBnNZ", "Type,Length,Name,Format,Columns");
    log.extend(fmt(129, 23, "ATT", "Qfff", "TimeUS,Roll,Pitch,Yaw"));
    log.extend([0xA3, 0x95, 129]);
    log.extend(1_000_000u64.to_le_bytes());
    for value in [1.0f32, 2.0, 3.0] {
        log.extend(value.to_le_bytes());
    }
    log
}

#[tokio::test]
async fn start_is_refused_on_a_log_replay() {
    let path = std::env::temp_dir().join(format!("joystick-replay-{}.BIN", std::process::id()));
    std::fs::write(&path, tiny_log()).unwrap();
    let link = LinkManager::new();
    link.connect(ConnectionConfig::Replay {
        path: path.display().to_string(),
        speed: Some(1.0),
    })
    .await
    .unwrap();
    wait_until("replayed vehicle", || link.telemetry().connected).await;
    assert!(link.replay_status().is_some());
    let writer: ParamWriter = Arc::new(|_, v| Box::pin(async move { Ok(v) }));
    let service = JoystickService::new(link, writer, Box::new(FakeInput::new()));
    let error = service.start(base_config()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "joystick control is not available on a log replay"
    );
    assert!(!service.status().running);
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn an_axis_that_has_not_reported_is_ignored_and_the_user_is_told() {
    let rig = rig().await;
    // The throttle never reported: it must not go out as a centred (climbing) value.
    rig.input.axes(&[(ROLL, 0.0)]);
    rig.service.start(base_config()).unwrap();
    pause(300).await;
    let (_, last) = rig.vehicle.overrides().last().cloned().unwrap();
    assert_eq!(last.chan1_raw, 1500);
    assert_eq!(last.chan3_raw, 65_535);
    assert!(rig
        .service
        .status()
        .message
        .contains("Move each mapped axis"));
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, -1.0)]);
    wait_until("throttle controlled", || {
        rig.vehicle
            .overrides()
            .last()
            .is_some_and(|(_, o)| o.chan3_raw == 1000)
    })
    .await;
    assert_eq!(rig.service.status().message, "Joystick active");
    rig.service.stop();
}

#[tokio::test]
async fn ranges_come_from_the_parameter_cache_and_profile_updates_apply_live() {
    let rig = rig().await;
    {
        let mut params = rig.params.lock().unwrap();
        params.insert("RC1_MIN".into(), 1100.0);
        params.insert("RC1_MAX".into(), 1900.0);
        params.insert("RC1_TRIM".into(), 1500.0);
    }
    rig.input.axes(&[(ROLL, 1.0), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    wait_until("vehicle range", || {
        rig.vehicle
            .overrides()
            .last()
            .is_some_and(|(_, o)| o.chan1_raw == 1900)
    })
    .await;
    // Reverse it live.
    let mut config = base_config();
    config.channels[0].reverse = true;
    rig.service.update(config);
    wait_until("reversed", || {
        rig.vehicle
            .overrides()
            .last()
            .is_some_and(|(_, o)| o.chan1_raw == 1100)
    })
    .await;
    rig.service.stop();
}

#[tokio::test]
async fn buttons_run_their_actions_once_per_press() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, 0.0)]);
    // Button 4 is already held when the service starts: it must not fire.
    rig.input.buttons(&[4]);
    let mut config = base_config();
    config.buttons[0] = button(0, ButtonAction::Arm);
    config.buttons[1] = button(1, ButtonAction::SetRelay { relay: 2.0 });
    config.buttons[2] = button(
        2,
        ButtonAction::SetServo {
            servo: 9.0,
            pwm: 1900.0,
        },
    );
    config.buttons[3] = button(
        3,
        ButtonAction::ChangeMode {
            mode: "Loiter".into(),
        },
    );
    config.buttons[4] = button(4, ButtonAction::Disarm);
    rig.service.start(config).unwrap();
    pause(300).await;
    assert!(rig
        .vehicle
        .command_longs(MavCmd::MAV_CMD_COMPONENT_ARM_DISARM)
        .is_empty());

    rig.input.buttons(&[0, 4]);
    wait_until("arm", || {
        !rig.vehicle
            .command_longs(MavCmd::MAV_CMD_COMPONENT_ARM_DISARM)
            .is_empty()
    })
    .await;
    // Held for a while: still one command, no force.
    pause(400).await;
    let arms = rig
        .vehicle
        .command_longs(MavCmd::MAV_CMD_COMPONENT_ARM_DISARM);
    assert_eq!(arms.len(), 1);
    assert_eq!((arms[0].param1, arms[0].param2), (1.0, 0.0));

    // Relay: on at press, off at release.
    rig.input.buttons(&[1]);
    wait_until("relay on", || {
        !rig.vehicle
            .command_longs(MavCmd::MAV_CMD_DO_SET_RELAY)
            .is_empty()
    })
    .await;
    rig.input.buttons(&[]);
    wait_until("relay off", || {
        rig.vehicle
            .command_longs(MavCmd::MAV_CMD_DO_SET_RELAY)
            .len()
            == 2
    })
    .await;
    let relays = rig.vehicle.command_longs(MavCmd::MAV_CMD_DO_SET_RELAY);
    assert_eq!((relays[0].param1, relays[0].param2), (2.0, 1.0));
    assert_eq!((relays[1].param1, relays[1].param2), (2.0, 0.0));

    // Servo and mode: press only (releasing does nothing).
    rig.input.buttons(&[2]);
    wait_until("servo", || {
        !rig.vehicle
            .command_longs(MavCmd::MAV_CMD_DO_SET_SERVO)
            .is_empty()
    })
    .await;
    rig.input.buttons(&[3]);
    wait_until("mode", || {
        !rig.vehicle
            .command_longs(MavCmd::MAV_CMD_DO_SET_MODE)
            .is_empty()
    })
    .await;
    rig.input.buttons(&[]);
    pause(300).await;
    let servo = rig.vehicle.command_longs(MavCmd::MAV_CMD_DO_SET_SERVO);
    assert_eq!(servo.len(), 1);
    assert_eq!((servo[0].param1, servo[0].param2), (9.0, 1900.0));
    let modes = rig.vehicle.command_longs(MavCmd::MAV_CMD_DO_SET_MODE);
    assert_eq!(modes.len(), 1);
    assert_eq!((modes[0].param1, modes[0].param2), (1.0, 5.0), "Loiter");
    assert_eq!(
        rig.vehicle
            .command_longs(MavCmd::MAV_CMD_COMPONENT_ARM_DISARM)
            .len(),
        1,
        "the held Disarm button never fired"
    );
    // The overrides kept flowing the whole time.
    assert!(rig.service.status().running);
    rig.service.stop();
}

#[tokio::test]
async fn takeoff_switches_to_guided_first_and_other_actions_use_their_builders() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, 0.0)]);
    let mut config = base_config();
    config.buttons[0] = button(0, ButtonAction::TakeOff { altitude: 10.0 });
    config.buttons[1] = button(1, ButtonAction::DigicamControl);
    config.buttons[2] = button(2, ButtonAction::MountControl0);
    config.buttons[3] = button(
        3,
        ButtonAction::RepeatServo {
            servo: 8.0,
            pwm: 1800.0,
            repeat: 3.0,
            delay_ms: 500.0,
        },
    );
    rig.service.start(config).unwrap();
    pause(200).await;
    rig.input.buttons(&[0]);
    wait_until("takeoff", || {
        !rig.vehicle
            .command_longs(MavCmd::MAV_CMD_NAV_TAKEOFF)
            .is_empty()
    })
    .await;
    let mode = rig.vehicle.command_longs(MavCmd::MAV_CMD_DO_SET_MODE);
    assert_eq!(mode[0].param2, 4.0, "Guided");
    assert_eq!(
        rig.vehicle.command_longs(MavCmd::MAV_CMD_NAV_TAKEOFF)[0].param7,
        10.0
    );
    rig.input.buttons(&[1]);
    wait_until("digicam", || {
        !rig.vehicle
            .command_longs(MavCmd::MAV_CMD_DO_DIGICAM_CONTROL)
            .is_empty()
    })
    .await;
    rig.input.buttons(&[2]);
    wait_until("mount", || {
        !rig.vehicle
            .command_longs(MavCmd::MAV_CMD_DO_MOUNT_CONTROL)
            .is_empty()
    })
    .await;
    rig.input.buttons(&[3]);
    wait_until("repeat servo", || {
        !rig.vehicle
            .command_longs(MavCmd::MAV_CMD_DO_REPEAT_SERVO)
            .is_empty()
    })
    .await;
    let repeat = &rig.vehicle.command_longs(MavCmd::MAV_CMD_DO_REPEAT_SERVO)[0];
    assert_eq!(
        (repeat.param1, repeat.param2, repeat.param3, repeat.param4),
        (8.0, 1800.0, 3.0, 0.5),
        "milliseconds become the seconds MAVLink wants"
    );
    rig.service.stop();
}

#[tokio::test]
async fn mount_and_gimbal_buttons_use_the_parameters_or_say_why_not() {
    let rig = rig().await;
    {
        let mut params = rig.params.lock().unwrap();
        params.insert("MNT_STAB_PAN".into(), 1.0);
        params.insert("MNT_DEFLT_MODE".into(), 0.0);
    }
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, 0.0)]);
    let mut config = base_config();
    config.buttons[0] = button(0, ButtonAction::MountMode { mode: 3.0 });
    config.buttons[1] = button(1, ButtonAction::TogglePanStab);
    config.buttons[2] = button(2, ButtonAction::GimbalPntTrack);
    rig.service.start(config).unwrap();
    pause(200).await;
    rig.input.buttons(&[0]);
    wait_until("mount mode", || !rig.writes.lock().unwrap().is_empty()).await;
    rig.input.buttons(&[1]);
    wait_until("toggle", || rig.writes.lock().unwrap().len() == 2).await;
    rig.input.buttons(&[2]);
    wait_until("gimbal note", || {
        rig.service.status().message.contains("gimbal")
    })
    .await;
    let writes = rig.writes.lock().unwrap().clone();
    assert_eq!(writes[0], ("MNT_DEFLT_MODE".to_owned(), 3.0));
    assert_eq!(writes[1], ("MNT_STAB_PAN".to_owned(), 0.0));
    assert!(
        rig.service.status().running,
        "a failed action never stops the loop"
    );
    rig.service.stop();
}

#[tokio::test]
async fn the_mount_mode_parameter_is_never_guessed() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, 0.0)]);
    let mut config = base_config();
    config.buttons[0] = button(0, ButtonAction::MountMode { mode: 3.0 });
    rig.service.start(config).unwrap();
    pause(200).await;
    rig.input.buttons(&[0]);
    wait_until("explanation", || {
        rig.service
            .status()
            .message
            .contains("download the parameters")
    })
    .await;
    assert!(rig.writes.lock().unwrap().is_empty(), "nothing was written");
    // With the newer parameter known, that one is written.
    rig.params
        .lock()
        .unwrap()
        .insert("MNT1_DEFLT_MODE".into(), 0.0);
    rig.params.lock().unwrap().insert("MNT_MODE".into(), 0.0);
    rig.input.buttons(&[]);
    pause(100).await;
    rig.input.buttons(&[0]);
    wait_until("write", || !rig.writes.lock().unwrap().is_empty()).await;
    assert_eq!(rig.writes.lock().unwrap()[0].0, "MNT1_DEFLT_MODE");
    rig.service.stop();
}

#[tokio::test]
async fn a_channel_that_leaves_the_profile_is_released_not_left_holding() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, 0.0)]);
    rig.service.start(base_config()).unwrap();
    pause(300).await;
    let before = rig.vehicle.overrides().len();
    // Channel 1 drops out of the profile while running.
    let mut config = base_config();
    config.channels[0].source = AxisSource::None;
    rig.service.update(config);
    pause(500).await;
    let frames = rig.vehicle.overrides().split_off(before);
    // A few frames hand channel 1 back to the radio (0), the others keep going...
    let released: Vec<_> = frames.iter().filter(|(_, o)| o.chan1_raw == 0).collect();
    assert_eq!(released.len(), 5, "channel 1 is released for 5 frames");
    assert!(released
        .iter()
        .all(|(_, o)| o.chan3_raw == 1500 && o.chan9_raw == 0));
    // ...and afterwards it is plain "ignore" again.
    assert_eq!(frames.last().unwrap().1.chan1_raw, 65_535);
    assert_eq!(frames.last().unwrap().1.chan3_raw, 1500);
    rig.service.stop();
}

#[tokio::test]
async fn a_failed_action_is_reported_and_the_overrides_keep_flowing() {
    let rig = rig().await;
    rig.vehicle.deny.store(true, Ordering::Relaxed);
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, 0.0)]);
    let mut config = base_config();
    config.buttons[0] = button(0, ButtonAction::Arm);
    rig.service.start(config).unwrap();
    pause(200).await;
    rig.input.buttons(&[0]);
    wait_until("denial note", || {
        rig.service
            .status()
            .message
            .to_lowercase()
            .contains("denied")
    })
    .await;
    let before = rig.vehicle.overrides().len();
    pause(300).await;
    assert!(
        rig.vehicle.overrides().len() >= before + 4,
        "overrides kept flowing while the action waited"
    );
    assert!(rig.service.status().running);
    rig.service.stop();
}

#[tokio::test]
async fn a_button_axis_moves_its_channel_on_press_and_release() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, 0.0)]);
    let mut config = base_config();
    config.channels[5].source = AxisSource::ButtonAxis0;
    config.buttons[0] = button(
        0,
        ButtonAction::ButtonAxis0 {
            min: 1000.0,
            max: 2000.0,
        },
    );
    rig.service.start(config).unwrap();
    pause(200).await;
    assert_eq!(rig.vehicle.overrides().last().unwrap().1.chan6_raw, 1500);
    rig.input.buttons(&[0]);
    wait_until("max", || {
        rig.vehicle.overrides().last().unwrap().1.chan6_raw == 2000
    })
    .await;
    rig.input.buttons(&[]);
    wait_until("min", || {
        rig.vehicle.overrides().last().unwrap().1.chan6_raw == 1000
    })
    .await;
    rig.service.stop();
}

#[tokio::test]
async fn manual_control_mode_sends_manual_control_frames_and_a_neutral_one_on_stop() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, 1.0)]);
    let mut config = base_config();
    config.manual_control = true;
    config.buttons[1] = button(1, ButtonAction::Arm);
    rig.service.start(config).unwrap();
    pause(500).await;
    assert!(
        rig.vehicle.overrides().is_empty(),
        "no RC override in manual mode"
    );
    let manuals = rig.vehicle.manuals();
    assert!(
        (8..=14).contains(&manuals.len()),
        "{} frames",
        manuals.len()
    );
    let m = manuals.last().unwrap();
    assert_eq!((m.target, m.x, m.z), (1, 500, 1000));
    assert_eq!(
        (m.y, m.r),
        (i16::MAX, i16::MAX),
        "unmapped axes are invalid"
    );
    rig.input.buttons(&[1]);
    wait_until("button bit", || {
        rig.vehicle
            .manuals()
            .last()
            .is_some_and(|m| m.buttons == 0b10)
    })
    .await;
    rig.service.stop();
    pause(300).await;
    let manuals = rig.vehicle.manuals();
    let tail = &manuals[manuals.len() - 5..];
    for m in tail {
        assert_eq!(
            (m.x, m.y, m.z, m.r, m.buttons),
            (i16::MAX, i16::MAX, i16::MAX, i16::MAX, 0)
        );
    }
    assert!(rig.vehicle.overrides().is_empty());
}

#[tokio::test]
async fn watching_streams_the_live_values_without_sending_anything() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.5), (THROTTLE, -1.0)]);
    rig.input.buttons(&[2]);
    rig.service.update(base_config());
    let mut events = rig.service.subscribe();
    rig.service.watch(true, Some(DEVICE.into()));
    let started = Instant::now();
    let mut received = 0;
    let mut last = None;
    while started.elapsed() < Duration::from_millis(1000) {
        if let Ok(Ok(state)) = tokio::time::timeout(Duration::from_millis(300), events.recv()).await
        {
            received += 1;
            last = Some(state);
        }
    }
    assert!((6..=14).contains(&received), "{received} events in 1 s");
    let state = last.unwrap();
    assert!(state.watching && !state.running);
    assert_eq!(state.device.as_deref(), Some(DEVICE));
    assert_eq!(state.buttons, vec![2]);
    assert_eq!(state.axes.len(), 2);
    assert_eq!((state.channels[0], state.channels[2]), (1750, 1000));
    assert!(rig.vehicle.overrides().is_empty(), "watching sends nothing");
    rig.service.watch(false, None);
    assert!(rig.service.status().axes.is_empty());
}

#[tokio::test]
async fn state_is_emitted_on_start_and_stop_and_devices_are_listed() {
    let rig = rig().await;
    rig.input.axes(&[(ROLL, 0.0), (THROTTLE, 0.0)]);
    let devices = rig.service.devices();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, DEVICE);
    assert_eq!(devices[0].axis_codes, vec![ROLL, PITCH, THROTTLE]);
    let mut events = rig.service.subscribe();
    rig.service.start(base_config()).unwrap();
    let state = events.recv().await.unwrap();
    assert!(state.running);
    assert_eq!(state.message, "Joystick active");
    rig.service.stop();
    loop {
        let state = events.recv().await.unwrap();
        if !state.running {
            assert_eq!(state.message, "Joystick stopped");
            break;
        }
    }
}
