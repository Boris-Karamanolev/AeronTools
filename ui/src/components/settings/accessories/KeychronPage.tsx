import { aeronApi } from "../../../api";
import { useRun } from "../../../snapshotStore";
import { DPIControlRow, LabeledRow, MacSegmented, MacSelect, MacToggle, SettingsSection } from "../../SettingsPrimitives";
import { GAMING_MOUSE_DPI_PRESETS, formatRateHz } from "../format";
import type { SettingsPageProps } from "../pageProps";

type KeychronSettings = Parameters<typeof aeronApi.setKeychronSettings>[0];

/** Keychron M3 Mini 4K: DPI stages, report rate and sensor. */
export function KeychronPage({ acc }: SettingsPageProps) {
  const run = useRun();
  const mouse = acc.keychronM3Mini;
  const activeDpi = mouse.stageDpis[mouse.activeStage] ?? 1600;

  // The mouse takes all of its settings in one write, so every change sends the full set.
  const update = (patch: Partial<KeychronSettings>) =>
    void run(
      aeronApi.setKeychronSettings({
        activeStage: mouse.activeStage,
        dpi: activeDpi,
        reportRateHz: mouse.reportRateHz,
        liftOffMm: mouse.liftOffMm,
        motionSync: mouse.motionSync,
        angleSnapping: mouse.angleSnapping,
        ...patch,
      })
    );

  return (
    <>
      <SettingsSection
        title="Performance"
        footer="DPI applies to the active stage; the button under the wheel switches stages. Changes are saved to onboard memory."
      >
        <LabeledRow title="Active DPI Stage">
          <MacSegmented<number>
            value={mouse.activeStage}
            options={mouse.stageDpis.map((dpi, idx) => ({
              value: idx,
              label: `S${idx + 1} · ${dpi}`,
            }))}
            onChange={(stage) =>
              update({ activeStage: stage, dpi: mouse.stageDpis[stage] ?? 1600 })
            }
          />
        </LabeledRow>

        <DPIControlRow
          dpi={activeDpi}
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
