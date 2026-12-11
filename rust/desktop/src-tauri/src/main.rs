//! Thin Tauri shell: every `#[tauri::command]` only translates a UI request into a call on the
//! domain crates (`LinkManager` and the services in `control_station_link`) and turns errors into
//! strings. No protocol logic belongs here.
//!
//! Layout: the link-level commands (connect, arm, mode, ...) are in this file; each feature has its
//! own `*_cmds.rs`. `main()` creates the services, registers them as Tauri state and spawns small
//! pump tasks that forward service events to the UI (`emit("telemetry" | "ftp-progress" | ...)`).
//! The UI side of these names is `ui/src/api.ts`; new events also need a grant in
//! `capabilities/default.json`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod calibration_cmds;
mod dronecan_cmds;
mod firmware_cmds;
mod ftp_cmds;
mod inspector_cmds;
mod joystick_cmds;
mod log_cmds;
mod mission_cmds;
mod motor_cmds;
mod params_cmds;
mod replay_cmds;
mod save_dialog;
mod sitl_cmds;
mod speedlog_cmds;

use std::sync::Arc;

use control_station_commands::{ActionInfo, ACTIONS};
use control_station_link::{
    CalibrationService, ConnectionConfig, DroneCanService, FirmwareService, FtpService,
    InspectorService, JoystickService, LinkEvent, LinkInfo, LinkManager, LogService,
    MissionService, MotorTestService, ParamReader, ParamService, ParamWriter, SitlConfig,
    SitlService, SystemInputSource, TelemetrySnapshot,
};
use control_station_transport as transport;
use control_station_vehicle_state::{FieldInfo, VehicleId, FIELDS};
use serde::Serialize;
use tauri::{Emitter, Manager, State};
use tokio::sync::broadcast::error::RecvError;

/// Tauri state for the link itself; each service is registered as its own state in `main()`.
struct AppState {
    link: LinkManager,
}

#[derive(Serialize)]
struct SerialPortDto {
    name: String,
    description: String,
    vid: Option<u16>,
    pid: Option<u16>,
}

/// Tauri commands return `Result<_, String>`; the UI shows the text as is.
fn text<T>(result: Result<T, control_station_link::LinkError>) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

#[tauri::command]
fn list_serial_ports() -> Vec<SerialPortDto> {
    transport::list_serial_ports()
        .into_iter()
        .map(|p| SerialPortDto {
            name: p.name,
            description: p.description,
            vid: p.vid,
            pid: p.pid,
        })
        .collect()
}

#[tauri::command]
async fn connect(config: ConnectionConfig, state: State<'_, AppState>) -> Result<(), String> {
    text(state.link.connect(config).await)
}

#[tauri::command]
fn disconnect(state: State<'_, AppState>) {
    state.link.disconnect();
}

#[tauri::command]
fn link_status(state: State<'_, AppState>) -> LinkInfo {
    state.link.link_info()
}

#[tauri::command]
fn telemetry_snapshot(state: State<'_, AppState>) -> TelemetrySnapshot {
    state.link.telemetry()
}

#[tauri::command]
fn select_vehicle(system_id: u8, component_id: u8, state: State<'_, AppState>) {
    state.link.select_vehicle(VehicleId {
        system_id,
        component_id,
    });
}

#[tauri::command]
fn quick_fields() -> &'static [FieldInfo] {
    FIELDS
}

#[tauri::command]
fn list_actions() -> &'static [ActionInfo] {
    ACTIONS
}

#[tauri::command]
async fn arm(force: bool, state: State<'_, AppState>) -> Result<String, String> {
    text(state.link.arm(force).await)
}

#[tauri::command]
async fn disarm(force: bool, state: State<'_, AppState>) -> Result<String, String> {
    text(state.link.disarm(force).await)
}

#[tauri::command]
async fn set_mode(mode: String, state: State<'_, AppState>) -> Result<String, String> {
    text(state.link.set_mode(&mode).await)
}

#[tauri::command]
async fn set_waypoint(seq: u16, state: State<'_, AppState>) -> Result<String, String> {
    text(state.link.set_waypoint(seq).await)
}

#[tauri::command]
async fn restart_mission(state: State<'_, AppState>) -> Result<String, String> {
    text(state.link.set_waypoint(0).await)
}

#[tauri::command]
async fn do_action(name: String, state: State<'_, AppState>) -> Result<String, String> {
    text(state.link.do_action(&name).await)
}

#[tauri::command]
async fn reboot(state: State<'_, AppState>) -> Result<String, String> {
    text(state.link.reboot().await)
}

#[tauri::command]
async fn takeoff(altitude_m: f32, state: State<'_, AppState>) -> Result<String, String> {
    text(state.link.takeoff(altitude_m).await)
}

#[tauri::command]
async fn fly_to(
    lat: f64,
    lon: f64,
    altitude_m: f32,
    state: State<'_, AppState>,
) -> Result<String, String> {
    text(state.link.fly_to(lat, lon, altitude_m).await)
}

#[tauri::command]
async fn set_home_here(
    lat: f64,
    lon: f64,
    altitude_m: f32,
    state: State<'_, AppState>,
) -> Result<String, String> {
    text(state.link.set_home(lat, lon, altitude_m).await)
}

fn main() {
    // One shared link; every service gets a clone (cheap, it is an `Arc` inside).
    let link = LinkManager::new();
    let mut events = link.subscribe();
    let params_link = link.clone();
    let calibration_link = link.clone();
    let inspector_link = link.clone();
    let mission_link = link.clone();
    let ftp_link = link.clone();
    let logs_link = link.clone();
    let firmware_link = link.clone();
    let motor_link = link.clone();
    let joystick_link = link.clone();
    let dronecan_link = link.clone();
    let sitl_link = link.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState { link })
        .setup(move |app| {
            let handle = app.handle().clone();

            // Pattern repeated below for every service: create it, `app.manage` it so commands can
            // take it as `State<_>`, then spawn a task that forwards its broadcast events to the UI
            // (lagged receivers just skip ahead; a closed channel ends the task).

            let cache_dir = app
                .path()
                .app_cache_dir()
                .unwrap_or_else(|_| std::env::temp_dir())
                .join("param-metadata");
            // MAVFTP: the file screen, and the fast parameter download.
            let ftp = FtpService::new(ftp_link);
            let mut ftp_progress = ftp.subscribe_progress();
            app.manage(ftp.clone());

            // Onboard logs (SpeedLOG): shares the MAVFTP client so the two never run sessions at once.
            let logs = LogService::new(logs_link).with_ftp(ftp.clone());
            let mut logs_progress = logs.subscribe_progress();
            app.manage(logs);
            let logs_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match logs_progress.recv().await {
                        Ok(p) => {
                            if let Err(error) = logs_handle.emit("logs-progress", p) {
                                eprintln!("failed to emit logs-progress: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            let ftp_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match ftp_progress.recv().await {
                        Ok(p) => {
                            if let Err(error) = ftp_handle.emit("ftp-progress", p) {
                                eprintln!("failed to emit ftp-progress: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            // SITL simulator: downloads builds into the app data folder, runs the simulator as a
            // child process and connects the link to it.
            let sitl_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("rust-control-station"))
                .join("sitl");
            let sitl = SitlService::new(sitl_link, SitlConfig::new(sitl_dir.clone()));
            let mut sitl_events = sitl.subscribe();
            let mut sitl_log = sitl.subscribe_log();
            app.manage(sitl);
            app.manage(sitl_cmds::SitlCmdState::load(sitl_dir));
            let sitl_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match sitl_events.recv().await {
                        Ok(status) => {
                            if let Err(error) = sitl_handle.emit("sitl", status) {
                                eprintln!("failed to emit sitl: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });
            let sitl_log_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match sitl_log.recv().await {
                        Ok(line) => {
                            if let Err(error) = sitl_log_handle.emit("sitl-log", line) {
                                eprintln!("failed to emit sitl-log: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            // Firmware: manifest, `.apj` download and bootloader flashing.
            let firmware = FirmwareService::new(firmware_link);
            let mut flash_progress = firmware.subscribe_progress();
            app.manage(firmware);
            app.manage(firmware_cmds::FirmwareState::default());
            app.manage(speedlog_cmds::SpeedLogState::default());
            let flash_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match flash_progress.recv().await {
                        Ok(p) => {
                            if let Err(error) = flash_handle.emit("flash-progress", p) {
                                eprintln!("failed to emit flash-progress: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            let params = ParamService::new(params_link)
                .with_cache_dir(cache_dir)
                .with_ftp(ftp);
            let mut progress = params.subscribe_progress();
            app.manage(params_cmds::ParamsState {
                service: params.clone(),
            });
            let params_handle = handle.clone();

            // Calibrations write RC/ESC parameters through the parameter service.
            let writer: ParamWriter = {
                let params = params.clone();
                Arc::new(move |name, value| {
                    let params = params.clone();
                    Box::pin(
                        async move { params.set(&name, value).await.map_err(|e| e.to_string()) },
                    )
                })
            };
            // DroneCAN over the MAVLink CAN forward.
            let dronecan = DroneCanService::new(dronecan_link);
            let mut dronecan_events = dronecan.subscribe();
            app.manage(dronecan.clone());
            let dronecan_handle = handle.clone();
            let mut dronecan_inspector_events = dronecan.subscribe_inspector();
            let dronecan_inspector_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match dronecan_inspector_events.recv().await {
                        Ok(snapshot) => {
                            if let Err(error) =
                                dronecan_inspector_handle.emit("dronecan-inspector", snapshot)
                            {
                                eprintln!("failed to emit dronecan-inspector: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });
            tauri::async_runtime::spawn(async move { dronecan.run().await });
            tauri::async_runtime::spawn(async move {
                loop {
                    match dronecan_events.recv().await {
                        Ok(state) => {
                            if let Err(error) = dronecan_handle.emit("dronecan", state) {
                                eprintln!("failed to emit dronecan: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            // The motor test writes MOT_SPIN_ARM / MOT_SPIN_MIN the same way.
            let motor = MotorTestService::new(motor_link, writer.clone());
            let mut motor_events = motor.subscribe();
            app.manage(motor.clone());
            let motor_handle = handle.clone();
            tauri::async_runtime::spawn(async move { motor.run().await });
            tauri::async_runtime::spawn(async move {
                loop {
                    match motor_events.recv().await {
                        Ok(state) => {
                            if let Err(error) = motor_handle.emit("motor-test", state) {
                                eprintln!("failed to emit motor-test: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            // Joystick control. It reads RC ranges (RCn_MIN/MAX/TRIM, MNT_STAB_PAN) from the
            // parameter cache and writes the mount parameters through the same writer.
            let joystick_params = params.clone();
            let reader: ParamReader = Arc::new(move |name| joystick_params.value(name));
            let joystick = JoystickService::new(
                joystick_link,
                writer.clone(),
                Box::new(SystemInputSource::new()),
            )
            .with_param_reader(reader);
            let mut joystick_events = joystick.subscribe();
            app.manage(joystick.clone());
            let joystick_handle = handle.clone();
            tauri::async_runtime::spawn(async move { joystick.run().await });
            tauri::async_runtime::spawn(async move {
                loop {
                    match joystick_events.recv().await {
                        Ok(state) => {
                            if let Err(error) = joystick_handle.emit("joystick", state) {
                                eprintln!("failed to emit joystick: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            let calibration = CalibrationService::new(calibration_link, writer);
            let mut calibration_events = calibration.subscribe();
            app.manage(calibration.clone());
            let calibration_handle = handle.clone();
            tauri::async_runtime::spawn(async move { calibration.run().await });
            tauri::async_runtime::spawn(async move {
                loop {
                    match calibration_events.recv().await {
                        Ok(state) => {
                            if let Err(error) = calibration_handle.emit("calibration", state) {
                                eprintln!("failed to emit calibration: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            let inspector = InspectorService::new(inspector_link);
            let mut inspector_events = inspector.subscribe();
            app.manage(inspector.clone());
            let inspector_handle = handle.clone();
            tauri::async_runtime::spawn(async move { inspector.run().await });
            tauri::async_runtime::spawn(async move {
                loop {
                    match inspector_events.recv().await {
                        Ok(snapshot) => {
                            if let Err(error) = inspector_handle.emit("inspector", snapshot) {
                                eprintln!("failed to emit inspector: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            let mission = MissionService::new(mission_link.clone());
            let mut mission_progress = mission.subscribe_progress();
            app.manage(mission_cmds::MissionState {
                service: mission,
                link: mission_link,
            });
            let mission_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match mission_progress.recv().await {
                        Ok(p) => {
                            if let Err(error) = mission_handle.emit("mission-progress", p) {
                                eprintln!("failed to emit mission-progress: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            tauri::async_runtime::spawn(async move {
                params.start();
                loop {
                    match progress.recv().await {
                        Ok(p) => {
                            if let Err(error) = params_handle.emit("params-progress", p) {
                                eprintln!("failed to emit params-progress: {error}");
                            }
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            tauri::async_runtime::spawn(async move {
                loop {
                    let sent = match events.recv().await {
                        Ok(LinkEvent::Telemetry(t)) => handle.emit("telemetry", t),
                        Ok(LinkEvent::StatusText(s)) => handle.emit("statustext", s),
                        Ok(LinkEvent::Link(l)) => handle.emit("link", l),
                        Ok(LinkEvent::Replay(r)) => handle.emit("replay", r),
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    };
                    if let Err(error) = sent {
                        eprintln!("failed to emit event: {error}");
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_serial_ports,
            connect,
            disconnect,
            link_status,
            telemetry_snapshot,
            select_vehicle,
            quick_fields,
            list_actions,
            arm,
            disarm,
            set_mode,
            set_waypoint,
            restart_mission,
            do_action,
            reboot,
            takeoff,
            fly_to,
            set_home_here,
            replay_cmds::replay_status,
            replay_cmds::replay_play,
            replay_cmds::replay_pause,
            replay_cmds::replay_seek,
            replay_cmds::replay_set_speed,
            replay_cmds::replay_track,
            replay_cmds::pick_replay_log,
            params_cmds::params_refresh,
            params_cmds::params_list,
            params_cmds::param_set,
            params_cmds::params_metadata,
            params_cmds::params_parse_file,
            params_cmds::params_save_file,
            calibration_cmds::calibration_start,
            calibration_cmds::calibration_accel_confirm,
            calibration_cmds::calibration_compass_accept,
            calibration_cmds::calibration_compass_cancel,
            calibration_cmds::calibration_cancel,
            calibration_cmds::radio_calibration_finish,
            calibration_cmds::calibration_status,
            motor_cmds::motor_frame,
            motor_cmds::motor_start,
            motor_cmds::motor_start_all,
            motor_cmds::motor_start_sequence,
            motor_cmds::motor_stop_all,
            motor_cmds::motor_set_spin,
            motor_cmds::motor_watch_esc,
            motor_cmds::motor_status,
            joystick_cmds::joystick_devices,
            joystick_cmds::joystick_status,
            joystick_cmds::joystick_start,
            joystick_cmds::joystick_update,
            joystick_cmds::joystick_stop,
            joystick_cmds::joystick_watch,
            joystick_cmds::joystick_save_profile,
            joystick_cmds::joystick_load_profile,
            dronecan_cmds::dronecan_start,
            dronecan_cmds::dronecan_stop,
            dronecan_cmds::dronecan_status,
            dronecan_cmds::dronecan_params,
            dronecan_cmds::dronecan_set_param,
            dronecan_cmds::dronecan_save_params,
            dronecan_cmds::dronecan_restart,
            dronecan_cmds::dronecan_inspect_firmware,
            dronecan_cmds::dronecan_update_firmware,
            dronecan_cmds::dronecan_cancel_update,
            dronecan_cmds::dronecan_set_allocation,
            dronecan_cmds::dronecan_inspector_enable,
            dronecan_cmds::dronecan_inspector_watch,
            dronecan_cmds::dronecan_inspector_unwatch,
            dronecan_cmds::dronecan_inspector_clear,
            inspector_cmds::inspector_enable,
            inspector_cmds::inspector_watch,
            inspector_cmds::inspector_unwatch,
            inspector_cmds::inspector_clear,
            mission_cmds::mission_download,
            mission_cmds::mission_upload,
            mission_cmds::mission_clear,
            mission_cmds::mission_commands,
            mission_cmds::mission_parse_file,
            mission_cmds::mission_save_file,
            ftp_cmds::ftp_list,
            ftp_cmds::ftp_download_save,
            ftp_cmds::ftp_upload,
            ftp_cmds::ftp_remove,
            ftp_cmds::ftp_mkdir,
            ftp_cmds::ftp_rmdir,
            ftp_cmds::ftp_rename,
            ftp_cmds::ftp_crc,
            ftp_cmds::ftp_cancel,
            firmware_cmds::firmware_catalog,
            firmware_cmds::firmware_builds,
            firmware_cmds::firmware_load_url,
            firmware_cmds::firmware_load_file,
            firmware_cmds::firmware_reboot_bootloader,
            firmware_cmds::firmware_identify,
            firmware_cmds::firmware_flash,
            speedlog_cmds::speedlog_open,
            speedlog_cmds::speedlog_close,
            speedlog_cmds::speedlog_info,
            speedlog_cmds::speedlog_tree,
            speedlog_cmds::speedlog_series,
            speedlog_cmds::speedlog_modes,
            speedlog_cmds::speedlog_params,
            speedlog_cmds::speedlog_messages,
            speedlog_cmds::speedlog_presets,
            log_cmds::logs_list,
            log_cmds::logs_cancel,
            log_cmds::logs_open,
            log_cmds::logs_save,
            firmware_cmds::firmware_cancel,
            sitl_cmds::sitl_catalog,
            sitl_cmds::sitl_prepare,
            sitl_cmds::sitl_inspect_model,
            sitl_cmds::sitl_start,
            sitl_cmds::sitl_stop,
            sitl_cmds::sitl_reconnect,
            sitl_cmds::sitl_status,
            sitl_cmds::sitl_log,
            sitl_cmds::sitl_set_control,
            sitl_cmds::sitl_set_param,
            sitl_cmds::sitl_set_failure,
            sitl_cmds::sitl_clear_failures,
            sitl_cmds::sitl_pick_file
        ])
        .build(tauri::generate_context!())
        .expect("failed to build desktop application");
    app.run(|app, event| {
        // The simulator is a child process: never leave it running after the window closes.
        if let tauri::RunEvent::Exit = event {
            if let Some(sitl) = app.try_state::<SitlService>() {
                sitl.shutdown();
            }
            if let Some(joystick) = app.try_state::<JoystickService>() {
                joystick.stop();
            }
        }
    });
}
