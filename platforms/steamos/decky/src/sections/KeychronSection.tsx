import { DropdownItem, PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import { formatBatterySubtitle, formatRateHz } from "../format";
import type { SectionProps } from "./SectionProps";

/** Keychron M3 Mini 4K: DPI stage, report rate and sensor. */
export function KeychronSection({ state, sendImmediate, sendThrottled }: SectionProps) {
  const acc = state.accessories;
  const keychronActiveDpi = acc.keychronM3Mini.stageDpis[acc.keychronM3Mini.activeStage] ?? 1600;

  return (
    <PanelSection title={acc.keychronM3Mini.name}>
      <PanelSectionRow>
        <DropdownItem
          label="DPI Stage"
          description={
            formatBatterySubtitle(
              acc.keychronM3Mini.batteryPercent,
              acc.keychronM3Mini.isCharging,
              acc.keychronM3Mini.connection
            ) || undefined
          }
          rgOptions={acc.keychronM3Mini.stageDpis.map((dpi, idx) => ({
            data: idx,
            label: `Stage ${idx + 1} (${dpi} DPI)`,
          }))}
          selectedOption={acc.keychronM3Mini.activeStage}
          onChange={(opt) => {
            const activeStage = opt.data;
            const dpi = acc.keychronM3Mini.stageDpis[activeStage] ?? 1600;
            sendImmediate(
              "/api/accessories/keychron",
              {
                activeStage,
                dpi,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  keychronM3Mini: { ...prev.accessories.keychronM3Mini, activeStage },
                },
              })
            );
          }}
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <SliderField
          label={`Stage ${acc.keychronM3Mini.activeStage + 1} DPI`}
          value={keychronActiveDpi}
          min={100}
          max={26000}
          step={100}
          showValue
          onChange={(dpi) =>
            sendThrottled(
              "keychron-dpi",
              "/api/accessories/keychron",
              {
                activeStage: acc.keychronM3Mini.activeStage,
                dpi,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              },
              (prev) => {
                const nextDpis = [...prev.accessories.keychronM3Mini.stageDpis];
                nextDpis[prev.accessories.keychronM3Mini.activeStage] = dpi;
                return {
                  ...prev,
                  accessories: {
                    ...prev.accessories,
                    keychronM3Mini: {
                      ...prev.accessories.keychronM3Mini,
                      stageDpis: nextDpis,
                    },
                  },
                };
              }
            )
          }
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem
          label="Report Rate"
          rgOptions={[125, 250, 500, 1000, 2000, 4000]
            .filter((hz) => hz <= acc.keychronM3Mini.maxReportRateHz)
            .map((hz) => ({
              data: hz,
              label: formatRateHz(hz),
            }))}
          selectedOption={acc.keychronM3Mini.reportRateHz}
          onChange={(opt) =>
            sendImmediate(
              "/api/accessories/keychron",
              {
                activeStage: acc.keychronM3Mini.activeStage,
                dpi: keychronActiveDpi,
                reportRateHz: opt.data,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  keychronM3Mini: {
                    ...prev.accessories.keychronM3Mini,
                    reportRateHz: opt.data,
                  },
                },
              })
            )
          }
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem
          label="Lift-Off Distance"
          rgOptions={[
            { data: 1, label: "1 mm" },
            { data: 2, label: "2 mm" },
          ]}
          selectedOption={acc.keychronM3Mini.liftOffMm}
          onChange={(opt) =>
            sendImmediate(
              "/api/accessories/keychron",
              {
                activeStage: acc.keychronM3Mini.activeStage,
                dpi: keychronActiveDpi,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm: opt.data,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  keychronM3Mini: {
                    ...prev.accessories.keychronM3Mini,
                    liftOffMm: opt.data,
                  },
                },
              })
            )
          }
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField
          label="Motion Sync"
          checked={acc.keychronM3Mini.motionSync}
          onChange={(motionSync) =>
            sendImmediate(
              "/api/accessories/keychron",
              {
                activeStage: acc.keychronM3Mini.activeStage,
                dpi: keychronActiveDpi,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync,
                angleSnapping: acc.keychronM3Mini.angleSnapping,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  keychronM3Mini: { ...prev.accessories.keychronM3Mini, motionSync },
                },
              })
            )
          }
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField
          label="Angle Snapping"
          checked={acc.keychronM3Mini.angleSnapping}
          onChange={(angleSnapping) =>
            sendImmediate(
              "/api/accessories/keychron",
              {
                activeStage: acc.keychronM3Mini.activeStage,
                dpi: keychronActiveDpi,
                reportRateHz: acc.keychronM3Mini.reportRateHz,
                liftOffMm: acc.keychronM3Mini.liftOffMm,
                motionSync: acc.keychronM3Mini.motionSync,
                angleSnapping,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  keychronM3Mini: { ...prev.accessories.keychronM3Mini, angleSnapping },
                },
              })
            )
          }
        />
      </PanelSectionRow>
    </PanelSection>
  );
}
