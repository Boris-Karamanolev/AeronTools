import type {
  AccessoriesSnapshot,
  AppPreferences,
  AppSnapshot,
  PlatformCapabilities,
} from "../../types";
import type { AccessoryKey } from "../AccessoriesSection";

/** Everything a settings tab or accessory page reads: the snapshot and shortcuts into it. */
export interface SettingsPageProps {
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
