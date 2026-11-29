import { aeronApi } from "../../../api";
import { useRun } from "../../../snapshotStore";
import type { MxWheelMode } from "../../../types";
import { DPIControlRow, LabeledRow, LevelSliderRow, MacSegmented, MacToggle, SettingsSection } from "../../SettingsPrimitives";
import { MX_MASTER_DPI_PRESETS } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** MX Master: DPI and SmartShift. */
export function MxMasterPage({ acc }: SettingsPageProps) {
  const run = useRun();
  const setSmartShift = (mode: MxWheelMode, enabled: boolean, threshold: number) =>
    run(aeronApi.setMxMasterSmartShift(mode, enabled, threshold));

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
            onChange={(mode) =>
              setSmartShift(
                mode,
                acc.mxMaster.smartShiftEnabled,
                acc.mxMaster.smartShiftThreshold
              )
            }
          />
        </LabeledRow>
        <LabeledRow title="SmartShift">
          <MacToggle
            checked={acc.mxMaster.smartShiftEnabled}
            onChange={(enabled) =>
              setSmartShift(
                acc.mxMaster.wheelMode,
                enabled,
                acc.mxMaster.smartShiftThreshold
              )
            }
          />
        </LabeledRow>
        {acc.mxMaster.smartShiftEnabled && acc.mxMaster.wheelMode === "ratchet" && (
          <LevelSliderRow
            title="SmartShift Sensitivity"
            value={acc.mxMaster.smartShiftThreshold}
            min={1}
            max={50}
            step={1}
            onChange={(v) =>
              setSmartShift(
                acc.mxMaster.wheelMode,
                acc.mxMaster.smartShiftEnabled,
                Math.round(v)
              )
            }
          />
        )}
      </SettingsSection>

    </>
  );
}
