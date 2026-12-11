//! Opt-in end-to-end run against the real ArduPilot SITL: downloads the official build (or uses
//! `SITL_E2E_BINARY`), starts it, waits for the SIM_* parameters, changes the wind, fails and
//! restores a motor, then stops it. Needs internet on the first run and takes about a minute.
//!
//! ```powershell
//! $env:SITL_E2E = "stable"            # build id: stable, beta, dev (Linux also stable-4.5.7...)
//! $env:SITL_E2E_FRAME = "octa-quad"   # optional, default x
//! $env:SITL_E2E_MODEL = "C:\models\heavy_octa-v2.json"   # optional model file
//! cargo test -p control-station-link --test sitl_real -- --nocapture
//! ```
//! Builds are cached in `SITL_E2E_DIR` (default: the temp folder) between runs.
use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use control_station_link::{
    LinkManager, LinkState, SitlBinary, SitlConfig, SitlService, SitlStartRequest, SitlState,
};
use control_station_sitl::Home;

#[tokio::test(flavor = "multi_thread")]
async fn real_sitl_starts_takes_settings_and_failures_and_stops() {
    let Ok(build) = std::env::var("SITL_E2E") else {
        eprintln!("SITL_E2E not set: skipping the real simulator test");
        return;
    };
    let dir = std::env::var("SITL_E2E_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("rcs-sitl-e2e"));
    let binary = match std::env::var("SITL_E2E_BINARY") {
        Ok(path) => SitlBinary::Custom { path },
        Err(_) => SitlBinary::Build { id: build },
    };
    let frame = std::env::var("SITL_E2E_FRAME").unwrap_or_else(|_| "x".into());
    let model_path = std::env::var("SITL_E2E_MODEL").ok();

    let link = LinkManager::new();
    let service = SitlService::new(link.clone(), SitlConfig::new(dir));
    let request = SitlStartRequest {
        binary,
        frame,
        model_path,
        param_path: None,
        // CMAC, ArduPilot's default SITL location.
        home: Home {
            lat: -35.363261,
            lon: 149.16523,
            alt: 584.0,
            heading: 353.0,
        },
        speedup: 1.0,
        wipe: true,
        settings: BTreeMap::from([
            ("wind_speed".to_owned(), 3.0),
            ("batt_capacity".to_owned(), 5.0),
        ]),
    };

    let started = service.start(request).await;
    for line in service.log() {
        eprintln!("{line}");
    }
    let status = started.expect("start");
    assert_eq!(status.state, SitlState::Running);
    assert_eq!(link.link_info().state, LinkState::Connected);
    let pid = status.pid.expect("pid");
    eprintln!(
        "running as pid {pid}, link {}",
        link.link_info().description
    );

    let mut got = false;
    for _ in 0..900 {
        if service.status().values.get("SIM_WIND_SPD") == Some(&3.0) {
            got = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if !got {
        let status = service.status();
        eprintln!("telemetry: {:?}", link.selected_vehicle());
        let missing: Vec<_> = control_station_sitl::all_params()
            .into_iter()
            .filter(|p| !status.available.iter().any(|a| a == p))
            .collect();
        eprintln!("available {} missing {:?}", status.available.len(), missing);
        eprintln!("values {:?}", status.values);
        for line in service.log().iter().rev().take(15).rev() {
            eprintln!("log: {line}");
        }
        service.stop().await;
        panic!("timed out waiting for the SIM_ parameters");
    }
    let status = service.status();
    eprintln!("{} SIM_ parameters available", status.available.len());

    // The capacity reaches both the simulated pack and the autopilot (its remaining % uses mAh).
    for _ in 0..100 {
        if service.status().values.get("BATT_CAPACITY") == Some(&5000.0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(service.status().values["SIM_BATT_CAP_AH"], 5.0);
    assert_eq!(service.status().values["BATT_CAPACITY"], 5000.0);

    service.set_control("wind_speed", 6.0).await.expect("wind");
    assert_eq!(service.status().values["SIM_WIND_SPD"], 6.0);
    service
        .set_failure("motor", true, Some(1.0))
        .await
        .expect("motor failure");
    assert_eq!(service.status().values["SIM_ENGINE_FAIL"], 1.0);
    service.clear_failures().await.expect("clear");
    assert_eq!(service.status().values["SIM_ENGINE_FAIL"], 0.0);

    service.stop().await;
    assert_eq!(service.status().state, SitlState::Idle);
    assert_eq!(link.link_info().state, LinkState::Disconnected);
    // The process is gone, not only disconnected.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !process_alive(pid),
        "the simulator process {pid} is still running"
    );
}

fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .expect("tasklist");
        String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
    }
    #[cfg(not(windows))]
    {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
}
