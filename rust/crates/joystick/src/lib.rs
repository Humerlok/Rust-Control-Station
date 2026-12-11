//! Joystick profile and mixer: pure logic that turns what a joystick reports (axes, buttons, POV
//! hat) into RC channel values or a `MANUAL_CONTROL` frame plus button events, with the same
//! math as the legacy Mission Planner joystick. No I/O, no clock, no async: reading the device
//! and sending MAVLink live in `control_station_link`.
mod config;
mod input;
mod mixer;

pub use config::{
    AxisSource, ButtonAction, ButtonConfig, ChannelConfig, JoystickConfig, BUTTON_SLOTS, CHANNELS,
};
pub use input::{InputSnapshot, RcRanges, DEFAULT_MAX, DEFAULT_MIN, DEFAULT_TRIM};
pub use mixer::{
    expo, override_wire, ButtonEvent, ManualControl, Mixer, MixerOutput, MANUAL_INVALID,
    NOT_CONTROLLED, RELEASE_RAW,
};
