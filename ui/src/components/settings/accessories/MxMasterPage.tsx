import { aeronApi } from "../../../api";
import { SMART_SHIFT_KEY, readSmartShift, type SmartShift } from "../../../compositeSettings";
import { useRun, useWrite } from "../../../snapshotStore";
import type { MxWheelMode } from "../../../types";
import { DPIControlRow, LabeledRow, LevelSliderRow, MacSegmented, MacToggle, SettingsSection } from "../../SettingsPrimitives";
import { MX_MASTER_DPI_PRESETS } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** MX Master: DPI and SmartShift. */
export function MxMasterPage({ acc }: SettingsPageProps) {
  const run = useRun();
  const write = useWrite();
  // The wheel mode, SmartShift and its sensitivity go to the mouse in one write.
  const setSmartShift = (patch: Partial<SmartShift>) =>
    write(SMART_SHIFT_KEY, readSmartShift, patch, aeronApi.setMxMasterSmartShift);

  return (
    <>
      <SettingsSection
        title="Performance"
        footer="SmartShift switches the MagSpeed wheel to free-spin automatically when you flick it."
      >
        <DPIControlRow
          dpi={acc.mxMaster.dpi}
          presets={MX_MASTER_DPI_PRESETS}
          min={acc.mxMaster.minDpi}
          max={acc.mxMaster.maxDpi}
          onCommit={(dpi) => void run(aeronApi.setMxMasterDpi(dpi))}
        />
        <LabeledRow title="Wheel Mode">
          <MacSegmented<MxWheelMode>
            value={acc.mxMaster.wheelMode}
            options={[
              { value: "ratchet", label: "Ratchet" },
              { value: "freeSpin", label: "Free-Spin" },
            ]}
            onChange={(wheelMode) => void setSmartShift({ wheelMode })}
          />
        </LabeledRow>
        <LabeledRow title="SmartShift">
          <MacToggle
            checked={acc.mxMaster.smartShiftEnabled}
            onChange={(smartShiftEnabled) => void setSmartShift({ smartShiftEnabled })}
          />
        </LabeledRow>
        {acc.mxMaster.smartShiftEnabled && acc.mxMaster.wheelMode === "ratchet" && (
          <LevelSliderRow
            title="SmartShift Sensitivity"
            value={acc.mxMaster.smartShiftThreshold}
            min={1}
            max={50}
            step={1}
            onChange={(v) => setSmartShift({ threshold: Math.round(v) })}
          />
        )}
      </SettingsSection>

    </>
  );
}
