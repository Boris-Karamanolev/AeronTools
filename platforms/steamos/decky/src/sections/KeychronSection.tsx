import { DropdownItem, PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import type { KeychronM3MiniState } from "../../../../../ui/src/types";
import { formatBatterySubtitle, formatRateHz } from "../format";
import type { Patch } from "../useDaemonState";
import type { SectionProps } from "./SectionProps";

const KEYCHRON_PATH = "/api/accessories/keychron";

/** The settings sent as they are; DPI is sent for the active stage. */
type KeychronSettings = Pick<
  KeychronM3MiniState,
  "activeStage" | "reportRateHz" | "liftOffMm" | "motionSync" | "angleSnapping"
>;

const patchMouse =
  (changes: Partial<KeychronM3MiniState>): Patch =>
  (prev) => ({
    ...prev,
    accessories: {
      ...prev.accessories,
      keychronM3Mini: { ...prev.accessories.keychronM3Mini, ...changes },
    },
  });

/** Keychron M3 Mini 4K: DPI stage, report rate and sensor. */
export function KeychronSection({ state, sendImmediate, sendThrottled }: SectionProps) {
  const mouse = state.accessories.keychronM3Mini;
  const keychronActiveDpi = mouse.stageDpis[mouse.activeStage] ?? 1600;

  // The mouse takes all of its settings in one write, so every change sends the full set.
  const settings = (patch: Partial<KeychronSettings>, dpi?: number) => {
    const next = { ...mouse, ...patch };
    return {
      activeStage: next.activeStage,
      dpi: dpi ?? mouse.stageDpis[next.activeStage] ?? 1600,
      reportRateHz: next.reportRateHz,
      liftOffMm: next.liftOffMm,
      motionSync: next.motionSync,
      angleSnapping: next.angleSnapping,
    };
  };
  const update = (patch: Partial<KeychronSettings>) =>
    sendImmediate(KEYCHRON_PATH, settings(patch), patchMouse(patch));

  return (
    <PanelSection title={mouse.name}>
      <PanelSectionRow>
        <DropdownItem
          label="DPI Stage"
          description={
            formatBatterySubtitle(mouse.batteryPercent, mouse.isCharging, mouse.connection) ||
            undefined
          }
          rgOptions={mouse.stageDpis.map((dpi, idx) => ({
            data: idx,
            label: `Stage ${idx + 1} (${dpi} DPI)`,
          }))}
          selectedOption={mouse.activeStage}
          onChange={(opt) => update({ activeStage: opt.data })}
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <SliderField
          label={`Stage ${mouse.activeStage + 1} DPI`}
          value={keychronActiveDpi}
          min={100}
          max={26000}
          step={100}
          showValue
          onChange={(dpi) =>
            sendThrottled(
              "keychron-dpi",
              KEYCHRON_PATH,
              settings({}, dpi),
              (prev) => {
                const nextDpis = [...prev.accessories.keychronM3Mini.stageDpis];
                nextDpis[prev.accessories.keychronM3Mini.activeStage] = dpi;
                return patchMouse({ stageDpis: nextDpis })(prev);
              },
              // Each change is a write plus a save to the mouse's flash: send far fewer while dragging.
              400
            )
          }
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem
          label="Report Rate"
          rgOptions={[125, 250, 500, 1000, 2000, 4000]
            .filter((hz) => hz <= mouse.maxReportRateHz)
            .map((hz) => ({
              data: hz,
              label: formatRateHz(hz),
            }))}
          selectedOption={mouse.reportRateHz}
          onChange={(opt) => update({ reportRateHz: opt.data })}
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem
          label="Lift-Off Distance"
          rgOptions={[
            { data: 1, label: "1 mm" },
            { data: 2, label: "2 mm" },
          ]}
          selectedOption={mouse.liftOffMm}
          onChange={(opt) => update({ liftOffMm: opt.data })}
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField
          label="Motion Sync"
          checked={mouse.motionSync}
          onChange={(motionSync) => update({ motionSync })}
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <ToggleField
          label="Angle Snapping"
          checked={mouse.angleSnapping}
          onChange={(angleSnapping) => update({ angleSnapping })}
        />
      </PanelSectionRow>
    </PanelSection>
  );
}
