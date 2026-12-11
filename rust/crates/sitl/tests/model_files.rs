//! Checks real model files when `SITL_MODEL_DIR` points at a folder of them (opt-in: the sample
//! models are not part of the repository). Every `.json` file in the folder must parse without
//! errors.
//!
//! ```text
//! SITL_MODEL_DIR="../sim models" cargo test -p control-station-sitl --test model_files -- --nocapture
//! ```
use control_station_sitl::parse_model;

#[test]
fn model_files_in_sitl_model_dir_parse() {
    let Ok(dir) = std::env::var("SITL_MODEL_DIR") else {
        eprintln!("SITL_MODEL_DIR not set; skipped");
        return;
    };
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).expect("SITL_MODEL_DIR is readable") {
        let path = entry.expect("directory entry").path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("model file is readable");
        let model = parse_model(&text);
        println!(
            "{}: mass {:?}, motors {:?}, per-motor entries {}, ignored {:?}, warnings {:?}",
            path.display(),
            model.value("mass"),
            model.num_motors(),
            model.motors.len(),
            model.ignored,
            model.warnings
        );
        assert!(
            model.errors.is_empty(),
            "{}: {:?}",
            path.display(),
            model.errors
        );
        checked += 1;
    }
    assert!(checked > 0, "no .json files in {dir}");
}
