import type { ReactNode } from "react";
import { Cable, HardDrive, Keyboard, Mouse, type LucideIcon } from "lucide-react";
import type { AccessoriesSnapshot } from "../../types";
import type { AccessoryKey } from "../AccessoriesSection";
import { GKeyboardPage } from "./accessories/GKeyboardPage";
import { GMousePage } from "./accessories/GMousePage";
import { KeychronPage } from "./accessories/KeychronPage";
import { MxKeyboardPage } from "./accessories/MxKeyboardPage";
import { MxMasterPage } from "./accessories/MxMasterPage";
import { RazerDockPage } from "./accessories/RazerDockPage";
import { SatechiHubPage } from "./accessories/SatechiHubPage";
import type { SettingsPageProps } from "./pageProps";

export interface AccessoryEntry {
  key: AccessoryKey;
  /** The tile's label; the full name comes from the device. */
  shortName: string;
  icon: LucideIcon;
  /** Docks have no battery, so they get no battery row or alert settings. */
  hasBattery: boolean;
  page: (props: SettingsPageProps) => ReactNode;
}

/** Every supported accessory, in the order the settings window lists them. */
export const ACCESSORIES: AccessoryEntry[] = [
  { key: "mxMaster", shortName: "MX Master", icon: Mouse, hasBattery: true, page: MxMasterPage },
  { key: "logitechGMouse", shortName: "G2 Superstrike", icon: Mouse, hasBattery: true, page: GMousePage },
  { key: "mxKeyboard", shortName: "MX Keyboard", icon: Keyboard, hasBattery: true, page: MxKeyboardPage },
  { key: "logitechGKeyboard", shortName: "G515 TKL", icon: Keyboard, hasBattery: true, page: GKeyboardPage },
  { key: "keychronM3Mini", shortName: "M3 Mini 4K", icon: Mouse, hasBattery: true, page: KeychronPage },
  { key: "razerDock", shortName: "Razer Dock", icon: HardDrive, hasBattery: false, page: RazerDockPage },
  { key: "satechiHub", shortName: "Satechi Hub", icon: Cable, hasBattery: false, page: SatechiHubPage },
];

export function firstConnectedAccessory(acc: AccessoriesSnapshot): AccessoryKey | null {
  return ACCESSORIES.find((entry) => acc[entry.key].connected)?.key ?? null;
}
