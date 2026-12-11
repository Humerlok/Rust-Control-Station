//! Tauri commands for the Joystick pop-up. Thin wrappers over `JoystickService`: every safety rule
//! (no vehicle, log replay, stale input, release on disconnect) lives in the service, and state
//! reaches the UI through the `joystick` event. Profiles are saved and loaded here with the native
//! dialogs, so the webview never names a path.
use control_station_link::{DeviceInfo, JoystickConfig, JoystickService, JoystickState};
use tauri::{AppHandle, State};

use crate::save_dialog::{ask_open_path, ask_save_path, write_file, Filter};
use crate::text;

/// A profile is a few kilobytes of JSON; refuse anything that is clearly not one.
const MAX_PROFILE_BYTES: u64 = 1024 * 1024;

fn profile_filter() -> Filter {
    Filter {
        name: "Joystick profile",
        extensions: &["json"],
    }
}

/// The joysticks connected now.
#[tauri::command]
pub fn joystick_devices(service: State<'_, JoystickService>) -> Vec<DeviceInfo> {
    service.devices()
}

#[tauri::command]
pub fn joystick_status(service: State<'_, JoystickService>) -> JoystickState {
    service.status()
}

/// Starts sending joystick control; the error text is what the UI shows.
#[tauri::command]
pub fn joystick_start(
    config: JoystickConfig,
    service: State<'_, JoystickService>,
) -> Result<(), String> {
    text(service.start(config))
}

/// Applies an edited profile to a running (or watching) service.
#[tauri::command]
pub fn joystick_update(
    config: JoystickConfig,
    service: State<'_, JoystickService>,
) -> Result<(), String> {
    service.update(config);
    Ok(())
}

#[tauri::command]
pub fn joystick_stop(service: State<'_, JoystickService>) {
    service.stop();
}

/// Streams live axes and buttons of `device` (the setup pop-up is open); sends nothing.
#[tauri::command]
pub fn joystick_watch(enabled: bool, device: Option<String>, service: State<'_, JoystickService>) {
    service.watch(enabled, device);
}

/// Asks where to save, then writes the profile JSON the UI built. Resolves to the saved path, or
/// `None` when the user cancelled.
#[tauri::command]
pub async fn joystick_save_profile(json: String, app: AppHandle) -> Result<Option<String>, String> {
    if serde_json::from_str::<JoystickConfig>(&json).is_err() {
        return Err("the profile is not valid joystick JSON".into());
    }
    let Some(dest) = ask_save_path(
        &app,
        "Save joystick profile",
        "joystick.json",
        Some(profile_filter()),
    )
    .await?
    else {
        return Ok(None);
    };
    write_file(&dest, json.as_bytes())?;
    Ok(Some(dest.display().to_string()))
}

/// Asks for a profile file and returns its text (the UI validates and applies it); `None` when
/// the user cancelled.
#[tauri::command]
pub async fn joystick_load_profile(app: AppHandle) -> Result<Option<String>, String> {
    let Some(path) = ask_open_path(&app, "Open joystick profile", Some(profile_filter())).await?
    else {
        return Ok(None);
    };
    let size = std::fs::metadata(&path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?
        .len();
    if size > MAX_PROFILE_BYTES {
        return Err(format!(
            "{} is too large to be a joystick profile",
            path.display()
        ));
    }
    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))
}
