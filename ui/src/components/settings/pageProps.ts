import type {
  AccessoriesSnapshot,
  AppPreferences,
  AppSnapshot,
  BacklightEffect,
  GameModePolicy,
  MxWheelMode,
  PlatformCapabilities,
  RazerLighting,
  RgbLighting,
  TriggerSettings,
} from "../../types";
import type { AccessoryKey } from "../AccessoriesSection";

/** What the settings window can ask the app to do. */
export interface SettingsActions {
  onRefresh: () => void;
  onUpdatePreferences: (next: AppPreferences) => void;
  onSetGameMode: (policy: GameModePolicy) => void;
  onSetCaffeine: (active: boolean, durationSeconds: number | null) => void;
  onDisplayBrightness: (id: string, level: number) => void;
  onDisplayVolume: (id: string, level: number) => void;
  onDisplayMute: (id: string, muted: boolean) => void;
  onDisplayInput: (id: string, code: number) => void;
  onMxMasterDpi: (dpi: number) => void;
  onMxMasterSmartShift: (mode: MxWheelMode, enabled: boolean, threshold: number) => void;
  onLogitechGDpi: (dpi: number) => void;
  onLogitechGReportRate: (hz: number) => void;
  onLogitechGTriggers: (triggers: TriggerSettings) => void;
  onMxKeyboardBacklight: (params: {
    enabled: boolean;
    autoBrightness: boolean;
    batterySaving: boolean;
    level: number;
    durationSeconds: number;
    effect: BacklightEffect;
  }) => void;
  onMxKeyboardFnInversion: (standardFn: boolean) => void;
  onGKeyboardLighting: (brightness: number, lighting: RgbLighting) => void;
  onKeychronUpdate: (params: {
    activeStage: number;
    dpi: number;
    reportRateHz: number;
    liftOffMm: number;
    motionSync: boolean;
    angleSnapping: boolean;
  }) => void;
  onRazerDockLighting: (brightness: number | null, lighting: RazerLighting | null) => void;
}

/** Everything a settings tab or accessory page reads: the snapshot, shortcuts into it, and the actions. */
export interface SettingsPageProps extends SettingsActions {
  snapshot: AppSnapshot;
  prefs: AppPreferences;
  caps: PlatformCapabilities;
  acc: AccessoriesSnapshot;
  setPref: <K extends keyof AppPreferences>(key: K, value: AppPreferences[K]) => void;
  /** The accessory shown on the Accessories tab, and whether the user picked it. */
  selectedAcc: AccessoryKey;
  setSelectedAcc: (key: AccessoryKey) => void;
  setUserPickedAcc: (picked: boolean) => void;
}
