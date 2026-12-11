//! Connection manager: opens a transport, parses MAVLink, tracks vehicles and link statistics,
//! and sends commands with ACK handling. The desktop shell talks only to [`LinkManager`].
mod calibration;
mod dronecan;
mod dronecan_inspector;
mod firmware;
mod ftp;
mod inspector;
mod joystick;
#[cfg(windows)]
mod joystick_dinput;
#[cfg(not(windows))]
mod joystick_gilrs;
mod joystick_input;
mod logs;
mod manager;
mod mission;
mod motor_test;
mod params;
mod replay;
mod scan;
mod sitl;
mod types;

pub use calibration::{
    CalState, CalibrationKind, CalibrationService, CalibrationState, ParamWriter, RadioCal,
};
pub use control_station_firmware::{BoardInfo, Firmware, ManifestEntry};
pub use control_station_joystick::JoystickConfig;
pub use control_station_mavftp::{DirEntry, FtpError};
pub use control_station_mission::MissionItem;
pub use dronecan::{
    Allocation, AllocationState, DroneCanLog, DroneCanNode, DroneCanService, DroneCanState,
    DroneCanTiming, FirmwareUpdateState, NodeImageInfo, NodeParam, NodeParamValue,
    ParamsProgress as NodeParamsProgress, UpdatePhase, GCS_NODE_ID,
};
pub use firmware::{FirmwareService, FirmwareServiceError, FirmwareTiming, FlashProgress};
pub use ftp::{
    describe_errno, FtpProgress, FtpService, FtpServiceError, FtpTiming, PARAM_PCK_PATH,
};
pub use inspector::{InspectorField, InspectorMessage, InspectorService, InspectorSnapshot};
pub use joystick::{
    JoystickService, ParamReader, RELEASE_BURST, RELEASE_GAP, STALE_AFTER, TICK as JOYSTICK_TICK,
};
#[cfg(windows)]
pub use joystick_dinput::DirectInputSource;
#[cfg(not(windows))]
pub use joystick_gilrs::GilrsSource;
pub use joystick_input::InputSource;

/// The joystick reader of this operating system: DirectInput on Windows, evdev elsewhere.
#[cfg(windows)]
pub type SystemInputSource = DirectInputSource;
/// The joystick reader of this operating system: DirectInput on Windows, evdev elsewhere.
#[cfg(not(windows))]
pub type SystemInputSource = GilrsSource;
pub use logs::{
    LogEntry, LogError, LogMethod, LogProgress, LogService, LogSource, LogTiming, LOG_DATA_LEN,
    LOG_DIR,
};
pub use manager::{LinkManager, Timing};
pub use mission::{
    MissionError, MissionKind, MissionPhase, MissionProgress, MissionService, MissionTiming,
};
pub use motor_test::{
    validate as validate_motor_test, EscReading, MotorFrame, MotorSlot, MotorTestRequest,
    MotorTestService, MotorTestState, SpinParam, HIGH_THROTTLE_PERCENT, MAX_SECONDS,
    MAX_SPIN_PERCENT,
};
pub use params::{ParamError, ParamProgress, ParamService, ParamTiming};
pub use sitl::{
    ActiveFailure, DownloadProgress, Downloader, Fetcher as SitlFetcher, Launcher, SitlBinary,
    SitlBuildInfo, SitlCatalog, SitlConfig, SitlError, SitlService, SitlStartRequest, SitlState,
    SitlStatus,
};
pub use types::{
    AxisValue, ConnectionConfig, DeviceInfo, JoystickState, LinkError, LinkEvent, LinkInfo,
    LinkState, LinkStats, ReplayStatus, TelemetrySnapshot, VehicleSummary,
};
