import { aeronApi } from "../../api";
import { useRun } from "../../snapshotStore";
import type { GameModePolicy } from "../../types";
import { LabeledRow, MacSegmented, MacToggle, SettingsSection, StatusDot } from "../SettingsPrimitives";
import type { SettingsPageProps } from "./pageProps";

/** General settings: app, cards, Game Mode, keep-awake, shortcuts and the local API. */
export function GeneralTab({ snapshot, prefs, caps, setPref }: SettingsPageProps) {
  const run = useRun();
  return (
    <div className="mx-auto max-w-[540px] space-y-6">
      {caps.supportsLaunchAtLogin && (
        <SettingsSection title="App">
          <LabeledRow title="Launch at login">
            <MacToggle
              checked={prefs.launchAtLogin}
              onChange={(v) => setPref("launchAtLogin", v)}
            />
          </LabeledRow>
        </SettingsSection>
      )}

      <SettingsSection
        title="Tray Popover"
        footer="Choose which live hardware modules appear in the tray popover."
      >
        <LabeledRow title="Accessories cards" subtitle="Connected mice, keyboards, and Thunderbolt docks">
          <MacToggle
            checked={prefs.showAccessoriesCard}
            onChange={(v) => setPref("showAccessoriesCard", v)}
          />
        </LabeledRow>
        <LabeledRow title="Power & Battery card" subtitle="Live wattage draw, adapter rating, and battery reserve">
          <MacToggle
            checked={prefs.showWattageMeter}
            onChange={(v) => setPref("showWattageMeter", v)}
          />
        </LabeledRow>
        <LabeledRow
          title="Battery health & cycle count"
          disabled={!prefs.showWattageMeter}
        >
          <MacToggle
            checked={prefs.showBatteryHealth}
            disabled={!prefs.showWattageMeter}
            onChange={(v) => setPref("showBatteryHealth", v)}
          />
        </LabeledRow>
        <LabeledRow title="Thermals card" subtitle="CPU, GPU, battery temperatures, pressure, and fan RPM">
          <MacToggle
            checked={prefs.showThermals}
            onChange={(v) => setPref("showThermals", v)}
          />
        </LabeledRow>
      </SettingsSection>

      <SettingsSection
        title="Game Mode"
        footer={`Backend: ${snapshot.gameMode.backendName}. Automatic enables Game Mode when a fullscreen game runs; Force On prioritizes CPU/GPU scheduling immediately.`}
      >
        <LabeledRow title="Status">
          <div className="flex items-center gap-2">
            <StatusDot isActive={snapshot.gameMode.isActive} />
            <span className="text-[12px] font-medium text-white/85">
              {snapshot.gameMode.policy === "forcedOn"
                ? "Forced On"
                : snapshot.gameMode.policy === "forcedOff"
                  ? "Forced Off"
                  : snapshot.gameMode.isActive
                    ? "Active"
                    : "Automatic"}
            </span>
          </div>
        </LabeledRow>
        <LabeledRow title="Policy">
          <MacSegmented<GameModePolicy>
            value={snapshot.gameMode.policy}
            options={[
              { value: "automatic", label: "Automatic" },
              { value: "forcedOn", label: "Force On" },
              { value: "forcedOff", label: "Off" },
            ]}
            onChange={(policy) => void run(aeronApi.setGameModePolicy(policy))}
          />
        </LabeledRow>
      </SettingsSection>

      <SettingsSection
        title="Caffeine"
        footer="Prevents display and system sleep while active."
      >
        <LabeledRow title="Keep awake">
          <MacToggle
            checked={snapshot.caffeine.isActive}
            onChange={(v) => void run(aeronApi.setCaffeine(v, null))}
          />
        </LabeledRow>
        {caps.supportsCaffeineRules && (
          <>
            <LabeledRow title="Keep awake while external display connected">
              <MacToggle
                checked={prefs.caffeineWithExternalDisplay}
                onChange={(v) => setPref("caffeineWithExternalDisplay", v)}
              />
            </LabeledRow>
            <LabeledRow title="Keep awake while on power adapter">
              <MacToggle
                checked={prefs.caffeineOnPowerAdapter}
                onChange={(v) => setPref("caffeineOnPowerAdapter", v)}
              />
            </LabeledRow>
          </>
        )}
      </SettingsSection>

      <SettingsSection title="Global Shortcuts">
        {prefs.hotkeys
          .filter((hk) => hk.action !== "toggleBuiltinScreen")
          .map((hk) => (
          <LabeledRow key={hk.action} title={hk.label}>
            <kbd className="font-mono-tabular rounded-[5px] border border-white/[0.14] bg-white/[0.07] px-2 py-[2.5px] text-[11px] font-medium text-white/80 shadow-[inset_0_0.5px_0_rgba(255,255,255,0.1)]">
              {hk.accelerator ?? "Not Set"}
            </kbd>
          </LabeledRow>
        ))}
      </SettingsSection>

      <SettingsSection
        title="Local Companion API"
        footer="Used by the SteamOS Decky Loader Quick Access plugin and local automation scripts. Bound strictly to localhost."
      >
        <LabeledRow title="HTTP Loopback Endpoint">
          <span className="font-mono-tabular rounded-[5px] border border-white/[0.1] bg-black/25 px-2 py-[2.5px] text-[11px] text-white/75">
            http://127.0.0.1:{prefs.daemonPort}
          </span>
        </LabeledRow>
      </SettingsSection>
    </div>
  );
}
