//! The joystick profile the UI edits and the backend runs: what each RC channel reads and what
//! each button does. It is the JSON contract between the desktop UI and `control-station-link`,
//! so every name here is camelCase and the enums are internally tagged with `"type"`.
//!
//! Device inputs are identified by the raw codes the operating system reports (`u32`, stable for
//! a given device), because flight sticks and radios in USB mode have no standard layout.
use serde::{Deserialize, Serialize};

/// RC channels a profile always describes (`RC_CHANNELS_OVERRIDE` carries 18).
pub const CHANNELS: usize = 18;
/// Button slots of a profile, as in the Mission Planner setup screen.
pub const BUTTON_SLOTS: usize = 16;

/// Where the value of an RC channel comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AxisSource {
    /// Not controlled: the channel is sent as "ignore" and the radio keeps it.
    #[default]
    None,
    /// Held at the channel's trim value.
    Pass,
    /// Sent as `UINT16_MAX`, like the legacy `UINT16_MAX` axis (the vehicle ignores the channel).
    Release,
    /// A raw device axis.
    Axis { code: u32 },
    /// The POV hat, up/down, integrated over time (legacy `Hatud1`).
    HatUpDown,
    /// The POV hat, left/right, integrated over time (legacy `Hatlr2`).
    HatLeftRight,
    /// Driven by a `ButtonAxis0` button action (legacy `Custom1`).
    ButtonAxis0,
    /// Driven by a `ButtonAxis1` button action (legacy `Custom2`).
    ButtonAxis1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChannelConfig {
    pub source: AxisSource,
    pub reverse: bool,
    /// Expo in percent, 0 = linear (the legacy tent-shaped formula, see [`crate::expo`]).
    pub expo: i32,
}

/// What a button does. Numbers are `f32` because the JSON numbers may be integers or not and the
/// MAVLink parameters they feed are floats anyway.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ButtonAction {
    ChangeMode {
        mode: String,
    },
    /// Momentary: relay on while pressed, off on release.
    SetRelay {
        relay: f32,
    },
    RepeatRelay {
        relay: f32,
        repeat: f32,
        time: f32,
    },
    SetServo {
        servo: f32,
        pwm: f32,
    },
    #[serde(rename_all = "camelCase")]
    RepeatServo {
        servo: f32,
        pwm: f32,
        repeat: f32,
        delay_ms: f32,
    },
    Arm,
    Disarm,
    DigicamControl,
    TakeOff {
        altitude: f32,
    },
    MountMode {
        mode: f32,
    },
    TogglePanStab,
    GimbalPntTrack,
    MountControl0,
    /// Press moves the `ButtonAxis0` channel to `max`, release back to `min` (PWM).
    #[serde(rename = "buttonAxis0")]
    ButtonAxis0 {
        min: f32,
        max: f32,
    },
    #[serde(rename = "buttonAxis1")]
    ButtonAxis1 {
        min: f32,
        max: f32,
    },
}

impl Default for ButtonAction {
    fn default() -> Self {
        Self::ChangeMode {
            mode: String::new(),
        }
    }
}

impl ButtonAction {
    /// Only these actions also act when the button is released (as in the legacy tool).
    pub fn acts_on_release(&self) -> bool {
        matches!(
            self,
            Self::SetRelay { .. } | Self::ButtonAxis0 { .. } | Self::ButtonAxis1 { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ButtonConfig {
    /// Raw device button code; `None` = slot not assigned.
    pub button: Option<u32>,
    pub action: ButtonAction,
}

/// A whole profile. `channels` and `buttons` always hold [`CHANNELS`] and [`BUTTON_SLOTS`]
/// entries after [`normalized`](Self::normalized); deserialization accepts shorter or longer
/// lists so an old or hand-edited file still loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct JoystickConfig {
    /// Device name as listed by the backend; `None` = none chosen yet.
    pub device: Option<String>,
    /// Mixes channels 1 and 2 as elevons (flying wing), like the legacy "Elevons" checkbox.
    pub elevons: bool,
    /// Sends `MANUAL_CONTROL` instead of `RC_CHANNELS_OVERRIDE`.
    pub manual_control: bool,
    pub channels: Vec<ChannelConfig>,
    pub buttons: Vec<ButtonConfig>,
}

impl Default for JoystickConfig {
    fn default() -> Self {
        Self {
            device: None,
            elevons: false,
            manual_control: false,
            channels: vec![ChannelConfig::default(); CHANNELS],
            buttons: vec![ButtonConfig::default(); BUTTON_SLOTS],
        }
    }
}

impl JoystickConfig {
    /// Pads or truncates the lists to their fixed sizes.
    pub fn normalized(mut self) -> Self {
        self.channels.resize(CHANNELS, ChannelConfig::default());
        self.buttons.resize(BUTTON_SLOTS, ButtonConfig::default());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_match_the_contract() {
        let config = JoystickConfig::default();
        assert_eq!(config.channels.len(), 18);
        assert_eq!(config.buttons.len(), 16);
        let value = serde_json::to_value(&config).unwrap();
        assert_eq!(value["device"], serde_json::Value::Null);
        assert_eq!(value["manualControl"], false);
        assert_eq!(
            value["channels"][0],
            json!({"source": {"type": "none"}, "reverse": false, "expo": 0})
        );
        assert_eq!(
            value["buttons"][15],
            json!({"button": null, "action": {"type": "changeMode", "mode": ""}})
        );
    }

    #[test]
    fn every_axis_source_uses_its_contract_tag() {
        let cases = [
            (AxisSource::None, json!({"type": "none"})),
            (AxisSource::Pass, json!({"type": "pass"})),
            (AxisSource::Release, json!({"type": "release"})),
            (
                AxisSource::Axis { code: 65_537 },
                json!({"type": "axis", "code": 65_537}),
            ),
            (AxisSource::HatUpDown, json!({"type": "hatUpDown"})),
            (AxisSource::HatLeftRight, json!({"type": "hatLeftRight"})),
            (AxisSource::ButtonAxis0, json!({"type": "buttonAxis0"})),
            (AxisSource::ButtonAxis1, json!({"type": "buttonAxis1"})),
        ];
        for (source, expected) in cases {
            assert_eq!(serde_json::to_value(source).unwrap(), expected);
            assert_eq!(
                serde_json::from_value::<AxisSource>(expected).unwrap(),
                source
            );
        }
    }

    #[test]
    fn every_button_action_uses_its_contract_tag() {
        let cases = [
            (
                ButtonAction::ChangeMode {
                    mode: "Loiter".into(),
                },
                json!({"type": "changeMode", "mode": "Loiter"}),
            ),
            (
                ButtonAction::SetRelay { relay: 2.0 },
                json!({"type": "setRelay", "relay": 2.0}),
            ),
            (
                ButtonAction::RepeatRelay {
                    relay: 1.0,
                    repeat: 3.0,
                    time: 2.0,
                },
                json!({"type": "repeatRelay", "relay": 1.0, "repeat": 3.0, "time": 2.0}),
            ),
            (
                ButtonAction::SetServo {
                    servo: 9.0,
                    pwm: 1900.0,
                },
                json!({"type": "setServo", "servo": 9.0, "pwm": 1900.0}),
            ),
            (
                ButtonAction::RepeatServo {
                    servo: 9.0,
                    pwm: 1900.0,
                    repeat: 2.0,
                    delay_ms: 500.0,
                },
                json!({"type": "repeatServo", "servo": 9.0, "pwm": 1900.0, "repeat": 2.0, "delayMs": 500.0}),
            ),
            (ButtonAction::Arm, json!({"type": "arm"})),
            (ButtonAction::Disarm, json!({"type": "disarm"})),
            (
                ButtonAction::DigicamControl,
                json!({"type": "digicamControl"}),
            ),
            (
                ButtonAction::TakeOff { altitude: 10.0 },
                json!({"type": "takeOff", "altitude": 10.0}),
            ),
            (
                ButtonAction::MountMode { mode: 3.0 },
                json!({"type": "mountMode", "mode": 3.0}),
            ),
            (
                ButtonAction::TogglePanStab,
                json!({"type": "togglePanStab"}),
            ),
            (
                ButtonAction::GimbalPntTrack,
                json!({"type": "gimbalPntTrack"}),
            ),
            (
                ButtonAction::MountControl0,
                json!({"type": "mountControl0"}),
            ),
            (
                ButtonAction::ButtonAxis0 {
                    min: 1000.0,
                    max: 2000.0,
                },
                json!({"type": "buttonAxis0", "min": 1000.0, "max": 2000.0}),
            ),
            (
                ButtonAction::ButtonAxis1 {
                    min: 1100.0,
                    max: 1900.0,
                },
                json!({"type": "buttonAxis1", "min": 1100.0, "max": 1900.0}),
            ),
        ];
        for (action, expected) in cases {
            assert_eq!(serde_json::to_value(&action).unwrap(), expected);
            assert_eq!(
                serde_json::from_value::<ButtonAction>(expected).unwrap(),
                action
            );
        }
    }

    #[test]
    fn integers_are_accepted_where_numbers_are_floats() {
        let action: ButtonAction =
            serde_json::from_value(json!({"type": "takeOff", "altitude": 10})).unwrap();
        assert_eq!(action, ButtonAction::TakeOff { altitude: 10.0 });
    }

    #[test]
    fn short_lists_are_padded_and_long_ones_truncated() {
        let config: JoystickConfig = serde_json::from_value(json!({
            "elevons": true,
            "channels": [{"source": {"type": "pass"}, "reverse": true, "expo": 30}],
        }))
        .unwrap();
        assert!(config.elevons);
        let config = config.normalized();
        assert_eq!(config.channels.len(), 18);
        assert_eq!(config.buttons.len(), 16);
        assert_eq!(config.channels[0].expo, 30);
        assert_eq!(config.channels[1], ChannelConfig::default());

        let mut long = JoystickConfig::default();
        long.channels.resize(30, ChannelConfig::default());
        assert_eq!(long.normalized().channels.len(), 18);
    }

    #[test]
    fn only_relay_and_button_axes_act_on_release() {
        assert!(ButtonAction::SetRelay { relay: 1.0 }.acts_on_release());
        assert!(ButtonAction::ButtonAxis0 { min: 0.0, max: 1.0 }.acts_on_release());
        assert!(!ButtonAction::Arm.acts_on_release());
        assert!(!ButtonAction::default().acts_on_release());
    }
}
