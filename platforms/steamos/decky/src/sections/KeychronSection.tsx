import { DropdownItem, PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import { readKeychron, type KeychronSettings } from "../../../../../ui/src/compositeSettings";
import type { KeychronM3MiniState } from "../../../../../ui/src/types";
import { formatBatterySubtitle, formatRateHz } from "../format";
import type { Patch } from "../useDaemonState";
import type { SectionProps } from "./SectionProps";

const KEYCHRON_PATH = "/api/accessories/keychron";

/** The settings the state names as the write does, so one change serves as both. */
type SensorSettings = Pick<KeychronSettings, "reportRateHz" | "liftOffMm" | "motionSync" | "angleSnapping">;

const patchMouse =
  (changes: Partial<KeychronM3MiniState>): Patch =>
  (prev) => ({
    ...prev,
    accessories: {
      ...prev.accessories,
      keychronM3Mini: { ...prev.accessories.keychronM3Mini, ...changes },
    },
  });

/** Keychron M3 Mini 4K: DPI, report rate and sensor. */
export function KeychronSection({ state, compose, sendImmediate, sendThrottled }: SectionProps) {
  const mouse = state.accessories.keychronM3Mini;

  // The mouse takes all of its settings in one write, so every change sends the full set, merged
  // with the changes still on their way.
  const settings = (patch: Partial<KeychronSettings>) => compose(KEYCHRON_PATH, readKeychron, patch);
  const update = (patch: Partial<SensorSettings>) =>
    sendImmediate(KEYCHRON_PATH, settings(patch), patchMouse(patch));

  return (
    <PanelSection title={mouse.name}>
      <PanelSectionRow>
        <SliderField
          label="DPI"
          description={
            formatBatterySubtitle(mouse.batteryPercent, mouse.isCharging, mouse.connection) ||
            undefined
          }
          value={mouse.dpi}
          min={100}
          max={26000}
          step={100}
          showValue
          onChange={(dpi) =>
            sendThrottled(
              "keychron-dpi",
              KEYCHRON_PATH,
              settings({ dpi }),
              patchMouse({ dpi }),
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
