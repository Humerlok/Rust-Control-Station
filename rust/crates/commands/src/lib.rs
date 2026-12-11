//! Builders for the MAVLink messages behind the UI actions (arm, mode, reboot, takeoff, ...).
//!
//! Everything here is pure: it only builds `MavMessage`s and the `ACTIONS` list shown by the UI.
//! Sending, ACK waiting and retries live in `control_station_link::LinkManager`.

// ArduPilot firmware still depends on REQUEST_DATA_STREAM and MISSION_SET_CURRENT, which the
// MAVLink dialect marks as superseded.
#![allow(deprecated)]

use control_station_ardupilot_meta::VehicleType;
use control_station_mavlink::{
    dialect::{
        MavCmd, MavDataStream, MavFrame, COMMAND_INT_DATA, COMMAND_LONG_DATA, MANUAL_CONTROL_DATA,
        MISSION_SET_CURRENT_DATA, RC_CHANNELS_OVERRIDE_DATA, REQUEST_DATA_STREAM_DATA,
    },
    MavMessage,
};
use control_station_vehicle_state::VehicleId;
use serde::Serialize;

/// Magic values that make ArduPilot arm or disarm despite failing pre-arm / safety checks.
const FORCE_ARM: f32 = 2989.0;
const FORCE_DISARM: f32 = 21196.0;

pub fn command_long(target: VehicleId, command: MavCmd, p: [f32; 7]) -> MavMessage {
    MavMessage::COMMAND_LONG(COMMAND_LONG_DATA {
        param1: p[0],
        param2: p[1],
        param3: p[2],
        param4: p[3],
        param5: p[4],
        param6: p[5],
        param7: p[6],
        command,
        target_system: target.system_id,
        target_component: target.component_id,
        confirmation: 0,
    })
}

/// COMMAND_INT with a global frame: `lat`/`lon` are degrees, `alt_m` is in the frame's reference.
pub fn command_int_global(
    target: VehicleId,
    command: MavCmd,
    frame: MavFrame,
    p: [f32; 4],
    lat: f64,
    lon: f64,
    alt_m: f32,
) -> MavMessage {
    MavMessage::COMMAND_INT(COMMAND_INT_DATA {
        param1: p[0],
        param2: p[1],
        param3: p[2],
        param4: p[3],
        x: (lat * 1e7).round() as i32,
        y: (lon * 1e7).round() as i32,
        z: alt_m,
        command,
        target_system: target.system_id,
        target_component: target.component_id,
        frame,
        current: 0,
        autocontinue: 0,
    })
}

pub fn arm_disarm(target: VehicleId, arm: bool, force: bool) -> MavMessage {
    let force_value = match (arm, force) {
        (_, false) => 0.0,
        (true, true) => FORCE_ARM,
        (false, true) => FORCE_DISARM,
    };
    command_long(
        target,
        MavCmd::MAV_CMD_COMPONENT_ARM_DISARM,
        [
            if arm { 1.0 } else { 0.0 },
            force_value,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
    )
}

/// `MAV_CMD_DO_SET_MODE` with the custom-mode flag set (ArduPilot flight mode number).
pub fn set_mode(target: VehicleId, custom_mode: u32) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_DO_SET_MODE,
        [1.0, custom_mode as f32, 0.0, 0.0, 0.0, 0.0, 0.0],
    )
}

pub fn reboot(target: VehicleId) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN,
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    )
}

/// Reboots into the bootloader and stays there until firmware is flashed or the bootloader
/// is told to boot (`MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN` with param1 = 3).
pub fn reboot_to_bootloader(target: VehicleId) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN,
        [3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    )
}

/// `MAV_CMD_SET_MESSAGE_INTERVAL`: stream one message every `interval_us` microseconds;
/// 0 restores the vehicle's own rate and -1 stops the message.
pub fn set_message_interval(target: VehicleId, message_id: u32, interval_us: i32) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL,
        [
            message_id as f32,
            interval_us as f32,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
    )
}

/// What the throttle value of `MAV_CMD_DO_MOTOR_TEST` means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotorThrottleType {
    /// 0..100 % of the motor range.
    Percent,
    /// A PWM pulse in microseconds.
    Pwm,
    /// The pilot's throttle stick passes straight through.
    Pilot,
}

impl MotorThrottleType {
    fn code(self) -> f32 {
        match self {
            Self::Percent => 0.0,
            Self::Pwm => 1.0,
            Self::Pilot => 2.0,
        }
    }
}

/// `MAV_CMD_DO_MOTOR_TEST`: spin `motor` (1-based position in the test order, so motor A is 1)
/// for `seconds`. With `count > 1` the autopilot runs the whole sequence itself and `seconds`
/// becomes the delay between motors; `count == 0` tests that single motor. Throttle 0 with
/// duration 0 stops it.
pub fn motor_test(
    target: VehicleId,
    motor: u8,
    throttle_type: MotorThrottleType,
    throttle: f32,
    seconds: f32,
    count: u8,
) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_DO_MOTOR_TEST,
        [
            f32::from(motor),
            throttle_type.code(),
            throttle,
            seconds,
            f32::from(count),
            0.0, // MOTOR_TEST_ORDER_DEFAULT: motor numbers follow the test order (A, B, C...)
            0.0,
        ],
    )
}

/// `MAV_MOUNT_MODE_MAVLINK_TARGETING`: the gimbal follows the angles of `DO_MOUNT_CONTROL`.
const MOUNT_MODE_MAVLINK_TARGETING: f32 = 2.0;

/// `RC_CHANNELS_OVERRIDE` with the 18 wire values as they go in the message. The semantics differ
/// between the first eight channels and the rest (common.xml):
///
/// * channels 1-8: `0` hands the channel back to the radio and `65535` (`UINT16_MAX`) ignores the
///   field (the radio keeps the channel);
/// * channels 9-18: `0` and `65535` both ignore the field, and `65534` releases the channel.
///
/// The message's `Default` is all zeros, which would release channels 1-8, so callers must fill
/// every channel they do not mean to control with the "ignore" value of its group.
pub fn rc_channels_override(target: VehicleId, channels: [u16; 18]) -> MavMessage {
    MavMessage::RC_CHANNELS_OVERRIDE(RC_CHANNELS_OVERRIDE_DATA {
        target_system: target.system_id,
        target_component: target.component_id,
        chan1_raw: channels[0],
        chan2_raw: channels[1],
        chan3_raw: channels[2],
        chan4_raw: channels[3],
        chan5_raw: channels[4],
        chan6_raw: channels[5],
        chan7_raw: channels[6],
        chan8_raw: channels[7],
        chan9_raw: channels[8],
        chan10_raw: channels[9],
        chan11_raw: channels[10],
        chan12_raw: channels[11],
        chan13_raw: channels[12],
        chan14_raw: channels[13],
        chan15_raw: channels[14],
        chan16_raw: channels[15],
        chan17_raw: channels[16],
        chan18_raw: channels[17],
    })
}

/// The override that gives every channel back to the radio: `0` on channels 1-8 and `65534` on
/// 9-18 (see [`rc_channels_override`]).
pub fn rc_channels_release(target: VehicleId) -> MavMessage {
    let mut channels = [0u16; 18];
    channels[8..].fill(u16::MAX - 1);
    rc_channels_override(target, channels)
}

/// `MANUAL_CONTROL`. `target` is the system id (not the component id); `x`, `y`, `z`, `r` are
/// -1000..1000 and `i16::MAX` marks an axis that carries no value; `buttons` is the pressed
/// bitmask of buttons 0-15.
pub fn manual_control(target: u8, x: i16, y: i16, z: i16, r: i16, buttons: u16) -> MavMessage {
    MavMessage::MANUAL_CONTROL(MANUAL_CONTROL_DATA {
        target,
        x,
        y,
        z,
        r,
        buttons,
        ..Default::default()
    })
}

/// The `MANUAL_CONTROL` that drops control: every axis invalid and no button pressed.
pub fn manual_control_neutral(target: u8) -> MavMessage {
    manual_control(target, i16::MAX, i16::MAX, i16::MAX, i16::MAX, 0)
}

/// `MAV_CMD_DO_SET_RELAY`: relay number (starts at 0 in ArduPilot) on or off.
pub fn do_set_relay(target: VehicleId, relay: f32, on: bool) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_DO_SET_RELAY,
        [relay, if on { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0, 0.0, 0.0],
    )
}

/// `MAV_CMD_DO_REPEAT_RELAY`: toggle `relay` `count` times, `cycle_s` seconds apart.
pub fn do_repeat_relay(target: VehicleId, relay: f32, count: f32, cycle_s: f32) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_DO_REPEAT_RELAY,
        [relay, count, cycle_s, 0.0, 0.0, 0.0, 0.0],
    )
}

/// `MAV_CMD_DO_SET_SERVO`: servo output number and PWM in microseconds.
pub fn do_set_servo(target: VehicleId, servo: f32, pwm: f32) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_DO_SET_SERVO,
        [servo, pwm, 0.0, 0.0, 0.0, 0.0, 0.0],
    )
}

/// `MAV_CMD_DO_REPEAT_SERVO`: move `servo` to `pwm` and back `count` times, `cycle_s` seconds
/// per cycle.
pub fn do_repeat_servo(
    target: VehicleId,
    servo: f32,
    pwm: f32,
    count: f32,
    cycle_s: f32,
) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_DO_REPEAT_SERVO,
        [servo, pwm, count, cycle_s, 0.0, 0.0, 0.0],
    )
}

/// `MAV_CMD_DO_DIGICAM_CONTROL` with only the "shoot" parameter set (what the legacy button does).
pub fn do_digicam_control(target: VehicleId) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_DO_DIGICAM_CONTROL,
        [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    )
}

/// `MAV_CMD_DO_MOUNT_CONTROL` in `MAVLINK_TARGETING` mode: gimbal angles in degrees.
pub fn do_mount_control(target: VehicleId, pitch: f32, roll: f32, yaw: f32) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_DO_MOUNT_CONTROL,
        [
            pitch,
            roll,
            yaw,
            0.0,
            0.0,
            0.0,
            MOUNT_MODE_MAVLINK_TARGETING,
        ],
    )
}

/// `MAV_CMD_DO_SET_ROI` (COMMAND_INT): point the gimbal at a location. `alt_m` is above mean sea
/// level.
pub fn do_set_roi(target: VehicleId, lat: f64, lon: f64, alt_m: f32) -> MavMessage {
    command_int_global(
        target,
        MavCmd::MAV_CMD_DO_SET_ROI,
        MavFrame::MAV_FRAME_GLOBAL,
        [0.0; 4],
        lat,
        lon,
        alt_m,
    )
}

pub fn mission_set_current(target: VehicleId, seq: u16) -> MavMessage {
    MavMessage::MISSION_SET_CURRENT(MISSION_SET_CURRENT_DATA {
        seq,
        target_system: target.system_id,
        target_component: target.component_id,
    })
}

pub fn takeoff(target: VehicleId, altitude_m: f32) -> MavMessage {
    command_long(
        target,
        MavCmd::MAV_CMD_NAV_TAKEOFF,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, altitude_m],
    )
}

/// Guided "fly to here" (`MAV_CMD_DO_REPOSITION`, switching to guided mode).
pub fn fly_to(target: VehicleId, lat: f64, lon: f64, altitude_m: f32) -> MavMessage {
    command_int_global(
        target,
        MavCmd::MAV_CMD_DO_REPOSITION,
        MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT,
        [-1.0, 1.0, 0.0, f32::NAN],
        lat,
        lon,
        altitude_m,
    )
}

/// `altitude_m` is above mean sea level.
pub fn set_home(target: VehicleId, lat: f64, lon: f64, altitude_m: f32) -> MavMessage {
    command_int_global(
        target,
        MavCmd::MAV_CMD_DO_SET_HOME,
        MavFrame::MAV_FRAME_GLOBAL,
        [0.0; 4],
        lat,
        lon,
        altitude_m,
    )
}

/// Legacy-style telemetry stream requests; every ArduPilot firmware honors them.
pub fn request_data_streams(target: VehicleId) -> Vec<MavMessage> {
    [
        (MavDataStream::MAV_DATA_STREAM_RAW_SENSORS, 2),
        (MavDataStream::MAV_DATA_STREAM_EXTENDED_STATUS, 2),
        (MavDataStream::MAV_DATA_STREAM_RC_CHANNELS, 2),
        (MavDataStream::MAV_DATA_STREAM_POSITION, 3),
        (MavDataStream::MAV_DATA_STREAM_EXTRA1, 10),
        (MavDataStream::MAV_DATA_STREAM_EXTRA2, 4),
        (MavDataStream::MAV_DATA_STREAM_EXTRA3, 2),
    ]
    .into_iter()
    .map(|(stream, rate)| {
        MavMessage::REQUEST_DATA_STREAM(REQUEST_DATA_STREAM_DATA {
            req_message_rate: rate,
            target_system: target.system_id,
            target_component: target.component_id,
            req_stream_id: stream,
            start_stop: 1,
        })
    })
    .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ActionInfo {
    pub name: &'static str,
    pub label: &'static str,
    pub confirm: bool,
    pub danger: bool,
}

const fn action(
    name: &'static str,
    label: &'static str,
    confirm: bool,
    danger: bool,
) -> ActionInfo {
    ActionInfo {
        name,
        label,
        confirm,
        danger,
    }
}

/// The "Do Action" list of the legacy Actions tab (the subset ArduPilot accepts as commands).
pub const ACTIONS: &[ActionInfo] = &[
    action("Return_To_Launch", "Return to launch", true, false),
    action(
        "Preflight_Calibration",
        "Preflight calibration (gyro/baro)",
        true,
        false,
    ),
    action("Mission_Start", "Mission start", true, false),
    action("Preflight_Reboot_Shutdown", "Preflight reboot", true, true),
    action("Reboot_Mass_Storage", "Reboot to mass storage", true, true),
    action("Trigger_Camera", "Trigger camera", false, false),
    action("Battery_Reset", "Battery reset (100%)", true, false),
    action("Scripting_cmd_stop", "Scripting: stop", true, false),
    action(
        "Scripting_cmd_stop_and_restart",
        "Scripting: stop and restart",
        true,
        false,
    ),
    action("Format_SD_Card", "Format SD card", true, true),
    action("Terminate_Flight", "Terminate flight", true, true),
];

/// Builds the command for a named action, or `None` for an unknown name.
pub fn action_message(name: &str, target: VehicleId, vehicle: VehicleType) -> Option<MavMessage> {
    let long = |cmd, p: [f32; 7]| Some(command_long(target, cmd, p));
    let int = |cmd, p1: f32, p2: f32| {
        Some(command_int_global(
            target,
            cmd,
            MavFrame::MAV_FRAME_GLOBAL,
            [p1, p2, 0.0, 0.0],
            0.0,
            0.0,
            0.0,
        ))
    };
    match name {
        "Return_To_Launch" => long(MavCmd::MAV_CMD_NAV_RETURN_TO_LAUNCH, [0.0; 7]),
        "Preflight_Calibration" => {
            let gyro = if vehicle == VehicleType::Copter {
                1.0
            } else {
                0.0
            };
            long(
                MavCmd::MAV_CMD_PREFLIGHT_CALIBRATION,
                [gyro, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
            )
        }
        "Mission_Start" => long(MavCmd::MAV_CMD_MISSION_START, [0.0; 7]),
        "Preflight_Reboot_Shutdown" => Some(reboot(target)),
        "Reboot_Mass_Storage" => long(
            MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN,
            [5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        "Trigger_Camera" => long(
            MavCmd::MAV_CMD_DO_DIGICAM_CONTROL,
            [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        ),
        "Battery_Reset" => long(
            MavCmd::MAV_CMD_BATTERY_RESET,
            [255.0, 100.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        "Scripting_cmd_stop" => int(MavCmd::MAV_CMD_SCRIPTING, 2.0, 0.0),
        "Scripting_cmd_stop_and_restart" => int(MavCmd::MAV_CMD_SCRIPTING, 3.0, 0.0),
        "Format_SD_Card" => int(MavCmd::MAV_CMD_STORAGE_FORMAT, 1.0, 1.0),
        "Terminate_Flight" => long(
            MavCmd::MAV_CMD_DO_FLIGHTTERMINATION,
            [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: VehicleId = VehicleId {
        system_id: 1,
        component_id: 1,
    };

    fn long(msg: &MavMessage) -> &COMMAND_LONG_DATA {
        match msg {
            MavMessage::COMMAND_LONG(c) => c,
            other => panic!("expected COMMAND_LONG, got {other:?}"),
        }
    }

    #[test]
    fn arm_and_disarm_use_force_magic_only_when_forced() {
        let arm = arm_disarm(TARGET, true, false);
        assert_eq!(long(&arm).param1, 1.0);
        assert_eq!(long(&arm).param2, 0.0);
        assert_eq!(long(&arm_disarm(TARGET, true, true)).param2, 2989.0);
        let disarm = arm_disarm(TARGET, false, true);
        assert_eq!(long(&disarm).param1, 0.0);
        assert_eq!(long(&disarm).param2, 21196.0);
        assert_eq!(long(&arm).command, MavCmd::MAV_CMD_COMPONENT_ARM_DISARM);
    }

    #[test]
    fn set_mode_sends_custom_mode_flag_and_number() {
        let msg = set_mode(TARGET, 6);
        let c = long(&msg);
        assert_eq!(c.command, MavCmd::MAV_CMD_DO_SET_MODE);
        assert_eq!((c.param1, c.param2), (1.0, 6.0));
        assert_eq!((c.target_system, c.target_component), (1, 1));
    }

    #[test]
    fn reboot_asks_to_reboot_the_autopilot() {
        let msg = reboot(TARGET);
        let c = long(&msg);
        assert_eq!(c.command, MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN);
        assert_eq!(c.param1, 1.0);
    }

    #[test]
    fn reboot_to_bootloader_uses_param1_3() {
        let msg = reboot_to_bootloader(TARGET);
        let c = long(&msg);
        assert_eq!(c.command, MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN);
        assert_eq!(c.param1, 3.0);
    }

    #[test]
    fn motor_test_packs_the_do_motor_test_parameters() {
        let msg = motor_test(TARGET, 3, MotorThrottleType::Percent, 7.5, 2.0, 0);
        let c = long(&msg);
        assert_eq!(c.command, MavCmd::MAV_CMD_DO_MOTOR_TEST);
        assert_eq!((c.param1, c.param2, c.param3), (3.0, 0.0, 7.5));
        assert_eq!((c.param4, c.param5, c.param6), (2.0, 0.0, 0.0));
        let pwm = motor_test(TARGET, 1, MotorThrottleType::Pwm, 1100.0, 1.0, 4);
        assert_eq!((long(&pwm).param2, long(&pwm).param5), (1.0, 4.0));
        let pilot = motor_test(TARGET, 1, MotorThrottleType::Pilot, 0.0, 1.0, 0);
        assert_eq!(long(&pilot).param2, 2.0);
    }

    #[test]
    fn message_interval_carries_id_and_period() {
        let msg = set_message_interval(TARGET, 11030, 250_000);
        let c = long(&msg);
        assert_eq!(c.command, MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL);
        assert_eq!((c.param1, c.param2), (11030.0, 250_000.0));
    }

    #[test]
    fn fly_to_encodes_scaled_coordinates() {
        match fly_to(TARGET, -23.5, 46.25, 30.0) {
            MavMessage::COMMAND_INT(c) => {
                assert_eq!(c.command, MavCmd::MAV_CMD_DO_REPOSITION);
                assert_eq!((c.x, c.y), (-235_000_000, 462_500_000));
                assert_eq!(c.z, 30.0);
                assert_eq!(c.param2, 1.0);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn data_stream_requests_cover_attitude_and_position() {
        let requests = request_data_streams(TARGET);
        assert_eq!(requests.len(), 7);
        let rate_of = |wanted: MavDataStream| {
            requests.iter().find_map(|m| match m {
                MavMessage::REQUEST_DATA_STREAM(r) if r.req_stream_id == wanted => {
                    Some(r.req_message_rate)
                }
                _ => None,
            })
        };
        assert_eq!(rate_of(MavDataStream::MAV_DATA_STREAM_EXTRA1), Some(10));
        assert_eq!(rate_of(MavDataStream::MAV_DATA_STREAM_POSITION), Some(3));
    }

    fn override_of(msg: &MavMessage) -> &RC_CHANNELS_OVERRIDE_DATA {
        match msg {
            MavMessage::RC_CHANNELS_OVERRIDE(o) => o,
            other => panic!("expected RC_CHANNELS_OVERRIDE, got {other:?}"),
        }
    }

    #[test]
    fn rc_override_carries_every_channel_and_the_target() {
        let mut channels = [65_535u16; 18];
        channels[0] = 1500;
        channels[7] = 1800;
        channels[8..].fill(0);
        channels[17] = 1234;
        let msg = rc_channels_override(TARGET, channels);
        let o = override_of(&msg);
        assert_eq!((o.target_system, o.target_component), (1, 1));
        assert_eq!(
            (o.chan1_raw, o.chan2_raw, o.chan8_raw),
            (1500, 65_535, 1800)
        );
        assert_eq!((o.chan9_raw, o.chan17_raw, o.chan18_raw), (0, 0, 1234));
    }

    #[test]
    fn rc_release_is_zero_on_1_to_8_and_65534_on_9_to_18() {
        let msg = rc_channels_release(TARGET);
        let o = override_of(&msg);
        for first in [o.chan1_raw, o.chan4_raw, o.chan8_raw] {
            assert_eq!(first, 0);
        }
        for rest in [o.chan9_raw, o.chan12_raw, o.chan18_raw] {
            assert_eq!(rest, 65_534);
        }
    }

    #[test]
    fn manual_control_targets_the_system_and_neutral_drops_every_axis() {
        match manual_control(7, 500, -1000, 750, 0, 0b101) {
            MavMessage::MANUAL_CONTROL(m) => {
                assert_eq!(
                    (m.target, m.x, m.y, m.z, m.r, m.buttons),
                    (7, 500, -1000, 750, 0, 5)
                );
            }
            other => panic!("unexpected {other:?}"),
        }
        match manual_control_neutral(7) {
            MavMessage::MANUAL_CONTROL(m) => {
                assert_eq!(
                    (m.x, m.y, m.z, m.r, m.buttons),
                    (i16::MAX, i16::MAX, i16::MAX, i16::MAX, 0)
                );
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn relay_and_servo_builders_pack_their_parameters() {
        let on = do_set_relay(TARGET, 2.0, true);
        let off = do_set_relay(TARGET, 2.0, false);
        assert_eq!(long(&on).command, MavCmd::MAV_CMD_DO_SET_RELAY);
        assert_eq!((long(&on).param1, long(&on).param2), (2.0, 1.0));
        assert_eq!(long(&off).param2, 0.0);
        let repeat = do_repeat_relay(TARGET, 1.0, 3.0, 2.5);
        assert_eq!(long(&repeat).command, MavCmd::MAV_CMD_DO_REPEAT_RELAY);
        assert_eq!(
            (
                long(&repeat).param1,
                long(&repeat).param2,
                long(&repeat).param3
            ),
            (1.0, 3.0, 2.5)
        );
        let servo = do_set_servo(TARGET, 9.0, 1900.0);
        assert_eq!(long(&servo).command, MavCmd::MAV_CMD_DO_SET_SERVO);
        assert_eq!((long(&servo).param1, long(&servo).param2), (9.0, 1900.0));
        let repeat = do_repeat_servo(TARGET, 9.0, 1900.0, 4.0, 0.5);
        assert_eq!(long(&repeat).command, MavCmd::MAV_CMD_DO_REPEAT_SERVO);
        assert_eq!(
            (
                long(&repeat).param1,
                long(&repeat).param2,
                long(&repeat).param3,
                long(&repeat).param4
            ),
            (9.0, 1900.0, 4.0, 0.5)
        );
    }

    #[test]
    fn camera_and_gimbal_builders_pack_their_parameters() {
        let shot = do_digicam_control(TARGET);
        assert_eq!(long(&shot).command, MavCmd::MAV_CMD_DO_DIGICAM_CONTROL);
        assert_eq!(long(&shot).param5, 1.0);
        let mount = do_mount_control(TARGET, -45.0, 0.0, 90.0);
        assert_eq!(long(&mount).command, MavCmd::MAV_CMD_DO_MOUNT_CONTROL);
        assert_eq!(
            (
                long(&mount).param1,
                long(&mount).param2,
                long(&mount).param3,
                long(&mount).param7
            ),
            (-45.0, 0.0, 90.0, 2.0)
        );
        match do_set_roi(TARGET, -23.5, 46.25, 700.0) {
            MavMessage::COMMAND_INT(c) => {
                assert_eq!(c.command, MavCmd::MAV_CMD_DO_SET_ROI);
                assert_eq!((c.x, c.y, c.z), (-235_000_000, 462_500_000, 700.0));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn every_listed_action_builds_a_message() {
        for info in ACTIONS {
            assert!(
                action_message(info.name, TARGET, VehicleType::Copter).is_some(),
                "{}",
                info.name
            );
        }
        assert!(action_message("Nope", TARGET, VehicleType::Copter).is_none());
    }

    #[test]
    fn copter_preflight_calibration_includes_gyro() {
        let copter = action_message("Preflight_Calibration", TARGET, VehicleType::Copter).unwrap();
        let plane = action_message("Preflight_Calibration", TARGET, VehicleType::Plane).unwrap();
        assert_eq!(long(&copter).param1, 1.0);
        assert_eq!(long(&plane).param1, 0.0);
        assert_eq!(long(&copter).param3, 1.0);
    }

    #[test]
    fn dangerous_actions_always_confirm() {
        assert!(ACTIONS.iter().filter(|a| a.danger).all(|a| a.confirm));
    }
}
