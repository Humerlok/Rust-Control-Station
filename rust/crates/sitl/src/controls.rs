//! The simulation settings and failures the Simulation page offers, as SITL `SIM_*` parameters.
//!
//! Parameter names changed across ArduPilot releases (`SIM_GPS_*` became `SIM_GPS1_*`), so a
//! setting lists every name it is known by and the running vehicle decides which one exists.
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ControlGroup {
    Wind,
    Gps,
    Sensors,
    Vibration,
    Battery,
    Simulation,
    /// The `SIM_FRM_*` copy of the model, only in newer SITL builds.
    Model,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ControlKind {
    Slider,
    /// A direction in degrees (a compass dial).
    Direction,
    Select,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectOption {
    pub value: f64,
    pub label: &'static str,
}

/// One setting. The same value is written to every name in `params`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimControl {
    pub id: &'static str,
    pub group: ControlGroup,
    pub label: &'static str,
    pub description: &'static str,
    pub unit: &'static str,
    pub kind: ControlKind,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub default: f64,
    pub options: Vec<SelectOption>,
    /// Shown under "Advanced".
    pub advanced: bool,
    pub params: Vec<&'static str>,
}

#[allow(clippy::too_many_arguments)]
fn slider(
    id: &'static str,
    group: ControlGroup,
    label: &'static str,
    description: &'static str,
    unit: &'static str,
    (min, max, step): (f64, f64, f64),
    default: f64,
    params: &[&'static str],
) -> SimControl {
    SimControl {
        id,
        group,
        label,
        description,
        unit,
        kind: ControlKind::Slider,
        min,
        max,
        step,
        default,
        options: Vec::new(),
        advanced: false,
        params: params.to_vec(),
    }
}

impl SimControl {
    fn advanced(mut self) -> Self {
        self.advanced = true;
        self
    }

    fn direction(mut self) -> Self {
        self.kind = ControlKind::Direction;
        self
    }

    fn select(mut self, options: &[(f64, &'static str)]) -> Self {
        self.kind = ControlKind::Select;
        self.options = options
            .iter()
            .map(|&(value, label)| SelectOption { value, label })
            .collect();
        self
    }
}

pub fn controls() -> Vec<SimControl> {
    use ControlGroup::*;
    vec![
        // Wind
        slider(
            "wind_speed",
            Wind,
            "Wind speed",
            "Mean wind speed",
            "m/s",
            (0.0, 30.0, 0.5),
            0.0,
            &["SIM_WIND_SPD"],
        ),
        slider(
            "wind_dir",
            Wind,
            "Wind from",
            "Direction the wind blows from",
            "°",
            (0.0, 359.0, 1.0),
            180.0,
            &["SIM_WIND_DIR"],
        )
        .direction(),
        slider(
            "wind_turb",
            Wind,
            "Turbulence",
            "Gust strength",
            "m/s",
            (0.0, 10.0, 0.1),
            0.0,
            &["SIM_WIND_TURB"],
        ),
        slider(
            "wind_dir_z",
            Wind,
            "Vertical angle",
            "Wind angle above the horizon (updraft > 0)",
            "°",
            (-90.0, 90.0, 1.0),
            0.0,
            &["SIM_WIND_DIR_Z"],
        )
        .advanced(),
        slider(
            "wind_tc",
            Wind,
            "Turbulence time constant",
            "How fast gusts change",
            "s",
            (0.1, 30.0, 0.1),
            5.0,
            &["SIM_WIND_TC"],
        )
        .advanced(),
        slider(
            "wind_profile",
            Wind,
            "Wind profile",
            "How the wind changes with altitude",
            "",
            (0.0, 2.0, 1.0),
            0.0,
            &["SIM_WIND_T"],
        )
        .select(&[(0.0, "Square law"), (1.0, "Linear"), (2.0, "Constant")])
        .advanced(),
        slider(
            "wind_profile_alt",
            Wind,
            "Profile altitude",
            "Altitude where the profile reaches the full speed",
            "m",
            (0.0, 500.0, 5.0),
            60.0,
            &["SIM_WIND_T_ALT"],
        )
        .advanced(),
        // GPS
        slider(
            "gps_sats",
            Gps,
            "Satellites",
            "Satellites in view",
            "",
            (0.0, 30.0, 1.0),
            10.0,
            &["SIM_GPS1_NUMSATS", "SIM_GPS_NUMSATS"],
        ),
        slider(
            "gps_noise",
            Gps,
            "Position noise",
            "Random position error",
            "m",
            (0.0, 10.0, 0.1),
            0.0,
            &["SIM_GPS1_NOISE", "SIM_GPS_NOISE"],
        ),
        slider(
            "gps_hz",
            Gps,
            "Update rate",
            "GPS fixes per second",
            "Hz",
            (1.0, 20.0, 1.0),
            5.0,
            &["SIM_GPS1_HZ", "SIM_GPS_HZ"],
        )
        .advanced(),
        slider(
            "gps_lag",
            Gps,
            "Lag",
            "Delay of each fix",
            "ms",
            (0.0, 500.0, 10.0),
            100.0,
            &["SIM_GPS1_LAG_MS", "SIM_GPS_LAG_MS"],
        )
        .advanced(),
        slider(
            "gps_acc",
            Gps,
            "Reported accuracy",
            "Horizontal accuracy the GPS reports",
            "m",
            (0.0, 10.0, 0.1),
            0.3,
            &["SIM_GPS1_ACC", "SIM_GPS_ACC"],
        )
        .advanced(),
        slider(
            "gps_drift_alt",
            Gps,
            "Altitude drift",
            "Slow altitude wander",
            "m",
            (0.0, 50.0, 0.5),
            0.0,
            &["SIM_GPS1_DRFTALT", "SIM_GPS_DRIFTALT"],
        )
        .advanced(),
        // Sensors
        slider(
            "acc_noise",
            Sensors,
            "Accelerometer noise",
            "Random noise on IMU 1",
            "m/s²",
            (0.0, 5.0, 0.05),
            0.0,
            &["SIM_ACC1_RND"],
        ),
        slider(
            "gyro_noise",
            Sensors,
            "Gyro noise",
            "Random noise on IMU 1",
            "°/s",
            (0.0, 5.0, 0.05),
            0.0,
            &["SIM_GYR1_RND"],
        ),
        slider(
            "baro_noise",
            Sensors,
            "Barometer noise",
            "Random altitude noise",
            "m",
            (0.0, 5.0, 0.05),
            0.0,
            &["SIM_BARO_RND"],
        ),
        slider(
            "mag_noise",
            Sensors,
            "Compass noise",
            "Random field noise",
            "mGauss",
            (0.0, 50.0, 0.5),
            0.0,
            &["SIM_MAG_RND"],
        ),
        slider(
            "baro_drift",
            Sensors,
            "Barometer drift",
            "Altitude drift rate",
            "m/s",
            (-1.0, 1.0, 0.01),
            0.0,
            &["SIM_BARO_DRIFT"],
        )
        .advanced(),
        slider(
            "gyro_drift",
            Sensors,
            "Gyro drift",
            "Gyro bias drift speed",
            "°/s",
            (0.0, 1.0, 0.01),
            0.05,
            &["SIM_DRIFT_SPEED"],
        )
        .advanced(),
        slider(
            "temp_start",
            Sensors,
            "Start temperature",
            "Board temperature at boot",
            "°C",
            (-20.0, 60.0, 1.0),
            25.0,
            &["SIM_TEMP_START"],
        )
        .advanced(),
        // Vibration
        slider(
            "vib_x",
            Vibration,
            "Frequency X",
            "Vibration frequency on the X axis (0 = off)",
            "Hz",
            (0.0, 250.0, 1.0),
            0.0,
            &["SIM_VIB_FREQ_X"],
        ),
        slider(
            "vib_y",
            Vibration,
            "Frequency Y",
            "Vibration frequency on the Y axis (0 = off)",
            "Hz",
            (0.0, 250.0, 1.0),
            0.0,
            &["SIM_VIB_FREQ_Y"],
        ),
        slider(
            "vib_z",
            Vibration,
            "Frequency Z",
            "Vibration frequency on the Z axis (0 = off)",
            "Hz",
            (0.0, 250.0, 1.0),
            0.0,
            &["SIM_VIB_FREQ_Z"],
        ),
        slider(
            "vib_motor",
            Vibration,
            "Motor vibration peak",
            "Highest motor vibration frequency (0 = off)",
            "Hz",
            (0.0, 500.0, 5.0),
            0.0,
            &["SIM_VIB_MOT_MAX"],
        )
        .advanced(),
        // Battery
        slider(
            "batt_voltage",
            Battery,
            "Full voltage",
            "Full pack voltage. Set a capacity below, or the voltage never drops",
            "V",
            (0.0, 120.0, 0.1),
            12.6,
            &["SIM_BATT_VOLTAGE"],
        ),
        slider(
            "batt_capacity",
            Battery,
            "Capacity",
            "Pack capacity. 0 = unlimited: the battery is never used up and the voltage does not drop \
             (models with a battery use their own)",
            "Ah",
            (0.0, 300.0, 0.5),
            0.0,
            &["SIM_BATT_CAP_AH"],
        ),
        // Simulation
        slider(
            "speedup",
            Simulation,
            "Speed-up",
            "Simulation speed relative to real time",
            "x",
            (0.5, 10.0, 0.5),
            1.0,
            &["SIM_SPEEDUP"],
        ),
        // Model copy (newer SITL only)
        slider(
            "frm_mass",
            Model,
            "Mass",
            "Overrides the model mass",
            "kg",
            (0.1, 500.0, 0.1),
            3.0,
            &["SIM_FRM_MASS"],
        ),
        slider(
            "frm_hover",
            Model,
            "Hover throttle",
            "Overrides the model hover throttle",
            "",
            (0.05, 0.9, 0.01),
            0.39,
            &["SIM_FRM_HOVR_THR"],
        ),
        slider(
            "frm_mdrag",
            Model,
            "Momentum drag",
            "Overrides the model momentum drag coefficient",
            "",
            (0.0, 1.0, 0.01),
            0.1,
            &["SIM_FRM_MDRAG"],
        )
        .advanced(),
        slider(
            "frm_bbdrag",
            Model,
            "Body drag",
            "Overrides the model bluff body drag coefficient",
            "",
            (0.0, 3.0, 0.05),
            1.0,
            &["SIM_FRM_BBDRAG"],
        )
        .advanced(),
    ]
}

pub fn find_control(id: &str) -> Option<SimControl> {
    controls().into_iter().find(|c| c.id == id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FailureKind {
    /// On until switched off.
    Toggle,
    /// A one-shot push; nothing to switch off.
    Kick,
    /// Motor failure: the value is a bitmask of failed motors.
    Motors,
}

/// One way to cause a failure on a given firmware: the parameters to write to start it and to
/// end it. A variant is usable when the vehicle has all of its parameters.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureVariant {
    pub on: Vec<(&'static str, f64)>,
    pub off: Vec<(&'static str, f64)>,
}

impl FailureVariant {
    pub fn params(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.on.iter().chain(&self.off).map(|(name, _)| *name)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub kind: FailureKind,
    /// Newest naming first.
    pub variants: Vec<FailureVariant>,
}

fn variant(on: &[(&'static str, f64)], off: &[(&'static str, f64)]) -> FailureVariant {
    FailureVariant {
        on: on.to_vec(),
        off: off.to_vec(),
    }
}

fn failure(
    id: &'static str,
    label: &'static str,
    description: &'static str,
    kind: FailureKind,
    variants: Vec<FailureVariant>,
) -> Failure {
    Failure {
        id,
        label,
        description,
        kind,
        variants,
    }
}

pub fn failures() -> Vec<Failure> {
    use FailureKind::*;
    vec![
        failure(
            "motor",
            "Motor failure",
            "Selected motors lose thrust (see Remaining thrust)",
            Motors,
            vec![variant(
                &[("SIM_ENGINE_FAIL", 0.0)],
                &[("SIM_ENGINE_FAIL", 0.0)],
            )],
        ),
        failure(
            "gps_loss",
            "GPS loss",
            "The GPS stops sending fixes",
            Toggle,
            vec![
                variant(&[("SIM_GPS1_ENABLE", 0.0)], &[("SIM_GPS1_ENABLE", 1.0)]),
                variant(&[("SIM_GPS_DISABLE", 1.0)], &[("SIM_GPS_DISABLE", 0.0)]),
            ],
        ),
        failure(
            "gps_glitch",
            "GPS glitch",
            "The GPS position jumps about 60 m north-east",
            Toggle,
            vec![
                variant(
                    &[("SIM_GPS1_GLTCH_X", 0.0004), ("SIM_GPS1_GLTCH_Y", 0.0004)],
                    &[("SIM_GPS1_GLTCH_X", 0.0), ("SIM_GPS1_GLTCH_Y", 0.0)],
                ),
                variant(
                    &[("SIM_GPS_GLITCH_X", 0.0004), ("SIM_GPS_GLITCH_Y", 0.0004)],
                    &[("SIM_GPS_GLITCH_X", 0.0), ("SIM_GPS_GLITCH_Y", 0.0)],
                ),
            ],
        ),
        failure(
            "gps_jam",
            "GPS jamming",
            "Jamming degrades the fix and accuracy",
            Toggle,
            vec![variant(&[("SIM_GPS1_JAM", 1.0)], &[("SIM_GPS1_JAM", 0.0)])],
        ),
        failure(
            "rc_loss",
            "RC loss",
            "The receiver stops sending pulses (radio failsafe)",
            Toggle,
            vec![variant(&[("SIM_RC_FAIL", 1.0)], &[("SIM_RC_FAIL", 0.0)])],
        ),
        failure(
            "compass",
            "Compass failure",
            "Compass 1 stops reporting",
            Toggle,
            vec![
                variant(&[("SIM_MAG1_FAIL", 1.0)], &[("SIM_MAG1_FAIL", 0.0)]),
                variant(&[("SIM_MAG_FAIL", 1.0)], &[("SIM_MAG_FAIL", 0.0)]),
            ],
        ),
        failure(
            "baro",
            "Barometer failure",
            "The barometer stops reporting",
            Toggle,
            vec![variant(
                &[("SIM_BARO_DISABLE", 1.0)],
                &[("SIM_BARO_DISABLE", 0.0)],
            )],
        ),
        failure(
            "baro_freeze",
            "Barometer frozen",
            "The barometer keeps reporting the same altitude",
            Toggle,
            vec![variant(
                &[("SIM_BARO_FREEZE", 1.0)],
                &[("SIM_BARO_FREEZE", 0.0)],
            )],
        ),
        failure(
            "imu",
            "IMU 1 failure",
            "Accelerometer and gyro 1 fail; the EKF has to switch lanes",
            Toggle,
            vec![variant(
                &[("SIM_ACC_FAIL_MSK", 1.0), ("SIM_GYR_FAIL_MSK", 1.0)],
                &[("SIM_ACC_FAIL_MSK", 0.0), ("SIM_GYR_FAIL_MSK", 0.0)],
            )],
        ),
        failure(
            "vibration",
            "High vibration",
            "Strong accelerometer noise at 80 Hz on every axis",
            Toggle,
            vec![variant(
                &[
                    ("SIM_ACC1_RND", 3.0),
                    ("SIM_ACC2_RND", 3.0),
                    ("SIM_VIB_FREQ_X", 80.0),
                    ("SIM_VIB_FREQ_Y", 80.0),
                    ("SIM_VIB_FREQ_Z", 80.0),
                ],
                &[
                    ("SIM_ACC1_RND", 0.0),
                    ("SIM_ACC2_RND", 0.0),
                    ("SIM_VIB_FREQ_X", 0.0),
                    ("SIM_VIB_FREQ_Y", 0.0),
                    ("SIM_VIB_FREQ_Z", 0.0),
                ],
            )],
        ),
        failure(
            "shove",
            "Shove",
            "A 0.5 s push forward (15 m/s²)",
            Kick,
            vec![variant(
                &[
                    ("SIM_SHOVE_X", 15.0),
                    ("SIM_SHOVE_Y", 0.0),
                    ("SIM_SHOVE_Z", 0.0),
                    ("SIM_SHOVE_TIME", 500.0),
                ],
                &[],
            )],
        ),
        failure(
            "twist",
            "Twist",
            "A 0.5 s yaw kick (5 rad/s²)",
            Kick,
            vec![variant(
                &[
                    ("SIM_TWIST_X", 0.0),
                    ("SIM_TWIST_Y", 0.0),
                    ("SIM_TWIST_Z", 5.0),
                    ("SIM_TWIST_TIME", 500.0),
                ],
                &[],
            )],
        ),
    ]
}

pub fn find_failure(id: &str) -> Option<Failure> {
    failures().into_iter().find(|f| f.id == id)
}

/// Thrust the failed motors keep, 0..1 (`SIM_ENGINE_MUL`).
pub const ENGINE_THRUST_PARAM: &str = "SIM_ENGINE_MUL";

/// Autopilot (not `SIM_*`) parameters a setting must also move to make sense: the simulated pack
/// capacity (Ah) has to be the capacity the flight controller computes its remaining % from
/// (`BATT_CAPACITY`, mAh), as SITL's own models do.
pub fn companion_params(id: &str, value: f64) -> Vec<(&'static str, f64)> {
    match id {
        "batt_capacity" => vec![("BATT_CAPACITY", value * 1000.0)],
        _ => Vec::new(),
    }
}

/// Every parameter name the controls and failures can touch, for probing the vehicle.
pub fn all_params() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = controls().iter().flat_map(|c| c.params.clone()).collect();
    for f in failures() {
        for v in &f.variants {
            names.extend(v.params());
        }
    }
    names.push(ENGINE_THRUST_PARAM);
    names.sort_unstable();
    names.dedup();
    names
}

impl Failure {
    /// The first variant whose parameters all exist.
    pub fn usable_variant(&self, exists: impl Fn(&str) -> bool) -> Option<&FailureVariant> {
        self.variants.iter().find(|v| v.params().all(&exists))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_names_fit_mavlink() {
        let mut ids: Vec<&str> = controls().iter().map(|c| c.id).collect();
        ids.extend(failures().iter().map(|f| f.id));
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
        for name in all_params() {
            assert!(name.len() <= 16, "{name}");
            assert!(name.starts_with("SIM_"), "{name}");
        }
        for c in controls() {
            assert!(c.min <= c.default && c.default <= c.max, "{}", c.id);
            assert!(!c.params.is_empty());
        }
    }

    #[test]
    fn the_newest_usable_variant_wins() {
        let gps = find_failure("gps_loss").unwrap();
        let new = gps.usable_variant(|n| n == "SIM_GPS1_ENABLE").unwrap();
        assert_eq!(new.on, [("SIM_GPS1_ENABLE", 0.0)]);
        let old = gps.usable_variant(|n| n == "SIM_GPS_DISABLE").unwrap();
        assert_eq!(old.on, [("SIM_GPS_DISABLE", 1.0)]);
        assert!(gps.usable_variant(|_| false).is_none());
        let shove = find_failure("shove").unwrap();
        assert_eq!(shove.kind, FailureKind::Kick);
        assert_eq!(shove.variants[0].on.last().unwrap().0, "SIM_SHOVE_TIME");
        assert!(find_control("wind_speed").is_some());
    }
}
