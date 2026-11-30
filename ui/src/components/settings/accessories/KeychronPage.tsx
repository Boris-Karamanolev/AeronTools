import { aeronApi } from "../../../api";
import { KEYCHRON_KEY, readKeychron, type KeychronSettings } from "../../../compositeSettings";
import { useWrite } from "../../../snapshotStore";
import { DPIControlRow, LabeledRow, MacSegmented, MacSelect, MacToggle, SettingsSection } from "../../SettingsPrimitives";
import { GAMING_MOUSE_DPI_PRESETS, formatRateHz } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** Keychron M3 Mini 4K: DPI, report rate and sensor. */
export function KeychronPage({ acc }: SettingsPageProps) {
  const write = useWrite();
  const mouse = acc.keychronM3Mini;

  // The mouse takes all of its settings in one write, so every change sends the full set, merged
  // with the changes still on their way.
  const update = (patch: Partial<KeychronSettings>) =>
    void write(KEYCHRON_KEY, readKeychron, patch, aeronApi.setKeychronSettings);

  return (
    <>
      <SettingsSection title="Performance" footer="Changes are saved to onboard memory.">
        <DPIControlRow
          dpi={mouse.dpi}
          presets={GAMING_MOUSE_DPI_PRESETS}
          min={100}
          max={26000}
          onCommit={(dpi) => update({ dpi })}
        />

        <LabeledRow title="Report Rate">
          <MacSelect<number>
            value={mouse.reportRateHz}
            options={[125, 250, 500, 1000, 2000, 4000]
              .filter((hz) => hz <= mouse.maxReportRateHz)
              .map((hz) => ({
                value: hz,
                label: formatRateHz(hz),
              }))}
            onChange={(reportRateHz) => update({ reportRateHz })}
          />
        </LabeledRow>
      </SettingsSection>

      <SettingsSection title="Sensor">
        <LabeledRow title="Lift-off distance">
          <MacSegmented<number>
            value={mouse.liftOffMm}
            options={[
              { value: 1, label: "1 mm" },
              { value: 2, label: "2 mm" },
            ]}
            onChange={(liftOffMm) => update({ liftOffMm })}
          />
        </LabeledRow>
        <LabeledRow title="Motion sync">
          <MacToggle checked={mouse.motionSync} onChange={(motionSync) => update({ motionSync })} />
        </LabeledRow>
        <LabeledRow title="Angle snapping">
          <MacToggle
            checked={mouse.angleSnapping}
            onChange={(angleSnapping) => update({ angleSnapping })}
          />
        </LabeledRow>
      </SettingsSection>
    </>
  );
}
