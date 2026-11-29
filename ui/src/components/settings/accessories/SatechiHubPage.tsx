import { DockPortsView } from "../../DockPortsView";
import { LabeledRow, SettingsSection } from "../../SettingsPrimitives";
import type { SettingsPageProps } from "../pageProps";

/** Satechi hub: ports and details. */
export function SatechiHubPage({ acc }: SettingsPageProps) {
  return (
    <>
      <SettingsSection
        title="Ports"
        footer="Click a port to see what's plugged into it. Thunderbolt devices take the first free Thunderbolt port, since the system doesn't tell which one they're in."
      >
        <div className="p-3.5">
          <DockPortsView layout={acc.satechiHub.ports} />
        </div>
      </SettingsSection>

      {acc.satechiHub.ports.serialNumber && (
        <SettingsSection title="About">
          <LabeledRow title="Serial Number">
            <span className="font-mono-tabular text-[12px] text-white/70">
              {acc.satechiHub.ports.serialNumber}
            </span>
          </LabeledRow>
        </SettingsSection>
      )}
    </>
  );
}
