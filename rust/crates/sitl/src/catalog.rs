//! Where SITL builds come from.
//!
//! - Windows: the Cygwin builds Mission Planner uses, under `Tools/MissionPlanner/sitl/`. Only
//!   Dev, Beta and Stable exist there (no per-version builds), and each needs the Cygwin DLLs next
//!   to the executable.
//! - Linux: every Copter SITL build in the firmware manifest (`SITL_x86_64_linux_gnu` or
//!   `SITL_arm_linux_gnueabihf`): latest, beta, stable and every `stable-x.y.z`.
use std::cmp::Ordering;

use control_station_firmware::{compare_versions, is_trusted_url, ManifestEntry};
use serde::Serialize;

pub const MP_SITL_BASE: &str = "https://firmware.ardupilot.org/Tools/MissionPlanner/sitl/";

/// The Cygwin runtime the Windows builds need: `(file name, URL-encoded name)`.
pub const CYGWIN_DLLS: &[(&str, &str)] = &[
    ("cygatomic-1.dll", "cygatomic-1.dll"),
    ("cyggcc_s-1.dll", "cyggcc_s-1.dll"),
    ("cyggcc_s-seh-1.dll", "cyggcc_s-seh-1.dll"),
    ("cyggomp-1.dll", "cyggomp-1.dll"),
    ("cygiconv-2.dll", "cygiconv-2.dll"),
    ("cygintl-8.dll", "cygintl-8.dll"),
    ("cygquadmath-0.dll", "cygquadmath-0.dll"),
    ("cygssp-0.dll", "cygssp-0.dll"),
    ("cygstdc++-6.dll", "cygstdc%2B%2B-6.dll"),
    ("cygwin1.dll", "cygwin1.dll"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SitlPlatform {
    Windows,
    LinuxX64,
    /// 32-bit ARM builds; on 64-bit ARM (Jetson) they need the armhf runtime installed.
    LinuxArm,
    Unsupported,
}

impl SitlPlatform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "linux") && cfg!(target_arch = "x86_64") {
            Self::LinuxX64
        } else if cfg!(target_os = "linux")
            && (cfg!(target_arch = "arm") || cfg!(target_arch = "aarch64"))
        {
            Self::LinuxArm
        } else {
            Self::Unsupported
        }
    }

    /// The manifest platform name of the builds for this platform.
    pub fn manifest_platform(self) -> Option<&'static str> {
        match self {
            Self::LinuxX64 => Some("SITL_x86_64_linux_gnu"),
            Self::LinuxArm => Some("SITL_arm_linux_gnueabihf"),
            _ => None,
        }
    }

    pub fn executable_name(self) -> &'static str {
        match self {
            Self::Windows => "ArduCopter.exe",
            _ => "arducopter",
        }
    }
}

/// One file to download for a build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildFile {
    pub url: String,
    pub file_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildKind {
    Stable,
    Beta,
    Dev,
    /// A specific release (`stable-4.5.7`).
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SitlBuild {
    /// Stable id, also the cache folder name (`stable`, `beta`, `dev`, `4.5.7`).
    pub id: String,
    pub label: String,
    pub kind: BuildKind,
    pub version: Option<String>,
    /// The executable first, then its runtime files.
    pub files: Vec<BuildFile>,
}

impl SitlBuild {
    pub fn executable(&self) -> &BuildFile {
        &self.files[0]
    }
}

fn windows_build(id: &str, label: &str, kind: BuildKind, folder: &str) -> SitlBuild {
    let base = format!("{MP_SITL_BASE}{folder}");
    let mut files = vec![BuildFile {
        url: format!("{base}ArduCopter.elf"),
        file_name: SitlPlatform::Windows.executable_name().into(),
    }];
    files.extend(CYGWIN_DLLS.iter().map(|(name, encoded)| BuildFile {
        url: format!("{base}{encoded}"),
        file_name: (*name).into(),
    }));
    SitlBuild {
        id: id.into(),
        label: label.into(),
        kind,
        version: None,
        files,
    }
}

/// The three Windows builds, Stable first.
pub fn windows_builds() -> Vec<SitlBuild> {
    vec![
        windows_build("stable", "Stable", BuildKind::Stable, "CopterStable/"),
        windows_build("beta", "Beta", BuildKind::Beta, "Beta/"),
        windows_build("dev", "Dev (latest)", BuildKind::Dev, ""),
    ]
}

/// Copter SITL builds for a manifest platform: Stable, Beta, Dev, then every release newest first.
/// `entries` comes from `parse_manifest_entries` (all formats).
pub fn linux_builds(entries: &[ManifestEntry], platform: &str) -> Vec<SitlBuild> {
    let copter: Vec<&ManifestEntry> = entries
        .iter()
        .filter(|e| {
            e.platform == platform
                && e.vehicle_type.eq_ignore_ascii_case("Copter")
                && e.mav_type.eq_ignore_ascii_case("Copter")
                && is_trusted_url(&e.url)
        })
        .collect();
    let file = |e: &ManifestEntry| BuildFile {
        url: e.url.clone(),
        file_name: SitlPlatform::LinuxX64.executable_name().into(),
    };
    let mut out = Vec::new();
    for (kind_text, id, label, kind) in [
        ("OFFICIAL", "stable", "Stable", BuildKind::Stable),
        ("BETA", "beta", "Beta", BuildKind::Beta),
        ("DEV", "dev", "Dev (latest)", BuildKind::Dev),
    ] {
        if let Some(e) = copter
            .iter()
            .filter(|e| e.version_type.eq_ignore_ascii_case(kind_text))
            .max_by(|a, b| compare_versions(&a.version, &b.version))
        {
            out.push(SitlBuild {
                id: id.into(),
                label: format!("{label} ({})", e.version),
                kind,
                version: Some(e.version.clone()),
                files: vec![file(e)],
            });
        }
    }
    let mut releases: Vec<&&ManifestEntry> = copter
        .iter()
        .filter(|e| {
            e.version_type
                .to_ascii_uppercase()
                .strip_prefix("STABLE-")
                .is_some_and(|v| v == e.version)
        })
        .collect();
    releases.sort_by(|a, b| match compare_versions(&b.version, &a.version) {
        Ordering::Equal => a.url.cmp(&b.url),
        other => other,
    });
    releases.dedup_by(|a, b| a.version == b.version);
    out.extend(releases.into_iter().map(|e| SitlBuild {
        id: e.version.clone(),
        label: e.version.clone(),
        kind: BuildKind::Version,
        version: Some(e.version.clone()),
        files: vec![file(e)],
    }));
    out
}

/// A cache folder name that is safe on every file system.
pub fn cache_folder(build_id: &str) -> String {
    let name: String = build_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.chars().all(|c| c == '.') {
        "_".into()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use control_station_firmware::parse_manifest_entries;
    use serde_json::json;

    fn entry(
        platform: &str,
        mav_type: &str,
        kind: &str,
        version: &str,
        url: &str,
    ) -> serde_json::Value {
        json!({
            "platform": platform, "vehicletype": "Copter", "mav-type": mav_type, "format": "ELF",
            "mav-firmware-version-type": kind, "mav-firmware-version": version, "url": url,
        })
    }

    #[test]
    fn windows_builds_point_at_the_mission_planner_folders() {
        let builds = windows_builds();
        assert_eq!(
            builds.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            ["stable", "beta", "dev"]
        );
        let stable = &builds[0];
        assert_eq!(
            stable.executable().url,
            "https://firmware.ardupilot.org/Tools/MissionPlanner/sitl/CopterStable/ArduCopter.elf"
        );
        assert_eq!(stable.executable().file_name, "ArduCopter.exe");
        assert_eq!(stable.files.len(), 1 + CYGWIN_DLLS.len());
        let stdcpp = stable
            .files
            .iter()
            .find(|f| f.file_name == "cygstdc++-6.dll")
            .unwrap();
        assert!(stdcpp.url.ends_with("CopterStable/cygstdc%2B%2B-6.dll"));
        assert_eq!(
            builds[2].executable().url,
            "https://firmware.ardupilot.org/Tools/MissionPlanner/sitl/ArduCopter.elf"
        );
        assert!(builds
            .iter()
            .flat_map(|b| &b.files)
            .all(|f| is_trusted_url(&f.url)));
    }

    #[test]
    fn linux_builds_list_channels_then_every_release() {
        let x64 = "SITL_x86_64_linux_gnu";
        let base = "https://firmware.ardupilot.org/Copter";
        let manifest = json!({"firmware": [
            entry(x64, "Copter", "OFFICIAL", "4.7.3", &format!("{base}/stable/{x64}/arducopter")),
            entry(x64, "Copter", "BETA", "4.7.4", &format!("{base}/beta/{x64}/arducopter")),
            entry(x64, "Copter", "DEV", "4.8.0", &format!("{base}/latest/{x64}/arducopter")),
            entry(x64, "Copter", "STABLE-4.7.3", "4.7.3", &format!("{base}/stable-4.7.3/{x64}/arducopter")),
            entry(x64, "Copter", "STABLE-4.5.7", "4.5.7", &format!("{base}/stable-4.5.7/{x64}/arducopter")),
            entry(x64, "Copter", "STABLE-4.10.0", "4.10.0", &format!("{base}/stable-4.10.0/{x64}/arducopter")),
            entry(x64, "HELICOPTER", "STABLE-4.5.7", "4.5.7", &format!("{base}/stable-4.5.7/{x64}-heli/arducopter-heli")),
            entry("SITL_arm_linux_gnueabihf", "Copter", "STABLE-4.5.7", "4.5.7", &format!("{base}/stable-4.5.7/arm/arducopter")),
            entry(x64, "Copter", "STABLE-4.4.0", "4.4.0", "https://evil.example.com/arducopter"),
        ]});
        let entries = parse_manifest_entries(manifest.to_string().as_bytes()).unwrap();
        let builds = linux_builds(&entries, x64);
        assert_eq!(
            builds.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            ["stable", "beta", "dev", "4.10.0", "4.7.3", "4.5.7"]
        );
        assert_eq!(builds[0].label, "Stable (4.7.3)");
        assert_eq!(
            builds[5].executable().url,
            format!("{base}/stable-4.5.7/{x64}/arducopter")
        );
        assert_eq!(builds[5].executable().file_name, "arducopter");
        assert_eq!(builds[5].kind, BuildKind::Version);
        assert_eq!(linux_builds(&entries, "SITL_arm_linux_gnueabihf").len(), 1);
    }

    #[test]
    fn cache_folders_are_safe() {
        assert_eq!(cache_folder("4.5.7"), "4.5.7");
        assert_eq!(cache_folder("../x y"), ".._x_y");
        assert_eq!(cache_folder(".."), "_");
        assert_eq!(cache_folder(""), "_");
    }
}
