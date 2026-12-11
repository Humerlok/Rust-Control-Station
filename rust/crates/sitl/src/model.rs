//! SITL frame model files (`--model "<frame>:<file>.json"`): a JSON object read by
//! `Frame::load_frame_params` in `SIM_Frame.cpp`. SITL reads only a fixed set of flat keys and
//! silently ignores everything else, and it aborts when a key it reads has the wrong type, so the
//! file is checked here before the simulator is started.
use serde::Serialize;
use serde_json::{Map, Value};

use crate::frames::Frame;

/// Scalar keys SITL reads, with a short description for the UI.
pub const SCALAR_KEYS: &[(&str, &str)] = &[
    ("mass", "Mass (kg)"),
    ("diagonal_size", "Diagonal size (m)"),
    ("refSpd", "Reference speed (m/s)"),
    ("refAngle", "Reference tilt angle (deg)"),
    ("refVoltage", "Reference voltage (V)"),
    ("refCurrent", "Hover current (A)"),
    ("refAlt", "Reference altitude (m AMSL)"),
    ("refTempC", "Reference temperature (°C)"),
    ("refBatRes", "Battery resistance (Ω)"),
    ("maxVoltage", "Full battery voltage (V)"),
    ("battCapacityAh", "Battery capacity (Ah)"),
    ("propExpo", "Thrust expo"),
    ("refRotRate", "Reference rotation rate (deg/s)"),
    ("hoverThrOut", "Hover throttle"),
    ("pwmMin", "PWM min (µs)"),
    ("pwmMax", "PWM max (µs)"),
    ("spin_min", "Spin min"),
    ("spin_max", "Spin max"),
    ("slew_max", "Slew max"),
    ("disc_area", "Disc area (m²)"),
    ("mdrag_coef", "Momentum drag coefficient"),
    ("bbdrag_coef", "Bluff body drag coefficient"),
    ("num_motors", "Motors"),
];

/// Most per-motor entries SITL looks for (`SIM_FRAME_MAX_ACTUATORS`).
pub const MAX_MOTORS: usize = 32;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelField {
    pub key: String,
    pub label: String,
    pub value: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelMotor {
    pub number: u8,
    /// Body frame position (m): x forward, y right, z down.
    pub position: Option<[f64; 3]>,
    pub vector: Option<[f64; 3]>,
    pub yaw: Option<f64>,
}

/// What the simulator will take from a model file, and what it will not.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlModel {
    pub fields: Vec<ModelField>,
    pub moment_inertia: Option<[f64; 3]>,
    pub motors: Vec<ModelMotor>,
    /// Keys SITL does not read (it ignores them without a word).
    pub ignored: Vec<String>,
    /// Problems that make SITL abort or that make the file unreadable.
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl SitlModel {
    pub fn value(&self, key: &str) -> Option<f64> {
        self.fields.iter().find(|f| f.key == key).map(|f| f.value)
    }

    pub fn num_motors(&self) -> Option<usize> {
        self.value("num_motors").map(|n| n as usize)
    }

    /// Warnings for using this model with `frame`.
    pub fn frame_warnings(&self, frame: &Frame) -> Vec<String> {
        let mut out = Vec::new();
        let count = frame.motor_count();
        if let Some(n) = self.num_motors() {
            if n != count {
                out.push(format!(
                    "The model has num_motors {n} but the frame {} has {count} motors",
                    frame.label
                ));
            }
        }
        let beyond: Vec<String> = self
            .motors
            .iter()
            .filter(|m| usize::from(m.number) > count)
            .map(|m| format!("motor{}", m.number))
            .collect();
        if !beyond.is_empty() {
            out.push(format!(
                "{} not used by the {} frame",
                beyond.join(", "),
                frame.label
            ));
        }
        out
    }
}

/// Removes `#` and `//` comments outside strings (the sample models use `#`).
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        let comment = c == '#' || (c == '/' && chars.peek() == Some(&'/'));
        if comment {
            for rest in chars.by_ref() {
                if rest == '\n' {
                    out.push('\n');
                    break;
                }
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        out.push(c);
    }
    out
}

/// Removes commas that are followed only by whitespace and a closing bracket.
fn strip_trailing_commas(text: &str) -> (String, bool) {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut found = false;
    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|n| !n.is_whitespace());
            if matches!(next, Some('}') | Some(']')) {
                found = true;
                continue;
            }
        }
        out.push(c);
    }
    (out, found)
}

fn vector3(value: &Value) -> Option<[f64; 3]> {
    let list = value.as_array()?;
    if list.len() != 3 {
        return None;
    }
    let mut v = [0.0; 3];
    for (slot, item) in v.iter_mut().zip(list) {
        *slot = item.as_f64()?;
    }
    Some(v)
}

/// Parses `(number, field)` out of `motor<N>_<field>`.
fn motor_key(key: &str) -> Option<(usize, &str)> {
    let rest = key.strip_prefix("motor")?;
    let split = rest.find('_')?;
    let number: usize = rest[..split].parse().ok()?;
    let field = &rest[split + 1..];
    matches!(field, "position" | "vector" | "yaw").then_some((number, field))
}

/// Reads a model file. Never fails: problems are listed in `errors`.
pub fn parse_model(text: &str) -> SitlModel {
    let mut model = SitlModel::default();
    let (clean, trailing) = strip_trailing_commas(&strip_comments(text));
    if trailing {
        model.warnings.push(
            "The file has trailing commas; they are accepted here but some SITL builds reject them"
                .into(),
        );
    }
    let root: Map<String, Value> = match serde_json::from_str::<Value>(&clean) {
        Ok(Value::Object(map)) => map,
        Ok(_) => {
            model.errors.push("The file is not a JSON object".into());
            return model;
        }
        Err(e) => {
            model.errors.push(format!("Not valid JSON: {e}"));
            return model;
        }
    };

    for (key, label) in SCALAR_KEYS {
        let Some(value) = root.get(*key) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        match value.as_f64() {
            Some(v) => model.fields.push(ModelField {
                key: (*key).into(),
                label: (*label).into(),
                value: v,
            }),
            None => model.errors.push(format!(
                "\"{key}\" must be a number (SITL aborts on {value})"
            )),
        }
    }
    if let Some(value) = root.get("moment_inertia").filter(|v| !v.is_null()) {
        match vector3(value) {
            Some(v) => model.moment_inertia = Some(v),
            None => model.errors.push(format!(
                "\"moment_inertia\" must be a list of three numbers (SITL aborts on {value})"
            )),
        }
    }

    let mut motors: Vec<ModelMotor> = Vec::new();
    for (key, value) in &root {
        if SCALAR_KEYS.iter().any(|(k, _)| k == key) || key == "moment_inertia" {
            continue;
        }
        let Some((number, field)) = motor_key(key).filter(|(n, _)| (1..=MAX_MOTORS).contains(n))
        else {
            model.ignored.push(key.clone());
            continue;
        };
        if value.is_null() {
            continue;
        }
        let index = match motors.iter().position(|m| usize::from(m.number) == number) {
            Some(i) => i,
            None => {
                motors.push(ModelMotor {
                    number: number as u8,
                    ..Default::default()
                });
                motors.len() - 1
            }
        };
        let motor = &mut motors[index];
        match field {
            "yaw" => match value.as_f64() {
                Some(v) => motor.yaw = Some(v),
                None => model.errors.push(format!(
                    "\"{key}\" must be a number (SITL aborts on {value})"
                )),
            },
            _ => match vector3(value) {
                Some(v) if field == "position" => motor.position = Some(v),
                Some(v) => motor.vector = Some(v),
                None => model.errors.push(format!(
                    "\"{key}\" must be a list of three numbers (SITL aborts on {value})"
                )),
            },
        }
    }
    motors.sort_by_key(|m| m.number);
    model.motors = motors;

    if model.value("mass").is_none() {
        model
            .warnings
            .push("No \"mass\": SITL keeps its default of 3 kg".into());
    }
    if let Some(n) = model.num_motors() {
        if let Some(m) = model.motors.iter().find(|m| usize::from(m.number) > n) {
            model
                .warnings
                .push(format!("motor{} is listed but num_motors is {n}", m.number));
        }
    }
    // Sorted: serde_json keeps file order when another crate enables `preserve_order`.
    model.ignored.sort();
    if !model.ignored.is_empty() {
        model
            .warnings
            .push(format!("SITL ignores: {}", model.ignored.join(", ")));
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::find_frame;

    #[test]
    fn reads_the_keys_sitl_reads() {
        let m = parse_model(
            r#"{ "mass": 97.0, "diagonal_size": 2.44, "num_motors": 8, "hoverThrOut": 0.22,
                 "moment_inertia": [32.9, 32.4, 64.9] }"#,
        );
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.value("mass"), Some(97.0));
        assert_eq!(m.num_motors(), Some(8));
        assert_eq!(m.moment_inertia, Some([32.9, 32.4, 64.9]));
        assert!(m.ignored.is_empty());
        assert!(m.warnings.is_empty(), "{:?}", m.warnings);
    }

    #[test]
    fn hash_comments_are_allowed_and_strings_keep_their_hashes() {
        let m = parse_model(
            "{\n  # a comment line\n  \"mass\" : 35.0,   # trailing comment\n  \"note#\": \"a # b\" // more\n}\n",
        );
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.value("mass"), Some(35.0));
        assert_eq!(m.ignored, ["note#"]);
    }

    #[test]
    fn trailing_commas_are_accepted_with_a_warning() {
        let m = parse_model(r#"{ "mass": 2.0, "moment_inertia": [1, 2, 3,], }"#);
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.moment_inertia, Some([1.0, 2.0, 3.0]));
        assert!(m.warnings.iter().any(|w| w.contains("trailing commas")));
    }

    #[test]
    fn nested_and_unknown_keys_are_reported_as_ignored() {
        let m = parse_model(
            r#"{ "mass": 97.4, "frame": "octaquad-x-coaxial", "cg_offset": [0, 0, 0.01],
                 "pwm": {"min": 1100, "max": 1940}, "thrust_curve": [[0, 0], [1, 45]] }"#,
        );
        assert!(m.errors.is_empty());
        assert_eq!(m.ignored, ["cg_offset", "frame", "pwm", "thrust_curve"]);
        assert!(m.warnings.iter().any(|w| w.contains("SITL ignores")));
    }

    #[test]
    fn motor_entries_are_grouped_and_checked_against_the_frame() {
        let m = parse_model(
            r#"{ "num_motors": 6,
                 "motor1_position": [0, 0.797, -0.273], "motor1_vector": [0, -0.087, -0.996],
                 "motor3_yaw": 1, "motor5_yaw": -1 }"#,
        );
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert_eq!(m.motors.len(), 3);
        assert_eq!(m.motors[0].number, 1);
        assert_eq!(m.motors[0].position, Some([0.0, 0.797, -0.273]));
        assert_eq!(m.motors[1].yaw, Some(1.0));
        assert!(m.frame_warnings(&find_frame("hexax").unwrap()).is_empty());
        let octa = m.frame_warnings(&find_frame("octa-quad").unwrap());
        assert_eq!(octa.len(), 1);
        assert!(octa[0].contains("num_motors 6"));
        let quad = m.frame_warnings(&find_frame("x").unwrap());
        assert!(quad.iter().any(|w| w.contains("motor5")));
    }

    #[test]
    fn wrong_types_are_errors_because_sitl_aborts() {
        let m = parse_model(
            r#"{ "mass": "heavy", "moment_inertia": [1, 2], "motor2_position": [1, 2, "x"],
                 "motor2_yaw": true }"#,
        );
        assert_eq!(m.errors.len(), 4, "{:?}", m.errors);
        assert!(m.errors[0].contains("\"mass\""));
    }

    #[test]
    fn broken_files_give_one_error() {
        assert_eq!(parse_model("{ \"mass\": 1 ").errors.len(), 1);
        assert_eq!(
            parse_model("[1, 2]").errors,
            ["The file is not a JSON object"]
        );
    }
}
