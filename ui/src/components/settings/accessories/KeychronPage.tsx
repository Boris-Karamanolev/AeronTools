import { DPIControlRow, LabeledRow, MacSegmented, MacSelect, MacToggle, SettingsSection } from "../../SettingsPrimitives";
import { GAMING_MOUSE_DPI_PRESETS, formatRateHz } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** Keychron M3 Mini 4K: DPI stages, report rate and sensor. */
export function KeychronPage({ acc, onKeychronUpdate }: SettingsPageProps) {
  return (
    <>
      <SettingsSection
        title="Performance"
        footer="DPI applies to the active stage; the button under the wheel switches stages. Changes are saved to onboard memory."
      >
        <LabeledRow title="Active DPI Stage">
          <MacSegmented<number>
            value={acc.keychronM3Mini.activeStage}
            options={acc.keychronM3Mini.stageDpis.map((dpi, idx) => ({
              value: idx,
              label: `S${idx + 1} · ${dpi}`,
            }))}
            onChange={(stage) =>
              onKeychronUpdate({
                activeStage: stage,
                dpi: acc.keychronM3Mini.stageDpis[stage] ?? 1600,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              })
            }
          />
        </LabeledRow>

        <DPIControlRow
          dpi={acc.keychronM3Mini.stageDpis[acc.keychronM3Mini.activeStage] ?? 1600}
          presets={GAMING_MOUSE_DPI_PRESETS}
          min={100}
          max={26000}
          onCommit={(dpi) =>
            onKeychronUpdate({
              activeStage: acc.keychronM3Mini.activeStage,
              dpi,
              reportRateHz: acc.keychronM3Mini.reportRateHz,
              liftOffMm: acc.keychronM3Mini.liftOffMm,
              motionSync: acc.keychronM3Mini.motionSync,
              angleSnapping: acc.keychronM3Mini.angleSnapping,
            })
          }
        />

        <LabeledRow title="Report Rate">
          <MacSelect<number>
            value={acc.keychronM3Mini.reportRateHz}
            options={[125, 250, 500, 1000, 2000, 4000]
              .filter((hz) => hz <= acc.keychronM3Mini.maxReportRateHz)
              .map((hz) => ({
                value: hz,
                label: formatRateHz(hz),
              }))}
            onChange={(reportRateHz) =>
              onKeychronUpdate({
                activeStage: acc.keychronM3Mini.activeStage,
                dpi:
                  acc.keychronM3Mini.stageDpis[acc.keychronM3Mini.activeStage] ?? 1600,
                reportRateHz,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              })
            }
          />
        </LabeledRow>
      </SettingsSection>

      <SettingsSection title="Sensor">
        <LabeledRow title="Lift-off distance">
          <MacSegmented<number>
            value={acc.keychronM3Mini.liftOffMm}
            options={[
              { value: 1, label: "1 mm" },
              { value: 2, label: "2 mm" },
            ]}
            onChange={(liftOffMm) =>
              onKeychronUpdate({
                activeStage: acc.keychronM3Mini.activeStage,
                dpi:
                  acc.keychronM3Mini.stageDpis[acc.keychronM3Mini.activeStage] ?? 1600,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              })
            }
          />
        </LabeledRow>
        <LabeledRow title="Motion sync">
          <MacToggle
            checked={acc.keychronM3Mini.motionSync}
            onChange={(motionSync) =>
              onKeychronUpdate({
                activeStage: acc.keychronM3Mini.activeStage,
                dpi:
                  acc.keychronM3Mini.stageDpis[acc.keychronM3Mini.activeStage] ?? 1600,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              })
            }
          />
        </LabeledRow>
        <LabeledRow title="Angle snapping">
          <MacToggle
            checked={acc.keychronM3Mini.angleSnapping}
            onChange={(angleSnapping) =>
              onKeychronUpdate({
                activeStage: acc.keychronM3Mini.activeStage,
                dpi:
                  acc.keychronM3Mini.stageDpis[acc.keychronM3Mini.activeStage] ?? 1600,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping,
              })
            }
          />
        </LabeledRow>
      </SettingsSection>

    </>
  );
}
