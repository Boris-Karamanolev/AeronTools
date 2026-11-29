import { PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import { readSmartShift } from "../../../../../ui/src/compositeSettings";
import type { MxWheelMode } from "../../../../../ui/src/types";
import { formatBatterySubtitle } from "../format";
import type { SectionProps } from "./SectionProps";

// The wheel mode and SmartShift go to the mouse in one write.
const SMART_SHIFT_PATH = "/api/accessories/mx-master/smart-shift";

/** MX Master: DPI and SmartShift. */
export function MxMasterSection({ state, compose, sendImmediate, sendThrottled }: SectionProps) {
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
              SMART_SHIFT_PATH,
              compose(SMART_SHIFT_PATH, readSmartShift, { wheelMode }),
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
              SMART_SHIFT_PATH,
              compose(SMART_SHIFT_PATH, readSmartShift, { smartShiftEnabled }),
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
