//! Tauri commands for the Simulation page: thin wrappers over `SitlService` (build catalog and
//! download, start/stop, settings, failures) plus the native dialogs that pick a model, a
//! parameter file or a custom SITL executable. Status changes go to the UI as `sitl` events and
//! simulator output as `sitl-log` events (see `main.rs`).
use std::{path::PathBuf, sync::Mutex};

use control_station_link::{SitlBinary, SitlCatalog, SitlService, SitlStartRequest, SitlStatus};
use control_station_sitl::SitlModel;
use tauri::{AppHandle, State};

use crate::save_dialog::{ask_open_path, Filter};

/// Custom simulator executables the user picked in the native dialog. Only these can be started,
/// so the webview cannot run an arbitrary program by sending a path. Kept on disk so a choice
/// survives restarts.
pub struct SitlCmdState {
    allowed_file: PathBuf,
    allowed: Mutex<Vec<String>>,
}

impl SitlCmdState {
    pub fn load(dir: PathBuf) -> Self {
        let allowed_file = dir.join("custom-binaries.json");
        let allowed = std::fs::read(&allowed_file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            allowed_file,
            allowed: Mutex::new(allowed),
        }
    }

    fn allow(&self, path: &str) {
        let mut allowed = self.allowed.lock().expect("allowed lock");
        if !allowed.iter().any(|p| p == path) {
            allowed.push(path.to_owned());
            if let Some(dir) = self.allowed_file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(json) = serde_json::to_vec_pretty(&*allowed) {
                let _ = std::fs::write(&self.allowed_file, json);
            }
        }
    }

    fn is_allowed(&self, path: &str) -> bool {
        self.allowed
            .lock()
            .expect("allowed lock")
            .iter()
            .any(|p| p == path)
    }
}

#[tauri::command]
pub async fn sitl_catalog(
    refresh: bool,
    sitl: State<'_, SitlService>,
) -> Result<SitlCatalog, String> {
    Ok(sitl.catalog(refresh).await)
}

#[tauri::command]
pub async fn sitl_prepare(
    id: String,
    force: bool,
    sitl: State<'_, SitlService>,
) -> Result<(), String> {
    sitl.prepare(&id, force).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn sitl_inspect_model(
    path: String,
    frame: Option<String>,
    sitl: State<'_, SitlService>,
) -> Result<SitlModel, String> {
    sitl.inspect_model(&path, frame.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sitl_start(
    request: SitlStartRequest,
    sitl: State<'_, SitlService>,
    cmds: State<'_, SitlCmdState>,
) -> Result<SitlStatus, String> {
    if let SitlBinary::Custom { path } = &request.binary {
        if !cmds.is_allowed(path) {
            return Err("choose the simulator executable with the Browse button first".into());
        }
    }
    sitl.start(request).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sitl_stop(sitl: State<'_, SitlService>) -> Result<(), String> {
    sitl.stop().await;
    Ok(())
}

#[tauri::command]
pub async fn sitl_reconnect(sitl: State<'_, SitlService>) -> Result<(), String> {
    sitl.reconnect().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn sitl_status(sitl: State<'_, SitlService>) -> SitlStatus {
    sitl.status()
}

#[tauri::command]
pub fn sitl_log(sitl: State<'_, SitlService>) -> Vec<String> {
    sitl.log()
}

#[tauri::command]
pub async fn sitl_set_control(
    id: String,
    value: f64,
    sitl: State<'_, SitlService>,
) -> Result<(), String> {
    sitl.set_control(&id, value)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sitl_set_param(
    name: String,
    value: f64,
    sitl: State<'_, SitlService>,
) -> Result<f64, String> {
    sitl.set_param(&name, value)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sitl_set_failure(
    id: String,
    active: bool,
    value: Option<f64>,
    sitl: State<'_, SitlService>,
) -> Result<(), String> {
    sitl.set_failure(&id, active, value)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sitl_clear_failures(sitl: State<'_, SitlService>) -> Result<(), String> {
    sitl.clear_failures().await.map_err(|e| e.to_string())
}

/// Native file dialog for the Simulation page. `kind` is `model` (`.json`), `params`
/// (`.param`/`.parm`) or `binary` (a SITL executable, then allowed to run).
#[tauri::command]
pub async fn sitl_pick_file(
    kind: String,
    app: AppHandle,
    cmds: State<'_, SitlCmdState>,
) -> Result<Option<String>, String> {
    let (title, filter) = match kind.as_str() {
        "model" => (
            "Choose a SITL model",
            Some(Filter {
                name: "SITL model",
                extensions: &["json"],
            }),
        ),
        "params" => (
            "Choose a parameter file",
            Some(Filter {
                name: "Parameter file",
                extensions: &["param", "parm", "params", "txt"],
            }),
        ),
        "binary" => ("Choose a SITL executable", None),
        other => return Err(format!("unknown file kind '{other}'")),
    };
    let path = ask_open_path(&app, title, filter)
        .await?
        .map(|p| p.to_string_lossy().into_owned());
    if let (Some(path), "binary") = (&path, kind.as_str()) {
        cmds.allow(path);
    }
    Ok(path)
}
