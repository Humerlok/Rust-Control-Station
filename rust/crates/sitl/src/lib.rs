//! Pure pieces of the ArduPilot SITL simulator integration (no I/O): the copter frames and their
//! default parameter files, the JSON frame model checker, the SITL command line, the catalog of
//! downloadable SITL builds and the simulation settings and failures as `SIM_*` parameters.
//! `control-station-link`'s `SitlService` downloads, starts and talks to the simulator.
pub mod catalog;
pub mod controls;
pub mod frames;
pub mod launch;
pub mod model;

pub use catalog::{
    cache_folder, linux_builds, windows_builds, BuildFile, BuildKind, SitlBuild, SitlPlatform,
};
pub use controls::{
    all_params, companion_params, controls, failures, find_control, find_failure, ControlGroup,
    ControlKind, Failure, FailureKind, FailureVariant, SimControl, ENGINE_THRUST_PARAM,
};
pub use frames::{default_param_file, find_frame, frames, Frame, FrameGroup, FrameMotor};
pub use launch::{home_params, param_file, Home, LaunchError, LaunchSpec, BASE_TCP_PORT};
pub use model::{parse_model, ModelField, ModelMotor, SitlModel};
