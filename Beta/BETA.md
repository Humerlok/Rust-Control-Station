# Rust Control Station — Beta

*[Versão em português](BETA.pt.md)*

Beta version for testing. It may have bugs: **do not use it on a real flight without validating it first.**

## Download

Open the repository's Releases page and download the file for your system:

https://github.com/humerlok/rust-control-station/releases

| System | File |
|---|---|
| Windows | `*-setup.exe` (or `.msi`), x64 or arm64 |
| Debian / Ubuntu | `.deb` |
| Fedora | `.rpm` |
| Other Linux distros | `.AppImage` |

Each version has **x86_64** installers (regular PCs) and **ARM64** installers (Raspberry Pi, Jetson, Windows on ARM). The file name shows the architecture: `x64`/`amd64`/`x86_64` or `arm64`/`aarch64`/`ARM64`.

## Install

**Windows:** run the `.exe`. SmartScreen will warn about an "unknown app" because the installer is not signed. Click *More info* and then *Run anyway*. WebView2 already ships with an up-to-date Windows 10/11.

**Debian / Ubuntu:**
```bash
sudo apt install ./Rust.Control.Station_*.deb
```

**Fedora:**
```bash
sudo dnf install ./Rust.Control.Station-*.rpm
```

**AppImage:**
```bash
chmod +x Rust.Control.Station_*.AppImage
./Rust.Control.Station_*.AppImage
```

**Linux, serial port:** to connect over USB, add your user to the serial group and log out/in:
```bash
sudo usermod -aG dialout $USER      # Debian/Ubuntu
sudo usermod -aG dialout,lock $USER # Fedora
```

## Try it without a drone

In *Connect*, choose the **Replay (log)** type. It needs an ArduPilot `.BIN` file, which does not come with the installer. When you pick the type, the system file dialog opens so you can select the file (afterwards, the button next to it changes the log); then click *Connect*.

While the log plays, a playback bar appears under the map in *Flight Data*: play/pause, the timeline (drag to go back or forward in the flight), elapsed time and speed (0.5x, 1x, 1.5x, 2x). At the end, play restarts the log.

## What to test

- Connection (serial, TCP, UDP) and the Flight Data screen
- Parameters: download, edit, save and load `.param`
- Calibration, Extended Tuning and MAVLink Inspector
- Mission planning: upload and download
- MAVFTP and firmware flashing (**only tested against a fake bootloader, do not flash a board you care about**)

## What is new in this version

- **Save file**: Download in MAVFTP, *Save file* in Flight Plan and *Save to file* in Parameters open a dialog to choose where to save.
- **MAVFTP**: the *Places* shortcuts now show only the folders that exist on the vehicle.
- **Quick View**: the Mission Planner options, grouped by category (includes the 2nd GPS: `GPS2 satellites`, `GPS2 fix type`, `GPS2 HDOP`...).
- **HUD**: flight mode highlighted; it turns red for 2 s when it changes.
- **Messages**: alerts, critical errors and PreArm show in a coloured strip at the bottom of the map (red, orange, yellow).
- **Several vehicles/components**: the selector next to the connection lists every SYSID/component (e.g. `1-1 QUADROTOR`, `1-154 GIMBAL`), and a warning appears when there is more than one SYSID.

## Report problems

Open an issue at https://github.com/humerlok/rust-control-station/issues with:
- version (the downloaded file name) and operating system
- steps to reproduce
- board/firmware used and what showed on screen

## Make a new version (maintainer)

1. Set `version` in `rust/Cargo.toml`, `rust/desktop/src-tauri/tauri.conf.json` and `rust/desktop/ui/package.json`.
2. Commit and push the tag:
   ```bash
   git tag beta-0.1.0
   git push origin beta-0.1.0
   ```
3. Follow it in the *Actions* tab. In about 15–25 min the installers appear in *Releases*, marked as pre-release.

To only test the build without publishing, use *Actions → Beta release → Run workflow*. The files are kept as artifacts of the run.
