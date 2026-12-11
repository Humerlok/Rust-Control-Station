/**
 * The only module that talks to the backend: `api` is the Tauri implementation or, in a plain browser
 * (`?mock=1` or no Tauri runtime), the fake one. Components must use `api`, never call `invoke`/`listen` directly.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createMockBackend } from "./mockBackend";
import type {
  ActionInfo,
  CalibrationKind,
  CalibrationState,
  ConnectionConfig,
  DeviceInfo,
  DroneCanState,
  BoardInfo,
  BoardSummary,
  FirmwareBuild,
  FirmwareQuery,
  FlashProgress,
  FtpEntry,
  LoadedFirmware,
  FtpProgress,
  InspectorSnapshot,
  JoystickConfig,
  JoystickState,
  FieldInfo,
  LinkInfo,
  MissionCommandInfo,
  MissionItem,
  MissionKind,
  MissionProgress,
  MotorFrame,
  MotorTestRequest,
  MotorTestState,
  NodeImageInfo,
  NodeParam,
  NodeParamValue,
  ParamEntry,
  ParamMeta,
  ParamsProgress,
  ParsedParamFile,
  ReplayStatus,
  SerialPortInfo,
  SitlCatalog,
  SitlModel,
  SitlStartRequest,
  SitlStatus,
  SpinParam,
  StatusText,
  SpeedLogInfo,
  SpeedLogLang,
  SpeedLogMessage,
  SpeedLogMode,
  SpeedLogParam,
  SpeedLogPreset,
  SpeedLogSeries,
  SpeedLogTrace,
  SpeedLogType,
  Telemetry,
  VehicleLogEntry,
  VehicleLogProgress,
} from "./types";

export type Unlisten = () => void;

export interface Backend {
  listSerialPorts(): Promise<SerialPortInfo[]>;
  connect(config: ConnectionConfig): Promise<void>;
  disconnect(): Promise<void>;
  linkStatus(): Promise<LinkInfo>;
  telemetrySnapshot(): Promise<Telemetry>;
  selectVehicle(systemId: number, componentId: number): Promise<void>;
  quickFields(): Promise<FieldInfo[]>;
  listActions(): Promise<ActionInfo[]>;
  arm(force: boolean): Promise<string>;
  disarm(force: boolean): Promise<string>;
  setMode(mode: string): Promise<string>;
  setWaypoint(seq: number): Promise<string>;
  restartMission(): Promise<string>;
  doAction(name: string): Promise<string>;
  reboot(): Promise<string>;
  takeoff(altitudeM: number): Promise<string>;
  flyTo(lat: number, lon: number, altitudeM: number): Promise<string>;
  setHomeHere(lat: number, lon: number, altitudeM: number): Promise<string>;
  /** Native "open file" dialog for the log to replay; resolves to its path, or null when cancelled. */
  pickReplayLog(): Promise<string | null>;
  /** Where the replay is; null when the connection is not a log replay. */
  replayStatus(): Promise<ReplayStatus | null>;
  /** At the end of the log, starts it over. */
  replayPlay(): Promise<void>;
  replayPause(): Promise<void>;
  /** Jumps to `seconds` into the log. `settle` is false while the user is still dragging, true for the final position. */
  replaySeek(seconds: number, settle: boolean): Promise<void>;
  replaySetSpeed(speed: number): Promise<void>;
  /** The path flown up to `untilS`, as [lat, lon] pairs (thinned), to rebuild the map track after a jump. */
  replayTrack(untilS: number): Promise<Array<[number, number]>>;
  paramsRefresh(): Promise<number>;
  paramsList(): Promise<ParamEntry[]>;
  paramSet(name: string, value: number): Promise<number>;
  paramsMetadata(): Promise<Record<string, ParamMeta>>;
  paramsParseFile(text: string): Promise<ParsedParamFile>;
  /** Asks where to save the `.param` file; resolves to the path, or null when cancelled. */
  paramsSaveFile(defaultName: string): Promise<string | null>;
  calibrationStart(kind: CalibrationKind): Promise<string>;
  calibrationAccelConfirm(): Promise<string>;
  calibrationCompassAccept(): Promise<string>;
  calibrationCompassCancel(): Promise<string>;
  calibrationCancel(): Promise<string>;
  radioCalibrationFinish(): Promise<string>;
  calibrationStatus(): Promise<CalibrationState>;
  /** The motors to offer for the frame (FRAME_CLASS / FRAME_TYPE values, when known). */
  /** `genericCount` only applies to frames that are not in the layout table. */
  motorFrame(frameClass: number | null, frameType: number | null, genericCount: number | null): Promise<MotorFrame>;
  motorStart(request: MotorTestRequest): Promise<string>;
  motorStartAll(request: MotorTestRequest, count: number): Promise<string>;
  motorStartSequence(request: MotorTestRequest, count: number): Promise<string>;
  motorStopAll(count: number): Promise<string>;
  motorSetSpin(which: SpinParam, percent: number): Promise<string>;
  /** Streams ESC telemetry while the screen is open. */
  motorWatchEsc(enabled: boolean): Promise<void>;
  motorStatus(): Promise<MotorTestState>;
  /** Joysticks the PC sees, with the raw codes of their axes and buttons. */
  joystickDevices(): Promise<DeviceInfo[]>;
  joystickStatus(): Promise<JoystickState>;
  /** Starts sending the joystick to the vehicle; rejects with the refusal text (no vehicle, no joystick, replay). */
  joystickStart(config: JoystickConfig): Promise<void>;
  /** Applies a changed config to a running joystick. */
  joystickUpdate(config: JoystickConfig): Promise<void>;
  /** Stops and releases the override. */
  joystickStop(): Promise<void>;
  /** Streams live axes and buttons of `device` while the setup pop-up is open (axis/button detection, output bars). */
  joystickWatch(enabled: boolean, device: string | null): Promise<void>;
  /** Native "save" dialog for the profile JSON; the path, or null when cancelled. */
  joystickSaveProfile(json: string): Promise<string | null>;
  /** Native "open" dialog; the text of the chosen profile, or null when cancelled. */
  joystickLoadProfile(): Promise<string | null>;
  /** Relays a CAN bus of the autopilot (1 or 2) and speaks DroneCAN on it. */
  dronecanStart(bus: number): Promise<string>;
  dronecanStop(): Promise<string>;
  dronecanStatus(): Promise<DroneCanState>;
  dronecanParams(node: number): Promise<NodeParam[]>;
  /** Resolves with the value the node holds after the write. */
  dronecanSetParam(node: number, name: string, value: NodeParamValue): Promise<NodeParam>;
  dronecanSaveParams(node: number): Promise<string>;
  dronecanRestart(node: number): Promise<string>;
  /** Describes a firmware file (base64 of an `.apj` or a raw `.bin`). */
  dronecanInspectFirmware(dataBase64: string): Promise<NodeImageInfo>;
  /** Starts serving the file to the node; progress arrives in the DroneCAN state. */
  dronecanUpdateFirmware(node: number, dataBase64: string, force: boolean): Promise<string>;
  dronecanCancelUpdate(): Promise<string>;
  dronecanSetAllocation(enabled: boolean): Promise<string>;
  dronecanInspectorEnable(enabled: boolean): Promise<void>;
  /** Key: `node/kind/typeId/field` (kind 0 broadcast, 1 request, 2 response), arrays as `field[3]`. */
  dronecanInspectorWatch(key: string): Promise<void>;
  dronecanInspectorUnwatch(key: string): Promise<void>;
  dronecanInspectorClear(): Promise<void>;
  inspectorEnable(enabled: boolean): Promise<void>;
  inspectorWatch(key: string): Promise<void>;
  inspectorUnwatch(key: string): Promise<void>;
  inspectorClear(): Promise<void>;
  missionDownload(kind: MissionKind): Promise<MissionItem[]>;
  missionUpload(kind: MissionKind, items: MissionItem[]): Promise<void>;
  missionClear(kind: MissionKind): Promise<void>;
  missionCommands(): Promise<MissionCommandInfo[]>;
  missionParseFile(text: string): Promise<MissionItem[]>;
  /** Asks where to save the `.waypoints` file; resolves to the path, or null when cancelled. */
  missionSaveFile(defaultName: string, items: MissionItem[]): Promise<string | null>;
  ftpList(path: string): Promise<FtpEntry[]>;
  /** Asks where to save, then downloads the file there; resolves to the path, or null when cancelled. */
  ftpDownloadSave(path: string): Promise<string | null>;
  ftpUpload(path: string, dataBase64: string, verify: boolean): Promise<void>;
  ftpRemove(path: string): Promise<void>;
  ftpMkdir(path: string): Promise<void>;
  ftpRmdir(path: string): Promise<void>;
  ftpRename(from: string, to: string): Promise<void>;
  /** CRC32 computed by the vehicle, lowercase hex. */
  ftpCrc(path: string): Promise<string>;
  ftpCancel(): Promise<void>;
  firmwareCatalog(): Promise<BoardSummary[]>;
  firmwareBuilds(query: FirmwareQuery): Promise<FirmwareBuild[]>;
  firmwareLoadUrl(url: string): Promise<LoadedFirmware>;
  /** A local `.apj`, base64 encoded. */
  firmwareLoadFile(dataBase64: string): Promise<LoadedFirmware>;
  firmwareRebootBootloader(): Promise<void>;
  firmwareIdentify(port: string): Promise<BoardInfo>;
  firmwareFlash(port: string): Promise<BoardInfo>;
  firmwareCancel(): Promise<void>;
  /** Native "open log" dialog, then parses the file; null when cancelled. */
  speedlogOpen(): Promise<SpeedLogInfo | null>;
  speedlogClose(): Promise<void>;
  /** The log that is open, if any (it survives a reload of the UI). */
  speedlogInfo(): Promise<SpeedLogInfo | null>;
  speedlogTree(lang: SpeedLogLang): Promise<SpeedLogType[]>;
  /** Traces reduced to the visible window `range` (seconds; whole log when null); null entries cannot be plotted. */
  speedlogSeries(
    requests: SpeedLogTrace[],
    range: [number, number] | null,
    buckets?: number,
  ): Promise<Array<SpeedLogSeries | null>>;
  speedlogModes(): Promise<SpeedLogMode[]>;
  speedlogParams(lang: SpeedLogLang): Promise<SpeedLogParam[]>;
  speedlogMessages(lang: SpeedLogLang): Promise<SpeedLogMessage[]>;
  speedlogPresets(): Promise<SpeedLogPreset[]>;
  /** The vehicle's onboard logs (MAVFTP /APM/LOGS when available, else LOG_REQUEST_LIST). */
  logsList(): Promise<VehicleLogEntry[]>;
  /** Downloads a log (or takes it from the cache) and opens it in SpeedLOG. */
  logsOpen(entry: VehicleLogEntry): Promise<SpeedLogInfo>;
  /** Asks where to save, then downloads the log there; the path, or null when cancelled. */
  logsSave(entry: VehicleLogEntry): Promise<string | null>;
  logsCancel(): Promise<void>;
  onLogsProgress(cb: (p: VehicleLogProgress) => void): Promise<Unlisten>;
  onTelemetry(cb: (t: Telemetry) => void): Promise<Unlisten>;
  onStatusText(cb: (m: StatusText) => void): Promise<Unlisten>;
  onLink(cb: (l: LinkInfo) => void): Promise<Unlisten>;
  /** Replay position and controls, about 10 times a second while playing; null once the link is not a replay. */
  onReplay(cb: (s: ReplayStatus | null) => void): Promise<Unlisten>;
  onParamsProgress(cb: (p: ParamsProgress) => void): Promise<Unlisten>;
  onCalibration(cb: (c: CalibrationState) => void): Promise<Unlisten>;
  onMotorTest(cb: (s: MotorTestState) => void): Promise<Unlisten>;
  onJoystick(cb: (s: JoystickState) => void): Promise<Unlisten>;
  onDroneCan(cb: (s: DroneCanState) => void): Promise<Unlisten>;
  onDroneCanInspector(cb: (s: InspectorSnapshot) => void): Promise<Unlisten>;
  onInspector(cb: (s: InspectorSnapshot) => void): Promise<Unlisten>;
  onMissionProgress(cb: (p: MissionProgress) => void): Promise<Unlisten>;
  onFtpProgress(cb: (progress: FtpProgress) => void): Promise<Unlisten>;
  onFlashProgress(cb: (progress: FlashProgress) => void): Promise<Unlisten>;
  /** Builds, frames, simulation controls and failures; `refresh` re-reads the build list online. */
  sitlCatalog(refresh: boolean): Promise<SitlCatalog>;
  /** Downloads a build (progress in `sitl` events); `force` downloads it again. */
  sitlPrepare(id: string, force: boolean): Promise<void>;
  /** Reads a model file and checks it against `frame`. */
  sitlInspectModel(path: string, frame: string | null): Promise<SitlModel>;
  /** Downloads if needed, starts the simulator and connects to it. */
  sitlStart(request: SitlStartRequest): Promise<SitlStatus>;
  sitlStop(): Promise<void>;
  /** Connects the link to the running simulator again. */
  sitlReconnect(): Promise<void>;
  sitlStatus(): Promise<SitlStatus>;
  sitlLog(): Promise<string[]>;
  sitlSetControl(id: string, value: number): Promise<void>;
  sitlSetParam(name: string, value: number): Promise<number>;
  /** For the motor failure `value` is the bitmask of failed motors. */
  sitlSetFailure(id: string, active: boolean, value: number | null): Promise<void>;
  sitlClearFailures(): Promise<void>;
  /** Native file dialog; a `binary` chosen here is then allowed to run. Null when cancelled. */
  sitlPickFile(kind: "model" | "params" | "binary"): Promise<string | null>;
  onSitl(cb: (s: SitlStatus) => void): Promise<Unlisten>;
  onSitlLog(cb: (line: string) => void): Promise<Unlisten>;
}

// Event names must match the `emit(...)` calls in src-tauri/src/main.rs.
const subscribe =
  <T>(event: string) =>
  (cb: (payload: T) => void): Promise<Unlisten> =>
    listen<T>(event, (e) => cb(e.payload));

// Each entry maps to a `#[tauri::command]` in src-tauri (camelCase args here, snake_case command names).
const tauriBackend: Backend = {
  listSerialPorts: () => invoke("list_serial_ports"),
  connect: (config) => invoke("connect", { config }),
  disconnect: () => invoke("disconnect"),
  linkStatus: () => invoke("link_status"),
  telemetrySnapshot: () => invoke("telemetry_snapshot"),
  selectVehicle: (systemId, componentId) => invoke("select_vehicle", { systemId, componentId }),
  quickFields: () => invoke("quick_fields"),
  listActions: () => invoke("list_actions"),
  arm: (force) => invoke("arm", { force }),
  disarm: (force) => invoke("disarm", { force }),
  setMode: (mode) => invoke("set_mode", { mode }),
  setWaypoint: (seq) => invoke("set_waypoint", { seq }),
  restartMission: () => invoke("restart_mission"),
  doAction: (name) => invoke("do_action", { name }),
  reboot: () => invoke("reboot"),
  takeoff: (altitudeM) => invoke("takeoff", { altitudeM }),
  flyTo: (lat, lon, altitudeM) => invoke("fly_to", { lat, lon, altitudeM }),
  setHomeHere: (lat, lon, altitudeM) => invoke("set_home_here", { lat, lon, altitudeM }),
  pickReplayLog: () => invoke("pick_replay_log"),
  replayStatus: () => invoke("replay_status"),
  replayPlay: () => invoke("replay_play"),
  replayPause: () => invoke("replay_pause"),
  replaySeek: (seconds, settle) => invoke("replay_seek", { seconds, settle }),
  replaySetSpeed: (speed) => invoke("replay_set_speed", { speed }),
  replayTrack: (untilS) => invoke("replay_track", { untilS }),
  paramsRefresh: () => invoke("params_refresh"),
  paramsList: () => invoke("params_list"),
  paramSet: (name, value) => invoke("param_set", { name, value }),
  paramsMetadata: () => invoke("params_metadata"),
  paramsParseFile: (text) => invoke("params_parse_file", { text }),
  paramsSaveFile: (defaultName) => invoke("params_save_file", { defaultName }),
  calibrationStart: (kind) => invoke("calibration_start", { kind }),
  calibrationAccelConfirm: () => invoke("calibration_accel_confirm"),
  calibrationCompassAccept: () => invoke("calibration_compass_accept"),
  calibrationCompassCancel: () => invoke("calibration_compass_cancel"),
  calibrationCancel: () => invoke("calibration_cancel"),
  radioCalibrationFinish: () => invoke("radio_calibration_finish"),
  calibrationStatus: () => invoke("calibration_status"),
  // The Rust command (motor_cmds.rs) names this argument `class`.
  motorFrame: (frameClass, frameType, genericCount) => invoke("motor_frame", { class: frameClass, frameType, genericCount }),
  motorStart: (request) => invoke("motor_start", { request }),
  motorStartAll: (request, count) => invoke("motor_start_all", { request, count }),
  motorStartSequence: (request, count) => invoke("motor_start_sequence", { request, count }),
  motorStopAll: (count) => invoke("motor_stop_all", { count }),
  motorSetSpin: (which, percent) => invoke("motor_set_spin", { which, percent }),
  motorWatchEsc: (enabled) => invoke("motor_watch_esc", { enabled }),
  motorStatus: () => invoke("motor_status"),
  joystickDevices: () => invoke("joystick_devices"),
  joystickStatus: () => invoke("joystick_status"),
  joystickStart: (config) => invoke("joystick_start", { config }),
  joystickUpdate: (config) => invoke("joystick_update", { config }),
  joystickStop: () => invoke("joystick_stop"),
  joystickWatch: (enabled, device) => invoke("joystick_watch", { enabled, device }),
  joystickSaveProfile: (json) => invoke("joystick_save_profile", { json }),
  joystickLoadProfile: () => invoke("joystick_load_profile"),
  dronecanStart: (bus) => invoke("dronecan_start", { bus }),
  dronecanStop: () => invoke("dronecan_stop"),
  dronecanStatus: () => invoke("dronecan_status"),
  dronecanParams: (node) => invoke("dronecan_params", { node }),
  dronecanSetParam: (node, name, value) => invoke("dronecan_set_param", { node, name, value }),
  dronecanSaveParams: (node) => invoke("dronecan_save_params", { node }),
  dronecanRestart: (node) => invoke("dronecan_restart", { node }),
  dronecanInspectFirmware: (data) => invoke("dronecan_inspect_firmware", { data }),
  dronecanUpdateFirmware: (node, data, force) => invoke("dronecan_update_firmware", { node, data, force }),
  dronecanCancelUpdate: () => invoke("dronecan_cancel_update"),
  dronecanSetAllocation: (enabled) => invoke("dronecan_set_allocation", { enabled }),
  dronecanInspectorEnable: (enabled) => invoke("dronecan_inspector_enable", { enabled }),
  dronecanInspectorWatch: (key) => invoke("dronecan_inspector_watch", { key }),
  dronecanInspectorUnwatch: (key) => invoke("dronecan_inspector_unwatch", { key }),
  dronecanInspectorClear: () => invoke("dronecan_inspector_clear"),
  inspectorEnable: (enabled) => invoke("inspector_enable", { enabled }),
  inspectorWatch: (key) => invoke("inspector_watch", { key }),
  inspectorUnwatch: (key) => invoke("inspector_unwatch", { key }),
  inspectorClear: () => invoke("inspector_clear"),
  missionDownload: (kind) => invoke("mission_download", { kind }),
  missionUpload: (kind, items) => invoke("mission_upload", { kind, items }),
  missionClear: (kind) => invoke("mission_clear", { kind }),
  missionCommands: () => invoke("mission_commands"),
  missionParseFile: (text) => invoke("mission_parse_file", { text }),
  missionSaveFile: (defaultName, items) => invoke("mission_save_file", { defaultName, items }),
  ftpList: (path) => invoke("ftp_list", { path }),
  ftpDownloadSave: (path) => invoke("ftp_download_save", { path }),
  ftpUpload: (path, data, verify) => invoke("ftp_upload", { path, data, verify }),
  ftpRemove: (path) => invoke("ftp_remove", { path }),
  ftpMkdir: (path) => invoke("ftp_mkdir", { path }),
  ftpRmdir: (path) => invoke("ftp_rmdir", { path }),
  ftpRename: (from, to) => invoke("ftp_rename", { from, to }),
  ftpCrc: (path) => invoke("ftp_crc", { path }),
  ftpCancel: () => invoke("ftp_cancel"),
  firmwareCatalog: () => invoke("firmware_catalog"),
  firmwareBuilds: (query) => invoke("firmware_builds", { query }),
  firmwareLoadUrl: (url) => invoke("firmware_load_url", { url }),
  firmwareLoadFile: (data) => invoke("firmware_load_file", { data }),
  firmwareRebootBootloader: () => invoke("firmware_reboot_bootloader"),
  firmwareIdentify: (port) => invoke("firmware_identify", { port }),
  firmwareFlash: (port) => invoke("firmware_flash", { port }),
  firmwareCancel: () => invoke("firmware_cancel"),
  speedlogOpen: () => invoke("speedlog_open"),
  speedlogClose: () => invoke("speedlog_close"),
  speedlogInfo: () => invoke("speedlog_info"),
  speedlogTree: (lang) => invoke("speedlog_tree", { lang }),
  speedlogSeries: (requests, range, buckets) => invoke("speedlog_series", { requests, range, buckets }),
  speedlogModes: () => invoke("speedlog_modes"),
  speedlogParams: (lang) => invoke("speedlog_params", { lang }),
  speedlogMessages: (lang) => invoke("speedlog_messages", { lang }),
  speedlogPresets: () => invoke("speedlog_presets"),
  logsList: () => invoke("logs_list"),
  logsOpen: (entry) => invoke("logs_open", { entry }),
  logsSave: (entry) => invoke("logs_save", { entry }),
  logsCancel: () => invoke("logs_cancel"),
  onTelemetry: subscribe<Telemetry>("telemetry"),
  onStatusText: subscribe<StatusText>("statustext"),
  onLink: subscribe<LinkInfo>("link"),
  onReplay: subscribe<ReplayStatus | null>("replay"),
  onParamsProgress: subscribe<ParamsProgress>("params-progress"),
  onCalibration: subscribe<CalibrationState>("calibration"),
  onMotorTest: subscribe<MotorTestState>("motor-test"),
  onJoystick: subscribe<JoystickState>("joystick"),
  onDroneCan: subscribe<DroneCanState>("dronecan"),
  onDroneCanInspector: subscribe<InspectorSnapshot>("dronecan-inspector"),
  onInspector: subscribe<InspectorSnapshot>("inspector"),
  onMissionProgress: subscribe<MissionProgress>("mission-progress"),
  onFtpProgress: subscribe<FtpProgress>("ftp-progress"),
  onFlashProgress: subscribe<FlashProgress>("flash-progress"),
  onLogsProgress: subscribe<VehicleLogProgress>("logs-progress"),
  sitlCatalog: (refresh) => invoke("sitl_catalog", { refresh }),
  sitlPrepare: (id, force) => invoke("sitl_prepare", { id, force }),
  sitlInspectModel: (path, frame) => invoke("sitl_inspect_model", { path, frame }),
  sitlStart: (request) => invoke("sitl_start", { request }),
  sitlStop: () => invoke("sitl_stop"),
  sitlReconnect: () => invoke("sitl_reconnect"),
  sitlStatus: () => invoke("sitl_status"),
  sitlLog: () => invoke("sitl_log"),
  sitlSetControl: (id, value) => invoke("sitl_set_control", { id, value }),
  sitlSetParam: (name, value) => invoke("sitl_set_param", { name, value }),
  sitlSetFailure: (id, active, value) => invoke("sitl_set_failure", { id, active, value }),
  sitlClearFailures: () => invoke("sitl_clear_failures"),
  sitlPickFile: (kind) => invoke("sitl_pick_file", { kind }),
  onSitl: subscribe<SitlStatus>("sitl"),
  onSitlLog: subscribe<string>("sitl-log"),
};

// Mock when asked via `?mock=1` or when not running inside the Tauri webview.
const useMock =
  typeof window !== "undefined" &&
  (new URLSearchParams(window.location.search).has("mock") || !("__TAURI_INTERNALS__" in window));

export const isMockBackend = useMock;
export const api: Backend = useMock ? createMockBackend() : tauriBackend;
