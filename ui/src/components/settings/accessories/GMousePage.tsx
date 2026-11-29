import { aeronApi } from "../../../api";
import { G_TRIGGERS_KEY, readGTriggers } from "../../../compositeSettings";
import { useRun, useWrite } from "../../../snapshotStore";
import type { TriggerSettings } from "../../../types";
import { DPIControlRow, LabeledRow, LevelSliderRow, MacSelect, SettingsSection } from "../../SettingsPrimitives";
import { GAMING_MOUSE_DPI_PRESETS, formatRateHz } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** Logitech G mouse: DPI, report rate and triggers. */
export function GMousePage({ snapshot, acc }: SettingsPageProps) {
  const run = useRun();
  const write = useWrite();
  const gTriggers = readGTriggers(snapshot);

  // The three trigger settings go to the mouse in one write.
  const setTriggers = (patch: Partial<TriggerSettings>) =>
    write(G_TRIGGERS_KEY, readGTriggers, patch, aeronApi.setLogitechGTriggers);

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
          onChange={(v) => setTriggers({ actuation: Math.round(v) })}
        />
        <LevelSliderRow
          title="Rapid Trigger"
          value={gTriggers.rapidTrigger}
          min={0}
          max={5}
          step={1}
          lowestLabel="Off"
          onChange={(v) => setTriggers({ rapidTrigger: Math.round(v) })}
        />
        <LevelSliderRow
          title="Haptic Feedback"
          value={gTriggers.haptics}
          min={0}
          max={5}
          step={1}
          lowestLabel="Off"
          onChange={(v) => setTriggers({ haptics: Math.round(v) })}
        />
      </SettingsSection>

    </>
  );
}
