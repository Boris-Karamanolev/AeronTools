import { DropdownItem, PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import { readGTriggers } from "../../../../../ui/src/compositeSettings";
import { formatBatterySubtitle, formatRateHz } from "../format";
import type { SectionProps } from "./SectionProps";

const TRIGGERS_PATH = "/api/accessories/logitech-g/triggers";

/** Logitech G mouse: DPI, report rate and rapid trigger. */
export function GMouseSection({ state, compose, sendImmediate, sendThrottled }: SectionProps) {
  const acc = state.accessories;

  return (
    <PanelSection title={acc.logitechGMouse.name}>
      <PanelSectionRow>
        <SliderField
          label="Pointer DPI"
          description={
            formatBatterySubtitle(
              acc.logitechGMouse.batteryPercent,
              acc.logitechGMouse.isCharging,
              acc.logitechGMouse.connection
            ) || undefined
          }
          value={acc.logitechGMouse.dpi}
          min={acc.logitechGMouse.minDpi}
          max={acc.logitechGMouse.maxDpi}
          step={50}
          showValue
          onChange={(dpi) =>
            sendThrottled(
              "logitech-g-dpi",
              "/api/accessories/logitech-g/dpi",
              { dpi },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  logitechGMouse: { ...prev.accessories.logitechGMouse, dpi },
                },
              })
            )
          }
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem
          label="Report Rate"
          rgOptions={(acc.logitechGMouse.supportedReportRates.length > 0
            ? acc.logitechGMouse.supportedReportRates
            : [125, 250, 500, 1000]
          ).map((hz) => ({
            data: hz,
            label: formatRateHz(hz),
          }))}
          selectedOption={acc.logitechGMouse.reportRateHz}
          onChange={(opt) =>
            sendImmediate(
              "/api/accessories/logitech-g/report-rate",
              { hz: opt.data },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  logitechGMouse: {
                    ...prev.accessories.logitechGMouse,
                    reportRateHz: opt.data,
                  },
                },
              })
            )
          }
        />
      </PanelSectionRow>
      {acc.logitechGMouse.triggers && (
        <PanelSectionRow>
          <ToggleField
            label="Rapid Trigger"
            checked={acc.logitechGMouse.triggers.rapidTrigger > 0}
            onChange={(enabled) => {
              const cur = acc.logitechGMouse.triggers!;
              // The mouse takes its three trigger settings in one write.
              const next = compose(TRIGGERS_PATH, readGTriggers, {
                rapidTrigger: enabled ? Math.max(cur.rapidTrigger, 1) : 0,
              });
              sendImmediate(TRIGGERS_PATH, next, (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  logitechGMouse: { ...prev.accessories.logitechGMouse, triggers: next },
                },
              }));
            }}
          />
        </PanelSectionRow>
      )}
    </PanelSection>
  );
}
