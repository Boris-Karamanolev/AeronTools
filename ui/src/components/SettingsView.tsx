import { useEffect, useState } from "react";
import { Info, Monitor, Settings, Sliders } from "lucide-react";
import { aeronApi } from "../api";
import { useRun } from "../snapshotStore";
import type { AppPreferences, AppSnapshot } from "../types";
import { NO_CAPABILITIES } from "../types";
import type { AccessoryKey } from "./AccessoriesSection";
import { AboutTab } from "./settings/AboutTab";
import { firstConnectedAccessory } from "./settings/accessoryCatalog";
import { AccessoriesTab } from "./settings/AccessoriesTab";
import { DisplaysTab } from "./settings/DisplaysTab";
import { GeneralTab } from "./settings/GeneralTab";
import type { SettingsPageProps } from "./settings/pageProps";

export type SettingsTab = "general" | "displays" | "accessories" | "about";

interface SettingsViewProps {
  snapshot: AppSnapshot;
  initialTab?: SettingsTab;
  initialAccessory?: AccessoryKey | null;
}

/** The settings window: a toolbar of tabs over the selected tab's page. */
export function SettingsView({
  snapshot,
  initialTab = "general",
  initialAccessory = null,
}: SettingsViewProps) {
  const run = useRun();
  const [tab, setTab] = useState<SettingsTab>(initialTab);
  const [userPickedAcc, setUserPickedAcc] = useState<boolean>(initialAccessory !== null);
  const [selectedAcc, setSelectedAcc] = useState<AccessoryKey>(
    () => initialAccessory ?? firstConnectedAccessory(snapshot.accessories) ?? "mxMaster"
  );

  useEffect(() => {
    setTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    if (initialAccessory) {
      setUserPickedAcc(true);
      setSelectedAcc(initialAccessory);
    }
  }, [initialAccessory]);

  // Until the user picks one, follow the first connected accessory.
  const connectedKey = firstConnectedAccessory(snapshot.accessories);
  useEffect(() => {
    if (!userPickedAcc && connectedKey) {
      setSelectedAcc(connectedKey);
    }
  }, [userPickedAcc, connectedKey]);

  const prefs = snapshot.preferences;
  const caps = snapshot.capabilities ?? NO_CAPABILITIES;
  const acc = snapshot.accessories;

  const setPref = <K extends keyof AppPreferences>(key: K, value: AppPreferences[K]) => {
    void run(aeronApi.updatePreferences({ ...prefs, [key]: value }));
  };

  const page: SettingsPageProps = {
    snapshot,
    prefs,
    caps,
    acc,
    setPref,
    selectedAcc,
    setSelectedAcc,
    setUserPickedAcc,
  };

  const tabs: Array<{ id: SettingsTab; label: string; icon: React.ReactNode }> = [
    { id: "general", label: "General", icon: <Settings className="h-[18px] w-[18px]" strokeWidth={1.65} /> },
    { id: "displays", label: "Displays", icon: <Monitor className="h-[18px] w-[18px]" strokeWidth={1.65} /> },
    { id: "accessories", label: "Accessories", icon: <Sliders className="h-[18px] w-[18px]" strokeWidth={1.65} /> },
    { id: "about", label: "About", icon: <Info className="h-[18px] w-[18px]" strokeWidth={1.65} /> },
  ];

  return (
    <div className="aeron-settings-surface flex h-screen flex-col text-white/92">
      {/* Tab toolbar */}
      <nav
        className="aeron-toolbar flex items-center justify-center gap-2 pb-[10px] pt-[12px]"
        data-tauri-drag-region
      >
        {tabs.map((item) => {
          const active = tab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setTab(item.id)}
              className={`flex min-w-[82px] flex-col items-center gap-[3.5px] rounded-[9px] px-3.5 py-[6px] transition-all ${
                active
                  ? "bg-white/[0.13] text-[#0a84ff] shadow-[inset_0_0.5px_0_rgba(255,255,255,0.14),0_0.5px_1.5px_rgba(0,0,0,0.3)]"
                  : "text-white/56 hover:bg-white/[0.06] hover:text-white/88"
              }`}
            >
              {item.icon}
              <span className="text-[10.5px] font-medium tracking-[-0.005em]">{item.label}</span>
            </button>
          );
        })}
      </nav>

      {/* Scrollable Grouped Form Content */}
      <div className="flex-1 overflow-y-auto px-8 py-6">
        {tab === "general" && <GeneralTab {...page} />}

        {tab === "displays" && <DisplaysTab {...page} />}

        {tab === "accessories" && <AccessoriesTab {...page} />}

        {tab === "about" && <AboutTab {...page} />}
      </div>
    </div>
  );
}
