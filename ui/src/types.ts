export type ThermalPressure = "nominal" | "fair" | "serious" | "critical";
export type GameModePolicy = "automatic" | "forcedOn" | "forcedOff";
export type MxWheelMode = "ratchet" | "freeSpin";
export type BacklightEffect =
  | "staticLight"
  | "breathing"
  | "contrast"
  | "reaction"
  | "random"
  | "waves";
export type RgbEffect = "off" | "fixed" | "breathing" | "colorCycle" | "colorWave";
export type RazerMode = "off" | "staticColor" | "breathing" | "spectrum" | "wave";
export type BreathingStyle = "single" | "dual" | "random";
export type WaveDirection = "leftToRight" | "rightToLeft";

export type AccessoryButtonAction =
  | "systemDefault"
  | "missionControl"
  | "appExpose"
  | "showDesktop"
  | "launchpad"
  | "spaceLeft"
  | "spaceRight"
  | "navigateBack"
  | "navigateForward"
  | "playPause"
  | "mutePointerDisplay"
  | "toggleBuiltinScreen"
  | "toggleCaffeine"
  | "toggleWheelMode"
  | "copy"
  | "paste";

export type MxThumbwheelAction =
  | "horizontalScroll"
  | "displayBrightness"
  | "displayVolume"
  | "switchWorkspaces"
  | "switchTabs"
  | "zoom";

export interface InputSourceOption {
  code: number;
  name: string;
}

export interface ExternalDisplayInfo {
  id: string;
  settingsKey: string;
  name: string;
  brightness: number;
  volume: number;
  isMuted: boolean;
  inputSources: InputSourceOption[];
  currentInput: number | null;
  hasHardwareControl: boolean;
  isBuiltin: boolean;
  isEnabled: boolean;
}

/** The laptop's own screen, which only the Mac app switches off. */
export interface BuiltinDisplayState {
  present: boolean;
  isTurnedOff: boolean;
  canTurnOff: boolean;
}

export interface FanReading {
  index: number;
  name: string;
  rpm: number;
  maxRpm: number | null;
  isManual?: boolean;
}

export interface ThermalSnapshot {
  supported: boolean;
  pressure: ThermalPressure;
  cpuCelsius: number | null;
  gpuCelsius: number | null;
  batteryCelsius: number | null;
  fans: FanReading[];
}

export interface WattageSnapshot {
  supported: boolean;
  isPluggedIn: boolean;
  isCharging: boolean;
  batteryLevel: number | null;
  systemLoadWatts: number | null;
  inputWatts: number | null;
  adapterWatts: number | null;
  batteryWatts: number | null;
  voltage: number | null;
  amperage: number | null;
  batteryHealthPercent: number | null;
  cycleCount: number | null;
  /** Rated cycle count. Only macOS reports it. */
  designCycleCount?: number | null;
}

/** Game Mode is the Mac app's alone. Windows, Linux and the Steam Deck get `supported: false` and show nothing. */
export interface GameModeState {
  supported: boolean;
  isActive: boolean;
  policy: GameModePolicy;
  backendName: string;
}

export interface CaffeineState {
  isActive: boolean;
  endsAtMs: number | null;
  isAutomatic: boolean;
  /** Turned on by hand. Missing from an older daemon. */
  isManual?: boolean;
}

export interface DockAttachedDevice {
  id: string;
  name: string;
  detail: string;
  icon: string;
}

export interface DockPort {
  id: string;
  kind: "thunderbolt" | "usbA";
  number: number;
  title: string;
  devices: DockAttachedDevice[];
}

export interface DockLayout {
  isPresent: boolean;
  thunderbolt: DockPort[];
  usbA: DockPort[];
  ethernetInterface: string | null;
  /** A cable is plugged in. The dock's adapter is present even without one. */
  ethernetLinkActive?: boolean | null;
  serialNumber: string | null;
}

export interface RgbColor {
  red: number;
  green: number;
  blue: number;
}

export interface RgbLighting {
  effect: RgbEffect;
  color: RgbColor;
  speed: number;
}

export interface RazerLighting {
  mode: RazerMode | null;
  primary: RgbColor;
  secondary: RgbColor;
  breathing: BreathingStyle;
  waveDirection: WaveDirection;
}

export interface TriggerSettings {
  actuation: number;
  rapidTrigger: number;
  haptics: number;
}

export interface MxMasterOptions {
  standardVerticalScroll: boolean;
  smoothScrolling: boolean;
  scrollSpeedMultiplier: number;
  thumbwheelAction: MxThumbwheelAction;
  invertThumbwheel: boolean;
  middleButtonAction: AccessoryButtonAction;
  backButtonAction: AccessoryButtonAction;
  forwardButtonAction: AccessoryButtonAction;
  gestureButtonAction: AccessoryButtonAction;
  modeShiftButtonAction: AccessoryButtonAction;
  hapticPanelButtonAction: AccessoryButtonAction;
  gesturesEnabled: boolean;
  gestureUpAction: AccessoryButtonAction;
  gestureDownAction: AccessoryButtonAction;
  gestureLeftAction: AccessoryButtonAction;
  gestureRightAction: AccessoryButtonAction;
  savesToMouse: boolean;
}

export interface MxMasterState extends MxMasterOptions {
  connected: boolean;
  name: string;
  connection: string | null;
  batteryPercent: number | null;
  isCharging: boolean;
  dpi: number;
  minDpi: number;
  maxDpi: number;
  dpiStep: number;
  wheelMode: MxWheelMode;
  smartShiftEnabled: boolean;
  smartShiftThreshold: number;
}

export interface MxKeyboardState {
  connected: boolean;
  name: string;
  connection: string | null;
  batteryPercent: number | null;
  isCharging: boolean;
  backlightEnabled: boolean;
  automaticBrightness: boolean;
  batterySaving: boolean;
  backlightLevel: number;
  backlightEffect: BacklightEffect;
  supportedEffects: BacklightEffect[];
  durationSeconds: number;
  fnInversion: boolean | null;
  currentHost: number | null;
  keyActions: Record<string, AccessoryButtonAction>;
  /** The keyboard reported its backlight settings; until then those fields are placeholders. */
  backlightAvailable?: boolean;
  keys?: MxKeyboardKey[];
}

/** One F-row key as the keyboard reports it. */
export interface MxKeyboardKey {
  position: number;
  taskId: number;
  divertable: boolean;
}

export interface LogitechGMouseState {
  connected: boolean;
  name: string;
  connection: string | null;
  batteryPercent: number | null;
  isCharging: boolean;
  dpi: number;
  minDpi: number;
  maxDpi: number;
  reportRateHz: number;
  supportedReportRates: number[];
  liftOffDistance: number;
  triggers: TriggerSettings | null;
  backButtonAction: AccessoryButtonAction;
  forwardButtonAction: AccessoryButtonAction;
  savesToOnboardProfile: boolean;
}

export interface LogitechGKeyboardState {
  connected: boolean;
  name: string;
  connection: string | null;
  batteryPercent: number | null;
  isCharging: boolean;
  brightness: number;
  maxBrightness: number;
  lighting: RgbLighting;
  supportedEffects: RgbEffect[];
  gameModeOn: boolean;
}

export interface KeychronM3MiniState {
  connected: boolean;
  name: string;
  connection: string | null;
  batteryPercent: number | null;
  isCharging: boolean;
  /** The one DPI the mouse uses: setting it writes it to every stage. */
  dpi: number;
  reportRateHz: number;
  maxReportRateHz: number;
  liftOffMm: number;
  motionSync: boolean;
  angleSnapping: boolean;
  backButtonAction: AccessoryButtonAction;
  forwardButtonAction: AccessoryButtonAction;
}

export interface RazerDockState {
  connected: boolean;
  name: string;
  firmware: string | null;
  serialNumber: string | null;
  brightness: number | null;
  lighting: RazerLighting | null;
  ports: DockLayout;
}

export interface SatechiHubState {
  connected: boolean;
  name: string;
  ports: DockLayout;
}

export interface AccessoriesSnapshot {
  mxMaster: MxMasterState;
  mxKeyboard: MxKeyboardState;
  logitechGMouse: LogitechGMouseState;
  logitechGKeyboard: LogitechGKeyboardState;
  keychronM3Mini: KeychronM3MiniState;
  razerDock: RazerDockState;
  satechiHub: SatechiHubState;
}

export interface HotkeyBinding {
  action: string;
  label: string;
  accelerator: string | null;
}

export interface AppPreferences {
  showAccessoriesCard: boolean;
  showWattageMeter: boolean;
  showBatteryHealth: boolean;
  showThermals: boolean;
  autoTurnOffBuiltin: boolean;
  showInputSwitching: boolean;
  mediaKeysControlPointerDisplay: boolean;
  launchAtLogin: boolean;
  lowBatteryAlertEnabled: boolean;
  lowBatteryThreshold: number;
  caffeineWithExternalDisplay: boolean;
  caffeineOnPowerAdapter: boolean;
  // Mac-only settings. The engine keeps them in the shared file; this app passes them through
  // unchanged. Missing from an older daemon.
  caffeineWhileStreaming?: boolean;
  turnOffKeyboardWithScreen?: boolean;
  quitAppOnLastWindowClosed?: boolean;
  smoothWheelScrolling?: boolean;
  switchAudioToMonitor?: boolean;
  showMenuBarIcon?: boolean;
  showDockIcon?: boolean;
  showWirelessDisplayCard?: boolean;
  showResolutionMenu?: boolean;
  menuBarStat?: "none" | "watts" | "cpuTemperature" | "wattsAndTemperature";
  brightnessAutomation?: "off" | "matchMacBook" | "schedule";
  scheduleNightStart?: number;
  scheduleDayStart?: number;
  scheduleDayBrightness?: number;
  scheduleNightBrightness?: number;
  /** The Mac app's global shortcuts, as Carbon key codes. */
  macHotkeys?: unknown[];
  /** The Mac app's Wireless Display settings. */
  wirelessDisplay?: Record<string, unknown>;
  daemonPort: number;
  hotkeys: HotkeyBinding[];
  monitorSettings: Record<string, unknown>;
}

export interface AppSnapshot {
  platform: string;
  isSteamos: boolean;
  displays: ExternalDisplayInfo[];
  /** Missing from an older daemon. */
  builtinDisplay?: BuiltinDisplayState;
  accessories: AccessoriesSnapshot;
  wattage: WattageSnapshot;
  thermals: ThermalSnapshot;
  caffeine: CaffeineState;
  gameMode: GameModeState;
  preferences: AppPreferences;
  /** Missing from an older daemon: treat every capability as false. */
  capabilities?: PlatformCapabilities;
}

/** Features some platforms lack. A setting whose capability is false stays hidden. */
export interface PlatformCapabilities {
  /** Mouse button, gesture, scroll and key remapping. macOS only. */
  supportsInputRemapping: boolean;
  supportsLaunchAtLogin: boolean;
  supportsMediaKeysFollowPointer: boolean;
  supportsCaffeineRules: boolean;
  supportsBatteryAlerts: boolean;
  /** macOS only, and only the Mac app has the controls. */
  supportsGameMode: boolean;
}

export const NO_CAPABILITIES: PlatformCapabilities = {
  supportsInputRemapping: false,
  supportsLaunchAtLogin: false,
  supportsMediaKeysFollowPointer: false,
  supportsCaffeineRules: false,
  supportsBatteryAlerts: false,
  supportsGameMode: false,
};

/**
 * A change for the engine, as the `Action` enum in core/daemon/src/action.rs decodes it: the
 * variant's name in `type`, and its fields next to it. scripts/parity/check-types.mjs fails CI
 * when the two drift. A `?` field is one the engine fills in when it is left out.
 */
export type Action =
  | { type: "refresh" }
  | { type: "setDisplayBrightness"; displayId: string; level: number }
  | { type: "setDisplayVolume"; displayId: string; level: number }
  | { type: "setDisplayMuted"; displayId: string; muted: boolean }
  | { type: "setDisplayInput"; displayId: string; code: number }
  | { type: "setCaffeine"; active: boolean; durationSeconds: number | null }
  | { type: "toggleCaffeine" }
  | ({ type: "updatePreferences" } & AppPreferences)
  | { type: "setMxMasterDpi"; dpi: number }
  | { type: "setMxMasterSmartShift"; wheelMode: MxWheelMode; smartShiftEnabled: boolean; threshold: number }
  | { type: "setLogitechGDpi"; dpi: number }
  | { type: "setLogitechGReportRate"; hz: number }
  | ({ type: "setLogitechGTriggers" } & TriggerSettings)
  | {
      type: "setMxKeyboardBacklight";
      enabled: boolean;
      autoBrightness: boolean;
      batterySaving?: boolean;
      level: number;
      durationSeconds?: number;
      effect: BacklightEffect;
    }
  | { type: "setMxKeyboardFnInversion"; standardFn: boolean }
  | { type: "setGKeyboardLighting"; brightness: number; lighting: RgbLighting }
  | {
      type: "setKeychronSettings";
      dpi: number;
      reportRateHz: number;
      liftOffMm: number;
      motionSync: boolean;
      angleSnapping: boolean;
    }
  | { type: "setRazerDockLighting"; brightness: number | null; lighting: RazerLighting | null };

/** The fields of the action named `K`, without its `type`. */
export type ActionFields<K extends Action["type"]> = Omit<Extract<Action, { type: K }>, "type">;
