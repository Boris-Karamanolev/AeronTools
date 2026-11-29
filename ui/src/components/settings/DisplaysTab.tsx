import { RefreshCw } from "lucide-react";
import { DisplayCard } from "../DisplayCard";
import { LabeledRow, MacToggle, SettingsSection } from "../SettingsPrimitives";
import type { SettingsPageProps } from "./pageProps";

/** External displays and monitor controls. */
export function DisplaysTab({ snapshot, prefs, caps, setPref, onRefresh, onDisplayBrightness, onDisplayVolume, onDisplayMute, onDisplayInput }: SettingsPageProps) {
  return (
    <div className="mx-auto max-w-[540px] space-y-6">
      <SettingsSection
        title="Monitor Controls"
        footer="Each monitor's brightness and volume are remembered by its EDID identity."
      >
        <LabeledRow
          title="Input source switching"
          subtitle="Show the DDC/CI input menu on external display cards"
        >
          <MacToggle
            checked={prefs.showInputSwitching}
            onChange={(v) => setPref("showInputSwitching", v)}
          />
        </LabeledRow>
        {caps.supportsMediaKeysFollowPointer && (
          <LabeledRow
            title="Brightness shortcuts follow the pointer"
            subtitle="Ctrl+Alt+F1 and F2 adjust only the screen under the cursor"
          >
            <MacToggle
              checked={prefs.mediaKeysControlPointerDisplay}
              onChange={(v) => setPref("mediaKeysControlPointerDisplay", v)}
            />
          </LabeledRow>
        )}
      </SettingsSection>

      <div className="space-y-2.5">
        <div className="flex items-center justify-between px-[8px]">
          <h3 className="text-[12px] font-semibold text-white/82">
            Connected External Displays ({snapshot.displays.filter((d) => !d.isBuiltin).length})
          </h3>
          <button type="button" onClick={onRefresh} className="aeron-btn">
            <RefreshCw className="h-[11px] w-[11px]" />
            <span>Rescan</span>
          </button>
        </div>

        {snapshot.displays.filter((d) => !d.isBuiltin).length === 0 ? (
          <div className="aeron-settings-group px-4 py-4 text-center text-[12px] text-white/45">
            No external displays connected.
          </div>
        ) : (
          <div className="space-y-3">
            {snapshot.displays
              .filter((d) => !d.isBuiltin)
              .map((d) => (
                <DisplayCard
                  key={d.id}
                  display={d}
                  showInputSwitching={prefs.showInputSwitching}
                  onBrightnessChange={(lvl) => onDisplayBrightness(d.id, lvl)}
                  onVolumeChange={(lvl) => onDisplayVolume(d.id, lvl)}
                  onToggleMute={() => onDisplayMute(d.id, !d.isMuted)}
                  onSelectInput={(code) => onDisplayInput(d.id, code)}
                />
              ))}
          </div>
        )}
      </div>
    </div>
  );
}
