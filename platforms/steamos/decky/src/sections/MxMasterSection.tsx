import { PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import type { MxWheelMode } from "../../../../../ui/src/types";
import { formatBatterySubtitle } from "../format";
import type { SectionProps } from "./SectionProps";

/** MX Master: DPI and SmartShift. */
export function MxMasterSection({ state, sendImmediate, sendThrottled }: SectionProps) {
  const acc = state.accessories;

  return (
    <PanelSection title={acc.mxMaster.name}>
      <PanelSectionRow>
        <SliderField
          label="Pointer DPI"
          description={
            formatBatterySubtitle(
              acc.mxMaster.batteryPercent,
              acc.mxMaster.isCharging,
              acc.mxMaster.connection
            ) || undefined
          }
          value={acc.mxMaster.dpi}
          min={acc.mxMaster.minDpi}
          max={acc.mxMaster.maxDpi}
          step={acc.mxMaster.dpiStep || 50}
          showValue
          onChange={(dpi) =>
            sendThrottled(
              "mx-master-dpi",
              "/api/accessories/mx-master/dpi",
              { dpi },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  mxMaster: { ...prev.accessories.mxMaster, dpi },
                },
              })
            )
          }
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField
          label="Free-Spin Wheel"
          checked={acc.mxMaster.wheelMode === "freeSpin"}
          onChange={(freeSpin) => {
            const wheelMode: MxWheelMode = freeSpin ? "freeSpin" : "ratchet";
            sendImmediate(
              "/api/accessories/mx-master/smart-shift",
              {
                wheelMode,
                smartShiftEnabled: acc.mxMaster.smartShiftEnabled,
                threshold: acc.mxMaster.smartShiftThreshold,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  mxMaster: { ...prev.accessories.mxMaster, wheelMode },
                },
              })
            );
          }}
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField
          label="SmartShift Auto-Switch"
          checked={acc.mxMaster.smartShiftEnabled}
          onChange={(smartShiftEnabled) =>
            sendImmediate(
              "/api/accessories/mx-master/smart-shift",
              {
                wheelMode: acc.mxMaster.wheelMode,
                smartShiftEnabled,
                threshold: acc.mxMaster.smartShiftThreshold,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  mxMaster: { ...prev.accessories.mxMaster, smartShiftEnabled },
                },
              })
            )
          }
        />
      </PanelSectionRow>
    </PanelSection>
  );
}
