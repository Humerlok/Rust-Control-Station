//! The SITL command line and the generated parameter file.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// SITL listens for the GCS on TCP `5760 + 10 * instance` (`--serial0 tcp:0`).
pub const BASE_TCP_PORT: u16 = 5760;

/// The take-off location.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Home {
    pub lat: f64,
    pub lon: f64,
    /// Ground altitude above mean sea level (m).
    pub alt: f64,
    /// Heading the vehicle faces at start (deg).
    pub heading: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaunchSpec {
    /// SITL frame name (`-M`).
    pub frame: String,
    /// Optional model file; SITL only reads it when the name ends in `.json`.
    pub model: Option<PathBuf>,
    pub home: Home,
    pub speedup: f64,
    /// Parameter files given to `--defaults`, in order (later files win).
    pub defaults: Vec<PathBuf>,
    /// Erase the stored parameters (`eeprom.bin`) so the defaults apply again.
    pub wipe: bool,
    pub instance: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    #[error("the model file name must end in .json (SITL ignores other names): {0}")]
    ModelExtension(String),
    #[error("parameter file paths cannot contain a comma (SITL splits --defaults on commas): {0}")]
    CommaInPath(String),
    #[error("invalid take-off location: {0}")]
    Home(String),
    #[error("speed-up must be between 0.1 and 100")]
    Speedup,
}

impl LaunchSpec {
    pub fn tcp_port(&self) -> u16 {
        BASE_TCP_PORT + 10 * u16::from(self.instance)
    }

    /// The `-M` value: `frame` or `frame:<model.json>`.
    pub fn model_arg(&self) -> String {
        match &self.model {
            Some(path) => format!("{}:{}", self.frame, path.display()),
            None => self.frame.clone(),
        }
    }

    pub fn validate(&self) -> Result<(), LaunchError> {
        if let Some(model) = &self.model {
            let shown = model.display().to_string();
            if !shown.ends_with(".json") {
                return Err(LaunchError::ModelExtension(shown));
            }
        }
        for path in &self.defaults {
            let shown = path.display().to_string();
            if shown.contains(',') {
                return Err(LaunchError::CommaInPath(shown));
            }
        }
        let h = &self.home;
        if !(-90.0..=90.0).contains(&h.lat) || !h.lat.is_finite() {
            return Err(LaunchError::Home(format!("latitude {}", h.lat)));
        }
        if !(-180.0..=180.0).contains(&h.lon) || !h.lon.is_finite() {
            return Err(LaunchError::Home(format!("longitude {}", h.lon)));
        }
        if !(-500.0..=9000.0).contains(&h.alt) {
            return Err(LaunchError::Home(format!("altitude {}", h.alt)));
        }
        if !(0.1..=100.0).contains(&self.speedup) {
            return Err(LaunchError::Speedup);
        }
        Ok(())
    }

    /// The arguments after the program name. Each is passed as its own argv entry, so paths with
    /// spaces need no quoting.
    pub fn args(&self) -> Result<Vec<String>, LaunchError> {
        self.validate()?;
        let h = &self.home;
        let mut args = vec![
            "-M".to_owned(),
            self.model_arg(),
            "-O".to_owned(),
            format!(
                "{:.7},{:.7},{},{}",
                h.lat,
                h.lon,
                trim(h.alt),
                trim(h.heading.rem_euclid(360.0))
            ),
            "-s".to_owned(),
            trim(self.speedup),
            "-I".to_owned(),
            self.instance.to_string(),
            "--serial0".to_owned(),
            "tcp:0".to_owned(),
        ];
        if !self.defaults.is_empty() {
            args.push("--defaults".to_owned());
            args.push(
                self.defaults
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            );
        }
        if self.wipe {
            args.push("--wipe".to_owned());
        }
        Ok(args)
    }
}

/// Shortest text for a number (`2` rather than `2.000000`).
fn trim(value: f64) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// A parameter file in the `NAME value` format `--defaults` reads.
pub fn param_file(values: &[(String, f64)]) -> String {
    let mut out = String::from("# written by Rust Control Station: simulation settings\n");
    for (name, value) in values {
        out.push_str(&format!("{name} {}\n", trim(*value)));
    }
    out
}

/// Settings that make the simulated origin follow the chosen take-off location.
pub fn home_params(home: &Home) -> Vec<(String, f64)> {
    vec![
        ("SIM_OPOS_LAT".into(), home.lat),
        ("SIM_OPOS_LNG".into(), home.lon),
        ("SIM_OPOS_ALT".into(), home.alt),
        ("SIM_OPOS_HDG".into(), home.heading.rem_euclid(360.0)),
    ]
}

/// True for a path that looks like a model file SITL will read.
pub fn is_model_path(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> LaunchSpec {
        LaunchSpec {
            frame: "octa-quad".into(),
            model: Some(PathBuf::from("C:\\Sim Models\\heavy_octa.json")),
            home: Home {
                lat: -15.7801,
                lon: -47.9292,
                alt: 1172.5,
                heading: 370.0,
            },
            speedup: 1.0,
            defaults: vec![
                PathBuf::from("C:\\data\\sitl\\copter.parm"),
                PathBuf::from("C:\\data\\sitl\\rcs-sim.parm"),
            ],
            wipe: true,
            instance: 0,
        }
    }

    #[test]
    fn builds_the_command_line() {
        assert_eq!(
            spec().args().unwrap(),
            [
                "-M",
                "octa-quad:C:\\Sim Models\\heavy_octa.json",
                "-O",
                "-15.7801000,-47.9292000,1172.5,10",
                "-s",
                "1",
                "-I",
                "0",
                "--serial0",
                "tcp:0",
                "--defaults",
                "C:\\data\\sitl\\copter.parm,C:\\data\\sitl\\rcs-sim.parm",
                "--wipe",
            ]
        );
        assert_eq!(spec().tcp_port(), 5760);
    }

    #[test]
    fn plain_frames_and_no_defaults() {
        let mut s = spec();
        s.model = None;
        s.defaults.clear();
        s.wipe = false;
        s.speedup = 2.5;
        s.instance = 1;
        let args = s.args().unwrap();
        assert_eq!(args[1], "octa-quad");
        assert_eq!(args[5], "2.5");
        assert!(!args.contains(&"--defaults".to_owned()));
        assert!(!args.contains(&"--wipe".to_owned()));
        assert_eq!(s.tcp_port(), 5770);
    }

    #[test]
    fn rejects_what_sitl_would_misread() {
        let mut s = spec();
        s.model = Some(PathBuf::from("model.JSON"));
        assert!(matches!(s.args(), Err(LaunchError::ModelExtension(_))));
        let mut s = spec();
        s.defaults.push(PathBuf::from("C:\\a,b\\x.param"));
        assert!(matches!(s.args(), Err(LaunchError::CommaInPath(_))));
        let mut s = spec();
        s.home.lat = 91.0;
        assert!(matches!(s.args(), Err(LaunchError::Home(_))));
        let mut s = spec();
        s.speedup = 0.0;
        assert_eq!(s.args(), Err(LaunchError::Speedup));
    }

    #[test]
    fn param_file_and_home_params() {
        let text = param_file(&[("SIM_WIND_SPD".into(), 5.0), ("SIM_WIND_DIR".into(), 22.5)]);
        assert!(text.ends_with("SIM_WIND_SPD 5\nSIM_WIND_DIR 22.5\n"));
        let home = home_params(&spec().home);
        assert_eq!(home[3], ("SIM_OPOS_HDG".into(), 10.0));
        assert_eq!(trim(-0.0), "0");
        assert!(is_model_path(Path::new("a/b.json")));
        assert!(!is_model_path(Path::new("a/b.txt")));
    }
}
