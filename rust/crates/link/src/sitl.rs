//! SITL simulator service: downloads ArduPilot SITL builds, starts the simulator as a child
//! process, connects the link to it over TCP like any vehicle, and changes the simulation
//! (`SIM_*` parameters: wind, sensors, failures) on request.
//!
//! The pure parts (frames, model files, command line, build catalog, settings) live in
//! `control-station-sitl`; this module does the I/O.
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use control_station_firmware::{
    gunzip_manifest, parse_manifest_entries, ManifestEntry, MANIFEST_URL,
};
use control_station_mavlink::{
    dialect::{MavParamType, PARAM_REQUEST_READ_DATA, PARAM_SET_DATA},
    MavMessage,
};
use control_station_sitl::{
    self as sitl, cache_folder, Failure, FailureKind, Frame, Home, LaunchError, LaunchSpec,
    SimControl, SitlBuild, SitlModel, SitlPlatform,
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    sync::{broadcast, oneshot, watch, Mutex as AsyncMutex},
    time::{sleep, timeout, timeout_at, Instant},
};

use crate::{ConnectionConfig, LinkError, LinkManager, LinkState};

/// `(url, destination, progress(done, total))`, blocking.
pub type Downloader =
    Arc<dyn Fn(&str, &Path, &mut dyn FnMut(u64, Option<u64>)) -> Result<u64, String> + Send + Sync>;
/// Small HTTPS downloads (the manifest), blocking.
pub type Fetcher = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;
/// Builds the process for `(executable, arguments)`; tests swap in a fake simulator.
pub type Launcher = Arc<dyn Fn(&Path, &[String]) -> std::process::Command + Send + Sync>;

const LOG_LINES: usize = 400;
const MANIFEST_MAX_AGE: Duration = Duration::from_secs(24 * 3600);
const COMPLETE_MARKER: &str = ".complete";
/// Name the model file gets in the simulator's working folder (see `start`).
const STAGED_MODEL: &str = "model.json";

/// How long the `SIM_*` probe keeps asking: a first start (new build, antivirus scan) can stall for
/// several seconds while the firmware boots.
const PROBE_TIME: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SitlState {
    Idle,
    Downloading,
    Starting,
    Connecting,
    Running,
    Stopping,
    /// The simulator ended on its own (crash, bad model): see `error` and the log.
    Exited,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub file: String,
    /// 1-based position of the file in the build.
    pub index: usize,
    pub count: usize,
    pub done: u64,
    pub total: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveFailure {
    pub id: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlStatus {
    pub state: SitlState,
    /// Label of the running build (`Stable`, `4.5.7`, or the custom executable's file name).
    pub build: Option<String>,
    pub frame: Option<String>,
    pub model: Option<String>,
    pub pid: Option<u32>,
    pub port: u16,
    /// Unix time (ms) the simulator was connected.
    pub started_ms: Option<u64>,
    pub download: Option<DownloadProgress>,
    pub error: Option<String>,
    pub exit_code: Option<i32>,
    /// `SIM_*` parameters the running simulator has (of those the page can change).
    pub available: Vec<String>,
    /// Their current values.
    pub values: BTreeMap<String, f64>,
    pub failures: Vec<ActiveFailure>,
    /// Description of the link connected to the simulator (compare with the link's own to see if it still is).
    pub link: Option<String>,
}

impl SitlStatus {
    fn idle(port: u16) -> Self {
        Self {
            state: SitlState::Idle,
            build: None,
            frame: None,
            model: None,
            pid: None,
            port,
            started_ms: None,
            download: None,
            error: None,
            exit_code: None,
            available: Vec::new(),
            values: BTreeMap::new(),
            failures: Vec::new(),
            link: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlBuildInfo {
    #[serde(flatten)]
    pub build: SitlBuild,
    /// Already downloaded.
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlCatalog {
    pub platform: SitlPlatform,
    pub builds: Vec<SitlBuildInfo>,
    pub frames: Vec<Frame>,
    pub controls: Vec<SimControl>,
    pub failures: Vec<Failure>,
    /// Why the build list is empty or stale (no internet...).
    pub error: Option<String>,
}

/// Which simulator executable to run.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SitlBinary {
    /// A build from the catalog; downloaded first if needed.
    Build { id: String },
    /// An executable on this computer (a custom SITL build).
    Custom { path: String },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlStartRequest {
    pub binary: SitlBinary,
    pub frame: String,
    pub model_path: Option<String>,
    pub param_path: Option<String>,
    pub home: Home,
    pub speedup: f64,
    pub wipe: bool,
    /// Control id -> value, applied at boot and again once connected.
    #[serde(default)]
    pub settings: BTreeMap<String, f64>,
}

#[derive(Debug, thiserror::Error)]
pub enum SitlError {
    #[error("{0}")]
    Link(#[from] LinkError),
    #[error("{0}")]
    Launch(#[from] LaunchError),
    #[error("another simulator operation is in progress")]
    Busy,
    #[error("the simulator is not available on this platform")]
    Unsupported,
    #[error("unknown simulator build '{0}'")]
    UnknownBuild(String),
    #[error("unknown frame '{0}'")]
    UnknownFrame(String),
    #[error("unknown setting '{0}'")]
    UnknownControl(String),
    #[error("unknown failure '{0}'")]
    UnknownFailure(String),
    #[error("file not found: {0}")]
    Missing(String),
    #[error("{0}")]
    Io(String),
    #[error("download failed: {0}")]
    Download(String),
    #[error("the simulator stopped: {0}")]
    Exited(String),
    #[error("the simulator did not open its TCP port {0} in time")]
    Timeout(u16),
    #[error("the simulator is not running")]
    NotRunning,
    #[error("this simulator build does not have {0}")]
    NotAvailable(String),
    #[error("{0} did not confirm the new value")]
    NoEcho(String),
    #[error("only SIM_ parameters can be changed here: {0}")]
    NotSimParam(String),
    #[error("the link is not connected to the simulator; reconnect it on the Simulation page")]
    Detached,
}

fn io(error: impl std::fmt::Display) -> SitlError {
    SitlError::Io(error.to_string())
}

/// Extra text for a failed launch. The official Linux ARM builds are 32-bit (armhf), and most
/// 64-bit ARM computers (Jetson Orin among them: the exact CPU decides) cannot run 32-bit
/// programs; the kernel then answers "Exec format error" (ENOEXEC).
fn launch_hint(platform: SitlPlatform, error: &std::io::Error) -> &'static str {
    const ENOEXEC: i32 = 8;
    if platform == SitlPlatform::LinuxArm && error.raw_os_error() == Some(ENOEXEC) {
        " (the official ARM SITL builds are 32-bit; this computer cannot run 32-bit ARM programs, so choose your own 64-bit simulator with \"Own executable…\")"
    } else {
        ""
    }
}

/// How the service reaches the outside world; tests replace the network and the process.
#[derive(Clone)]
pub struct SitlConfig {
    /// Root folder for downloaded builds and the simulator's working folder.
    pub dir: PathBuf,
    pub platform: SitlPlatform,
    /// TCP port of instance 0 (SITL uses 5760).
    pub base_port: u16,
    pub connect_timeout: Duration,
    pub fetcher: Fetcher,
    pub downloader: Downloader,
    pub launcher: Launcher,
}

impl SitlConfig {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            platform: SitlPlatform::current(),
            base_port: sitl::BASE_TCP_PORT,
            connect_timeout: Duration::from_secs(60),
            fetcher: Arc::new(control_station_ardupilot_meta::http_fetch),
            downloader: Arc::new(|url, dest, progress| {
                control_station_ardupilot_meta::http_download(url, dest, progress)
            }),
            launcher: Arc::new(|program, args| {
                let mut command = std::process::Command::new(program);
                command.args(args);
                command
            }),
        }
    }
}

/// The running child process.
struct Process {
    pid: Option<u32>,
    kill: Option<oneshot::Sender<()>>,
    exited: watch::Receiver<bool>,
}

struct Inner {
    link: LinkManager,
    config: SitlConfig,
    status: Mutex<SitlStatus>,
    status_tx: broadcast::Sender<SitlStatus>,
    log_tx: broadcast::Sender<String>,
    log: Mutex<VecDeque<String>>,
    op_lock: AsyncMutex<()>,
    manifest: Mutex<Option<Vec<ManifestEntry>>>,
    process: Mutex<Option<Process>>,
    /// Values a failure overwrote, restored when it is switched off.
    priors: Mutex<HashMap<String, Vec<(String, f64)>>>,
    /// Bumped on every start, so the exit of an old run cannot change the new run's status.
    run: AtomicU64,
    /// The simulator printed that its MAVLink port listens ("SERIAL0 on TCP port 5760").
    port_open: AtomicBool,
    /// Link description of the connection to the simulator, to leave other links alone.
    link_description: Mutex<Option<String>>,
}

#[derive(Clone)]
pub struct SitlService {
    inner: Arc<Inner>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn file_label(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned())
}

impl SitlService {
    pub fn new(link: LinkManager, config: SitlConfig) -> Self {
        let (status_tx, _) = broadcast::channel(256);
        let (log_tx, _) = broadcast::channel(1024);
        let port = config.base_port;
        Self {
            inner: Arc::new(Inner {
                link,
                config,
                status: Mutex::new(SitlStatus::idle(port)),
                status_tx,
                log_tx,
                log: Mutex::new(VecDeque::new()),
                op_lock: AsyncMutex::new(()),
                manifest: Mutex::new(None),
                process: Mutex::new(None),
                priors: Mutex::new(HashMap::new()),
                run: AtomicU64::new(0),
                port_open: AtomicBool::new(false),
                link_description: Mutex::new(None),
            }),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SitlStatus> {
        self.inner.status_tx.subscribe()
    }

    pub fn subscribe_log(&self) -> broadcast::Receiver<String> {
        self.inner.log_tx.subscribe()
    }

    pub fn status(&self) -> SitlStatus {
        self.inner.status.lock().expect("sitl status lock").clone()
    }

    /// The last lines the simulator printed.
    pub fn log(&self) -> Vec<String> {
        self.inner
            .log
            .lock()
            .expect("sitl log lock")
            .iter()
            .cloned()
            .collect()
    }

    fn update(&self, change: impl FnOnce(&mut SitlStatus)) {
        let snapshot = {
            let mut status = self.inner.status.lock().expect("sitl status lock");
            change(&mut status);
            status.clone()
        };
        let _ = self.inner.status_tx.send(snapshot);
    }

    fn push_log(inner: &Inner, line: String) {
        if line.contains("SERIAL0 on TCP port") || line.contains("Waiting for connection") {
            inner.port_open.store(true, Ordering::SeqCst);
        }
        {
            let mut log = inner.log.lock().expect("sitl log lock");
            if log.len() >= LOG_LINES {
                log.pop_front();
            }
            log.push_back(line.clone());
        }
        let _ = inner.log_tx.send(line);
    }

    fn log_tail(&self, lines: usize) -> String {
        let log = self.inner.log.lock().expect("sitl log lock");
        let skip = log.len().saturating_sub(lines);
        log.iter()
            .skip(skip)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn build_dir(&self, id: &str) -> PathBuf {
        self.inner.config.dir.join("bin").join(cache_folder(id))
    }

    fn is_cached(&self, build: &SitlBuild) -> bool {
        let dir = self.build_dir(&build.id);
        dir.join(COMPLETE_MARKER).is_file() && dir.join(&build.executable().file_name).is_file()
    }

    /// The manifest entries, from memory, the disk cache (a day) or the network.
    async fn manifest(&self, refresh: bool) -> Result<Vec<ManifestEntry>, String> {
        if !refresh {
            if let Some(entries) = self.inner.manifest.lock().expect("manifest lock").clone() {
                return Ok(entries);
            }
        }
        let path = self.inner.config.dir.join("manifest.json.gz");
        let fresh = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < MANIFEST_MAX_AGE);
        let cached = std::fs::read(&path).ok();
        let bytes = match cached {
            Some(bytes) if fresh && !refresh => bytes,
            cached => {
                let fetcher = self.inner.config.fetcher.clone();
                let fetched = tokio::task::spawn_blocking(move || fetcher(MANIFEST_URL))
                    .await
                    .map_err(|e| e.to_string())?;
                match (fetched, cached) {
                    (Ok(bytes), _) => {
                        let _ = std::fs::create_dir_all(&self.inner.config.dir);
                        let _ = std::fs::write(&path, &bytes);
                        bytes
                    }
                    (Err(_), Some(stale)) => stale,
                    (Err(error), None) => return Err(error),
                }
            }
        };
        let entries = gunzip_manifest(&bytes)
            .and_then(|json| parse_manifest_entries(&json))
            .map_err(|e| e.to_string())?;
        *self.inner.manifest.lock().expect("manifest lock") = Some(entries.clone());
        Ok(entries)
    }

    async fn builds(&self, refresh: bool) -> (Vec<SitlBuild>, Option<String>) {
        let platform = self.inner.config.platform;
        match platform {
            SitlPlatform::Windows => (sitl::windows_builds(), None),
            SitlPlatform::Unsupported => (Vec::new(), Some(SitlError::Unsupported.to_string())),
            _ => {
                let name = platform.manifest_platform().unwrap_or_default();
                match self.manifest(refresh).await {
                    Ok(entries) => (sitl::linux_builds(&entries, name), None),
                    Err(error) => (
                        Vec::new(),
                        Some(format!("could not load the build list: {error}")),
                    ),
                }
            }
        }
    }

    /// Everything the Simulation page needs to draw its choices.
    pub async fn catalog(&self, refresh: bool) -> SitlCatalog {
        let (builds, error) = self.builds(refresh).await;
        SitlCatalog {
            platform: self.inner.config.platform,
            builds: builds
                .into_iter()
                .map(|build| SitlBuildInfo {
                    cached: self.is_cached(&build),
                    build,
                })
                .collect(),
            frames: sitl::frames(),
            controls: sitl::controls(),
            failures: sitl::failures(),
            error,
        }
    }

    /// Reads and checks a model file; `frame` adds the warnings for that frame.
    pub fn inspect_model(&self, path: &str, frame: Option<&str>) -> Result<SitlModel, SitlError> {
        let text = std::fs::read_to_string(path).map_err(|e| io(format!("{path}: {e}")))?;
        let mut model = sitl::parse_model(&text);
        if !sitl::launch::is_model_path(Path::new(path)) {
            model
                .errors
                .push("The file name must end in .json (SITL ignores other names)".into());
        }
        if let Some(frame) = frame.and_then(sitl::find_frame) {
            let extra = model.frame_warnings(&frame);
            model.warnings.extend(extra);
        }
        Ok(model)
    }

    async fn find_build(&self, id: &str) -> Result<SitlBuild, SitlError> {
        let (builds, error) = self.builds(false).await;
        builds
            .into_iter()
            .find(|b| b.id == id)
            .ok_or_else(|| match error {
                Some(error) => SitlError::Download(error),
                None => SitlError::UnknownBuild(id.to_owned()),
            })
    }

    /// Downloads a build (again when `force`), reporting progress in the status.
    pub async fn prepare(&self, id: &str, force: bool) -> Result<(), SitlError> {
        let _only_one = self.inner.op_lock.try_lock().map_err(|_| SitlError::Busy)?;
        let build = self.find_build(id).await?;
        self.download(&build, force).await
    }

    async fn download(&self, build: &SitlBuild, force: bool) -> Result<(), SitlError> {
        if !force && self.is_cached(build) {
            return Ok(());
        }
        let dir = self.build_dir(&build.id);
        std::fs::create_dir_all(&dir).map_err(io)?;
        let _ = std::fs::remove_file(dir.join(COMPLETE_MARKER));
        let previous = self.status().state;
        let count = build.files.len();
        let result = async {
            for (i, file) in build.files.iter().enumerate() {
                let service = self.clone();
                let (url, dest, name) = (
                    file.url.clone(),
                    dir.join(&file.file_name),
                    file.file_name.clone(),
                );
                let downloader = self.inner.config.downloader.clone();
                tokio::task::spawn_blocking(move || {
                    let mut last = 0u64;
                    downloader(&url, &dest, &mut |done, total| {
                        if done == 0 || done - last >= 256 * 1024 || Some(done) == total {
                            last = done;
                            service.update(|s| {
                                s.state = SitlState::Downloading;
                                s.download = Some(DownloadProgress {
                                    file: name.clone(),
                                    index: i + 1,
                                    count,
                                    done,
                                    total,
                                });
                            });
                        }
                    })
                })
                .await
                .map_err(io)?
                .map_err(SitlError::Download)?;
            }
            make_executable(&dir.join(&build.executable().file_name))?;
            std::fs::write(dir.join(COMPLETE_MARKER), build.label.as_bytes()).map_err(io)
        }
        .await;
        self.update(|s| {
            if s.state == SitlState::Downloading {
                s.state = previous;
            }
            s.download = None;
            if let Err(error) = &result {
                s.error = Some(error.to_string());
            }
        });
        result
    }

    /// Starts the simulator and connects the link to it. Returns once connected; the simulation
    /// settings are then applied in the background.
    pub async fn start(&self, request: SitlStartRequest) -> Result<SitlStatus, SitlError> {
        let _only_one = self.inner.op_lock.try_lock().map_err(|_| SitlError::Busy)?;
        self.stop_process().await;
        let result = self.launch(&request).await;
        if let Err(error) = &result {
            self.kill_process().await;
            if self.owns_link() {
                self.inner.link.disconnect();
            }
            let message = error.to_string();
            self.update(|s| {
                if s.state != SitlState::Exited {
                    s.state = SitlState::Idle;
                    s.pid = None;
                }
                s.error = Some(message);
                s.download = None;
            });
        }
        result
    }

    async fn launch(&self, request: &SitlStartRequest) -> Result<SitlStatus, SitlError> {
        if self.inner.config.platform == SitlPlatform::Unsupported {
            if let SitlBinary::Build { .. } = request.binary {
                return Err(SitlError::Unsupported);
            }
        }
        let frame = sitl::find_frame(&request.frame)
            .ok_or_else(|| SitlError::UnknownFrame(request.frame.clone()))?;
        for path in [&request.model_path, &request.param_path]
            .into_iter()
            .flatten()
        {
            if !Path::new(path).is_file() {
                return Err(SitlError::Missing(path.clone()));
            }
        }
        if let Some(model) = &request.model_path {
            let checked = self.inspect_model(model, Some(frame.name))?;
            if let Some(error) = checked.errors.first() {
                return Err(SitlError::Io(format!("model file: {error}")));
            }
        }

        self.update(|s| {
            *s = SitlStatus::idle(self.inner.config.base_port);
            s.state = SitlState::Starting;
            s.frame = Some(frame.label.to_owned());
            s.model = request.model_path.as_deref().map(file_label);
        });
        self.inner.log.lock().expect("sitl log lock").clear();
        self.inner.priors.lock().expect("priors lock").clear();

        let (binary, label) = match &request.binary {
            SitlBinary::Build { id } => {
                let build = self.find_build(id).await?;
                self.download(&build, false).await?;
                self.update(|s| s.state = SitlState::Starting);
                (
                    self.build_dir(&build.id)
                        .join(&build.executable().file_name),
                    build.label.clone(),
                )
            }
            SitlBinary::Custom { path } => {
                if !Path::new(path).is_file() {
                    return Err(SitlError::Missing(path.clone()));
                }
                (PathBuf::from(path), file_label(path))
            }
        };
        self.update(|s| s.build = Some(label.clone()));

        let run_dir = self.inner.config.dir.join("run");
        let defaults_dir = run_dir.join("defaults");
        let instance_dir = run_dir.join("instance0");
        std::fs::create_dir_all(&defaults_dir).map_err(io)?;
        std::fs::create_dir_all(&instance_dir).map_err(io)?;
        let mut defaults = Vec::new();
        for name in &frame.default_params {
            let text = sitl::default_param_file(name).ok_or_else(|| io(name))?;
            let path = defaults_dir.join(name);
            std::fs::write(&path, text).map_err(io)?;
            defaults.push(path);
        }
        if let Some(path) = &request.param_path {
            defaults.push(PathBuf::from(path));
        }
        let mut boot = sitl::home_params(&request.home);
        boot.push(("SIM_SPEEDUP".into(), request.speedup));
        for (id, value) in &request.settings {
            let control =
                sitl::find_control(id).ok_or_else(|| SitlError::UnknownControl(id.clone()))?;
            boot.extend(control.params.iter().map(|name| (name.to_string(), *value)));
            boot.extend(
                sitl::companion_params(id, *value)
                    .into_iter()
                    .map(|(name, v)| (name.to_owned(), v)),
            );
        }
        let sim_file = defaults_dir.join("rcs-sim.parm");
        std::fs::write(&sim_file, sitl::param_file(&boot)).map_err(io)?;
        defaults.push(sim_file);

        // The Linux SITL (4.7) refuses an absolute model path ("failed to load") but reads a name
        // relative to its working folder, so the model is staged there on every start (an edited
        // file is picked up) and passed as that name. The user's file is only read, never moved.
        let model = match &request.model_path {
            Some(path) => {
                std::fs::copy(path, instance_dir.join(STAGED_MODEL)).map_err(io)?;
                Some(PathBuf::from(STAGED_MODEL))
            }
            None => None,
        };
        let spec = LaunchSpec {
            frame: frame.name.to_owned(),
            model,
            home: request.home,
            speedup: request.speedup,
            defaults,
            wipe: request.wipe,
            instance: 0,
        };
        let port = self.inner.config.base_port;
        let args = spec.args()?;
        Self::push_log(
            &self.inner,
            format!("> {} {}", binary.display(), args.join(" ")),
        );

        let run = self.inner.run.fetch_add(1, Ordering::SeqCst) + 1;
        self.inner.port_open.store(false, Ordering::SeqCst);
        self.spawn(&binary, &args, &instance_dir, run)?;
        self.wait_for_port(port).await?;

        self.update(|s| s.state = SitlState::Connecting);
        self.connect_link(port).await?;
        self.update(|s| {
            s.state = SitlState::Running;
            s.started_ms = Some(now_ms());
            s.error = None;
        });

        let service = self.clone();
        let settings = request.settings.clone();
        tokio::spawn(async move {
            if let Err(error) = service.after_connect(run, &settings).await {
                Self::push_log(&service.inner, format!("[RCS] {error}"));
            }
        });
        Ok(self.status())
    }

    fn spawn(&self, binary: &Path, args: &[String], cwd: &Path, run: u64) -> Result<(), SitlError> {
        let mut std_command = (self.inner.config.launcher)(binary, args);
        std_command
            .current_dir(cwd)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std_command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut command = tokio::process::Command::from(std_command);
        command.kill_on_drop(true);
        let mut child = command.spawn().map_err(|e| {
            let hint = launch_hint(self.inner.config.platform, &e);
            io(format!("could not start {}: {e}{hint}", binary.display()))
        })?;
        let pid = child.id();
        if let Some(out) = child.stdout.take() {
            tokio::spawn(read_lines(self.inner.clone(), out));
        }
        if let Some(err) = child.stderr.take() {
            tokio::spawn(read_lines(self.inner.clone(), err));
        }
        let (kill_tx, kill_rx) = oneshot::channel();
        let (exited_tx, exited_rx) = watch::channel(false);
        *self.inner.process.lock().expect("process lock") = Some(Process {
            pid,
            kill: Some(kill_tx),
            exited: exited_rx,
        });
        self.update(|s| s.pid = pid);

        let service = self.clone();
        tokio::spawn(async move {
            let killed;
            let status = tokio::select! {
                status = child.wait() => { killed = false; status }
                _ = kill_rx => {
                    killed = true;
                    let _ = child.start_kill();
                    child.wait().await
                }
            };
            let code = status.ok().and_then(|s| s.code());
            // Let the output readers reach the end of the pipes, so the last lines are in the log.
            sleep(Duration::from_millis(200)).await;
            let _ = exited_tx.send(true);
            service.on_exit(run, killed, code);
        });
        Ok(())
    }

    fn on_exit(&self, run: u64, killed: bool, code: Option<i32>) {
        if self.inner.run.load(Ordering::SeqCst) != run {
            return;
        }
        *self.inner.process.lock().expect("process lock") = None;
        let was_connected = matches!(
            self.status().state,
            SitlState::Running | SitlState::Connecting
        );
        if was_connected && self.owns_link() {
            self.inner.link.disconnect();
        }
        Self::push_log(
            &self.inner,
            match code {
                Some(code) => format!("[RCS] simulator exited with code {code}"),
                None => "[RCS] simulator exited".into(),
            },
        );
        let tail = self.log_tail(6);
        self.update(|s| {
            s.pid = None;
            s.exit_code = code;
            s.link = None;
            s.available.clear();
            s.values.clear();
            s.failures.clear();
            if killed || s.state == SitlState::Stopping {
                s.state = SitlState::Idle;
            } else {
                s.state = SitlState::Exited;
                s.error = Some(format!(
                    "the simulator stopped (exit code {}). Last output:\n{tail}",
                    code.map_or("?".to_string(), |c| c.to_string())
                ));
            }
        });
    }

    fn process_running(&self) -> bool {
        self.inner
            .process
            .lock()
            .expect("process lock")
            .as_ref()
            .is_some_and(|p| !*p.exited.borrow())
    }

    /// Waits until the simulator says its port listens. Never probes the port: SITL takes the
    /// first client as its GCS and exits when that client goes away. A build that prints nothing
    /// recognisable gets a few seconds, then the link's own connect retries take over.
    async fn wait_for_port(&self, port: u16) -> Result<(), SitlError> {
        let started = Instant::now();
        let deadline = started + self.inner.config.connect_timeout;
        let quiet_limit = Duration::from_secs(8).min(self.inner.config.connect_timeout);
        loop {
            if !self.process_running() {
                return Err(SitlError::Exited(self.log_tail(6)));
            }
            if self.inner.port_open.load(Ordering::SeqCst) || started.elapsed() >= quiet_limit {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(SitlError::Timeout(port));
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    /// Connects the link to the simulator's TCP port and remembers that connection as ours.
    async fn connect_link(&self, port: u16) -> Result<(), SitlError> {
        let config = ConnectionConfig::Tcp {
            host: "127.0.0.1".into(),
            port,
        };
        // The port may need a moment after the log line (or a quiet build may still be booting).
        let deadline = Instant::now() + self.inner.config.connect_timeout;
        loop {
            match self.inner.link.connect(config.clone()).await {
                Ok(()) => break,
                Err(error) if Instant::now() >= deadline => return Err(error.into()),
                Err(_) if !self.process_running() => {
                    return Err(SitlError::Exited(self.log_tail(6)))
                }
                Err(_) => sleep(Duration::from_millis(500)).await,
            }
        }
        let description = self.inner.link.link_info().description;
        *self
            .inner
            .link_description
            .lock()
            .expect("link description lock") = Some(description.clone());
        self.update(|s| s.link = Some(description));
        Ok(())
    }

    /// Connects the link to the running simulator again (after the user connected elsewhere).
    pub async fn reconnect(&self) -> Result<(), SitlError> {
        let _guard = self.inner.op_lock.try_lock().map_err(|_| SitlError::Busy)?;
        if !self.process_running() || self.status().state != SitlState::Running {
            return Err(SitlError::NotRunning);
        }
        if self.owns_link() {
            return Ok(());
        }
        self.connect_link(self.inner.config.base_port).await?;
        let run = self.inner.run.load(Ordering::SeqCst);
        let service = self.clone();
        tokio::spawn(async move {
            // Nothing to apply again: the simulator kept its values; this only refreshes them.
            if let Err(error) = service.after_connect(run, &BTreeMap::new()).await {
                Self::push_log(&service.inner, format!("[RCS] {error}"));
            }
        });
        Ok(())
    }

    fn owns_link(&self) -> bool {
        let ours = self
            .inner
            .link_description
            .lock()
            .expect("link description lock")
            .clone();
        let info = self.inner.link.link_info();
        info.state != LinkState::Disconnected && ours.is_some_and(|d| d == info.description)
    }

    /// Asks the process to end and waits for it (5 s at most).
    async fn kill_process(&self) {
        let (kill, mut exited) = {
            let mut process = self.inner.process.lock().expect("process lock");
            match process.as_mut() {
                Some(p) => (p.kill.take(), p.exited.clone()),
                None => return,
            }
        };
        if let Some(kill) = kill {
            let _ = kill.send(());
        }
        let _ = timeout(Duration::from_secs(5), exited.wait_for(|done| *done)).await;
    }

    async fn stop_process(&self) {
        if !self.process_running() {
            return;
        }
        self.update(|s| s.state = SitlState::Stopping);
        if self.owns_link() {
            self.inner.link.disconnect();
        }
        self.kill_process().await;
    }

    /// Disconnects and ends the simulator.
    pub async fn stop(&self) {
        self.stop_process().await;
        self.update(|s| {
            s.state = SitlState::Idle;
            s.pid = None;
            s.error = None;
            s.link = None;
            s.available.clear();
            s.values.clear();
            s.failures.clear();
        });
    }

    /// Ends the simulator without an async runtime (application exit).
    pub fn shutdown(&self) {
        let pid = {
            let mut process = self.inner.process.lock().expect("process lock");
            let Some(p) = process.as_mut() else {
                return;
            };
            if let Some(kill) = p.kill.take() {
                let _ = kill.send(());
            }
            p.pid
        };
        if let Some(pid) = pid {
            kill_pid(pid);
        }
    }

    /// Waits for the vehicle, finds which settings this build has, then applies the page's values.
    async fn after_connect(
        &self,
        run: u64,
        settings: &BTreeMap<String, f64>,
    ) -> Result<(), SitlError> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.inner.link.selected_vehicle().is_err() {
            if Instant::now() >= deadline || self.inner.run.load(Ordering::SeqCst) != run {
                return Err(SitlError::Link(LinkError::NoVehicle));
            }
            sleep(Duration::from_millis(200)).await;
        }
        self.probe().await?;
        for (id, value) in settings {
            if let Err(error) = self.apply_control(id, *value, true).await {
                Self::push_log(&self.inner, format!("[RCS] {id}: {error}"));
            }
        }
        Ok(())
    }

    /// Reads every `SIM_*` parameter the page can touch; the ones answered are available.
    pub async fn probe(&self) -> Result<(), SitlError> {
        let (vehicle, _) = self.inner.link.selected_vehicle()?;
        let names = sitl::all_params();
        let mut packets = self.inner.link.subscribe_packets();
        let mut found: BTreeMap<String, f64> = BTreeMap::new();
        // ArduPilot keeps only a short queue of parameter reads (20) and drops the rest, and right
        // after boot it can go quiet for seconds, so silence alone proves nothing. Ask in batches of
        // 7 and end each batch with a name already answered that has no read still in flight (the
        // anchor, so its answer cannot be a late one from an earlier batch): reads are answered in
        // order, so once the anchor's answer is back, a name of the batch still unanswered was not
        // there. Twice that, in two batches, and the name is absent from this build. A batch whose
        // anchor did not come back is asked again, until the deadline.
        let mut absent: Vec<&str> = Vec::new();
        let mut strikes: BTreeMap<&str, u8> = BTreeMap::new();
        // Reads sent and not answered yet, per name (a dropped read stays here for good).
        let mut in_flight: BTreeMap<String, u32> = BTreeMap::new();
        let overall = Instant::now() + PROBE_TIME;
        while Instant::now() < overall {
            let undecided: Vec<&str> = names
                .iter()
                .copied()
                .filter(|n| !found.contains_key(*n) && !absent.contains(n))
                .collect();
            if undecided.is_empty() {
                break;
            }
            for batch in undecided.chunks(7) {
                if Instant::now() >= overall {
                    break;
                }
                let anchor: Option<String> = found
                    .keys()
                    .find(|n| in_flight.get(*n).copied().unwrap_or(0) == 0)
                    .cloned();
                for name in batch.iter().copied().chain(anchor.as_deref()) {
                    *in_flight.entry(name.to_owned()).or_default() += 1;
                    self.inner.link.send(&MavMessage::PARAM_REQUEST_READ(
                        PARAM_REQUEST_READ_DATA {
                            param_index: -1,
                            target_system: vehicle.system_id,
                            target_component: vehicle.component_id,
                            param_id: name.into(),
                        },
                    ))?;
                }
                let deadline = Instant::now() + Duration::from_millis(700);
                let mut anchor_back = false;
                let mut lagged = false;
                while !anchor_back && batch.iter().any(|n| !found.contains_key(*n)) {
                    match timeout_at(deadline, packets.recv()).await {
                        Ok(Ok(packet)) => {
                            if let MavMessage::PARAM_VALUE(p) = &packet.message {
                                let name = param_name(&p.param_id[..]);
                                if anchor.as_deref() == Some(name.as_str()) {
                                    anchor_back = true;
                                }
                                if let Some(count) = in_flight.get_mut(&name) {
                                    *count = count.saturating_sub(1);
                                }
                                if names.contains(&name.as_str()) {
                                    found.insert(name, f64::from(p.param_value));
                                }
                            }
                        }
                        // Answers may have been lost: decide nothing from this batch.
                        Ok(Err(broadcast::error::RecvError::Lagged(_))) => lagged = true,
                        Ok(Err(broadcast::error::RecvError::Closed)) | Err(_) => break,
                    }
                }
                if anchor_back && !lagged {
                    for name in batch.iter().filter(|n| !found.contains_key(**n)) {
                        let count = strikes.entry(name).or_default();
                        *count += 1;
                        if *count >= 2 {
                            absent.push(name);
                        }
                    }
                }
            }
        }
        self.update(|s| {
            s.available = found.keys().cloned().collect();
            s.values = found;
        });
        Ok(())
    }

    fn available(&self, name: &str) -> bool {
        self.inner
            .status
            .lock()
            .expect("sitl status lock")
            .available
            .iter()
            .any(|n| n == name)
    }

    fn current_value(&self, name: &str) -> Option<f64> {
        self.inner
            .status
            .lock()
            .expect("sitl status lock")
            .values
            .get(name)
            .copied()
    }

    /// Writes one `SIM_*` parameter and returns the value the simulator echoed.
    pub async fn set_param(&self, name: &str, value: f64) -> Result<f64, SitlError> {
        if !name.starts_with("SIM_") || name.len() > 16 {
            return Err(SitlError::NotSimParam(name.to_owned()));
        }
        self.write_param(name, value).await
    }

    /// PARAM_SET with the echo checked. Callers decide which names are allowed.
    async fn write_param(&self, name: &str, value: f64) -> Result<f64, SitlError> {
        if self.status().state != SitlState::Running {
            return Err(SitlError::NotRunning);
        }
        // Never write SIM_* parameters to a vehicle the user connected to since.
        if !self.owns_link() {
            return Err(SitlError::Detached);
        }
        let (vehicle, _) = self.inner.link.selected_vehicle()?;
        let mut packets = self.inner.link.subscribe_packets();
        for _ in 0..3 {
            // ArduPilot stores the value with the parameter's own type, whatever type is sent.
            self.inner
                .link
                .send(&MavMessage::PARAM_SET(PARAM_SET_DATA {
                    param_value: value as f32,
                    target_system: vehicle.system_id,
                    target_component: vehicle.component_id,
                    param_id: name.into(),
                    param_type: MavParamType::MAV_PARAM_TYPE_REAL32,
                }))?;
            let deadline = Instant::now() + Duration::from_millis(800);
            loop {
                match timeout_at(deadline, packets.recv()).await {
                    Ok(Ok(packet)) => {
                        if let MavMessage::PARAM_VALUE(p) = &packet.message {
                            if param_name(&p.param_id[..]) == name {
                                let echoed = f64::from(p.param_value);
                                self.update(|s| {
                                    s.values.insert(name.to_owned(), echoed);
                                    if name.starts_with("SIM_")
                                        && !s.available.iter().any(|n| n == name)
                                    {
                                        s.available.push(name.to_owned());
                                        s.available.sort();
                                    }
                                });
                                return Ok(echoed);
                            }
                        }
                    }
                    Ok(Err(broadcast::error::RecvError::Lagged(_))) => {}
                    Ok(Err(broadcast::error::RecvError::Closed)) | Err(_) => break,
                }
            }
        }
        Err(SitlError::NoEcho(name.to_owned()))
    }

    async fn apply_control(
        &self,
        id: &str,
        value: f64,
        only_changes: bool,
    ) -> Result<(), SitlError> {
        let control =
            sitl::find_control(id).ok_or_else(|| SitlError::UnknownControl(id.to_owned()))?;
        let names: Vec<&str> = control
            .params
            .iter()
            .copied()
            .filter(|n| self.available(n))
            .collect();
        if names.is_empty() {
            return Err(SitlError::NotAvailable(control.params.join(" / ")));
        }
        for name in names {
            let same = self
                .current_value(name)
                .is_some_and(|v| (v - value).abs() < 1e-6);
            if !(only_changes && same) {
                self.set_param(name, value).await?;
            }
        }
        // The autopilot's own copies of a setting; a vehicle without one is not an error.
        for (name, companion) in sitl::companion_params(id, value) {
            if let Err(error) = self.write_param(name, companion).await {
                Self::push_log(&self.inner, format!("[RCS] {name}: {error}"));
            }
        }
        Ok(())
    }

    /// Changes one simulation setting (by control id).
    pub async fn set_control(&self, id: &str, value: f64) -> Result<(), SitlError> {
        self.apply_control(id, value, false).await
    }

    /// Starts or ends a failure. For motor failures `value` is the bitmask of failed motors.
    pub async fn set_failure(
        &self,
        id: &str,
        active: bool,
        value: Option<f64>,
    ) -> Result<(), SitlError> {
        let failure =
            sitl::find_failure(id).ok_or_else(|| SitlError::UnknownFailure(id.to_owned()))?;
        let variant = failure
            .usable_variant(|name| self.available(name))
            .cloned()
            .ok_or_else(|| {
                SitlError::NotAvailable(
                    failure
                        .variants
                        .first()
                        .map(|v| v.params().collect::<Vec<_>>().join(", "))
                        .unwrap_or_default(),
                )
            })?;
        let mut writes: Vec<(String, f64)> = Vec::new();
        match (failure.kind, active) {
            (FailureKind::Kick, true) => {
                writes.extend(variant.on.iter().map(|(n, v)| (n.to_string(), *v)));
            }
            (FailureKind::Kick, false) => return Ok(()),
            (_, true) => {
                let on: Vec<(String, f64)> = variant
                    .on
                    .iter()
                    .map(|(n, v)| {
                        let v = if failure.kind == FailureKind::Motors {
                            value.unwrap_or(1.0)
                        } else {
                            *v
                        };
                        (n.to_string(), v)
                    })
                    .collect();
                {
                    let mut priors = self.inner.priors.lock().expect("priors lock");
                    priors.entry(id.to_owned()).or_insert_with(|| {
                        on.iter()
                            .filter_map(|(n, _)| self.current_value(n).map(|v| (n.clone(), v)))
                            .collect()
                    });
                }
                writes = on;
            }
            (_, false) => {
                let prior = self.inner.priors.lock().expect("priors lock").remove(id);
                writes = variant
                    .off
                    .iter()
                    .map(|(n, v)| (n.to_string(), *v))
                    .collect();
                if let Some(prior) = prior {
                    for (name, value) in prior {
                        if let Some(slot) = writes.iter_mut().find(|(n, _)| *n == name) {
                            // A prior "failed" value (set before RCS) is not worth restoring.
                            if failure.kind != FailureKind::Motors {
                                slot.1 = value;
                            }
                        }
                    }
                }
            }
        }
        for (name, value) in &writes {
            self.set_param(name, *value).await?;
        }
        if failure.kind != FailureKind::Kick {
            self.update(|s| {
                s.failures.retain(|f| f.id != id);
                if active {
                    s.failures.push(ActiveFailure {
                        id: id.to_owned(),
                        value: value.unwrap_or(1.0),
                    });
                }
            });
        }
        Ok(())
    }

    /// Switches every active failure off.
    pub async fn clear_failures(&self) -> Result<(), SitlError> {
        let active: Vec<String> = self.status().failures.into_iter().map(|f| f.id).collect();
        let mut first_error = None;
        for id in active {
            if let Err(error) = self.set_failure(&id, false, None).await {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

fn param_name(raw: &[u8]) -> String {
    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).into_owned()
}

async fn read_lines(inner: Arc<Inner>, stream: impl AsyncRead + Unpin) {
    let mut lines = BufReader::new(stream).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim_end().to_owned();
        if !line.is_empty() {
            SitlService::push_log(&inner, line);
        }
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), SitlError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).map_err(io)
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), SitlError> {
    Ok(())
}

fn kill_pid(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_hint_only_for_exec_format_error_on_arm() {
        let enoexec = std::io::Error::from_raw_os_error(8);
        let enoent = std::io::Error::from_raw_os_error(2);
        assert!(launch_hint(SitlPlatform::LinuxArm, &enoexec).contains("32-bit"));
        assert_eq!(launch_hint(SitlPlatform::LinuxArm, &enoent), "");
        assert_eq!(launch_hint(SitlPlatform::LinuxX64, &enoexec), "");
        assert_eq!(launch_hint(SitlPlatform::Windows, &enoexec), "");
    }

    #[test]
    fn status_matches_the_ui_contract() {
        let mut status = SitlStatus::idle(5760);
        status.state = SitlState::Running;
        status.download = Some(DownloadProgress {
            file: "ArduCopter.exe".into(),
            index: 1,
            count: 11,
            done: 10,
            total: Some(20),
        });
        status.values.insert("SIM_WIND_SPD".into(), 3.0);
        status.failures.push(ActiveFailure {
            id: "gps_loss".into(),
            value: 1.0,
        });
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["state"], "running");
        assert_eq!(json["startedMs"], serde_json::Value::Null);
        assert_eq!(json["exitCode"], serde_json::Value::Null);
        assert_eq!(json["download"]["file"], "ArduCopter.exe");
        assert_eq!(json["values"]["SIM_WIND_SPD"], 3.0);
        assert_eq!(json["failures"][0]["id"], "gps_loss");
        assert_eq!(json["port"], 5760);
    }

    #[test]
    fn start_request_parses_from_the_ui_json() {
        let request: SitlStartRequest = serde_json::from_value(serde_json::json!({
            "binary": {"type": "build", "id": "stable"},
            "frame": "octa-quad",
            "modelPath": "C:\\models\\heavy_octa.json",
            "paramPath": null,
            "home": {"lat": -15.78, "lon": -47.93, "alt": 1172.0, "heading": 90.0},
            "speedup": 1.0,
            "wipe": true,
            "settings": {"wind_speed": 5.0}
        }))
        .unwrap();
        assert_eq!(
            request.binary,
            SitlBinary::Build {
                id: "stable".into()
            }
        );
        assert_eq!(request.settings["wind_speed"], 5.0);
        let custom: SitlBinary =
            serde_json::from_value(serde_json::json!({"type": "custom", "path": "/x/arducopter"}))
                .unwrap();
        assert_eq!(
            custom,
            SitlBinary::Custom {
                path: "/x/arducopter".into()
            }
        );
    }

    #[test]
    fn catalog_builds_serialize_flat() {
        let info = SitlBuildInfo {
            build: sitl::windows_builds().remove(0),
            cached: true,
        };
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["id"], "stable");
        assert_eq!(json["kind"], "stable");
        assert_eq!(json["cached"], true);
        assert_eq!(json["files"][0]["fileName"], "ArduCopter.exe");
    }
}
