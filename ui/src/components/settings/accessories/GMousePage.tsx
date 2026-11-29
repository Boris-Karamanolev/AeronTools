import { aeronApi } from "../../../api";
import { useRun } from "../../../snapshotStore";
import type { TriggerSettings } from "../../../types";
import { DPIControlRow, LabeledRow, LevelSliderRow, MacSelect, SettingsSection } from "../../SettingsPrimitives";
import { GAMING_MOUSE_DPI_PRESETS, formatRateHz } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** Logitech G mouse: DPI, report rate and triggers. */
export function GMousePage({ acc }: SettingsPageProps) {
  const run = useRun();
  const gTriggers: TriggerSettings = acc.logitechGMouse.triggers ?? {
    actuation: 5,
    rapidTrigger: 0,
    haptics: 2,
  };

  const setTriggers = (triggers: TriggerSettings) => run(aeronApi.setLogitechGTriggers(triggers));

  return (
    <>
      <SettingsSection
        title="Performance"
        footer="Higher report rates reduce latency and use more battery."
      >
        <DPIControlRow
          dpi={acc.logitechGMouse.dpi}
          presets={GAMING_MOUSE_DPI_PRESETS}
          min={acc.logitechGMouse.minDpi}
          max={acc.logitechGMouse.maxDpi}
          onCommit={(dpi) => void run(aeronApi.setLogitechGDpi(dpi))}
        />
        <LabeledRow title="Report Rate">
          <MacSelect<number>
            value={acc.logitechGMouse.reportRateHz}
            options={acc.logitechGMouse.supportedReportRates.map((hz) => ({
              value: hz,
              label: formatRateHz(hz),
            }))}
            onChange={(hz) => void run(aeronApi.setLogitechGReportRate(hz))}
          />
        </LabeledRow>
      </SettingsSection>

      <SettingsSection
        title="Triggers"
        footer="Applies to both primary buttons. Lower actuation triggers a click earlier in the press."
      >
        <LevelSliderRow
          title="Actuation Point"
          value={gTriggers.actuation}
          min={1}
          max={10}
          step={1}
          onChange={(v) =>
            setTriggers({ ...gTriggers, actuation: Math.round(v) })
          }
        />
        <LevelSliderRow
          title="Rapid Trigger"
          value={gTriggers.rapidTrigger}
          min={0}
          max={5}
          step={1}
          lowestLabel="Off"
          onChange={(v) =>
            setTriggers({ ...gTriggers, rapidTrigger: Math.round(v) })
          }
        />
        <LevelSliderRow
          title="Haptic Feedback"
          value={gTriggers.haptics}
          min={0}
          max={5}
          step={1}
          lowestLabel="Off"
          onChange={(v) =>
            setTriggers({ ...gTriggers, haptics: Math.round(v) })
          }
        />
      </SettingsSection>

    </>
  );
}
