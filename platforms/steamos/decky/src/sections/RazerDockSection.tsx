import { DropdownItem, PanelSection, PanelSectionRow, SliderField } from "@decky/ui";
import type { RazerLighting, RazerMode } from "../../../../../ui/src/types";
import { RAZER_MODE_LABELS, DEFAULT_RAZER_LIGHTING } from "../format";
import { DockPortsSummary } from "../DockPortsSummary";
import type { SectionProps } from "./SectionProps";

/** Razer dock: ports and Chroma lighting. */
export function RazerDockSection({ state, sendImmediate, sendThrottled }: SectionProps) {
  const acc = state.accessories;
  const razerLighting = acc.razerDock.lighting ?? DEFAULT_RAZER_LIGHTING;
  const razerBrightnessPct = Math.round(((acc.razerDock.brightness ?? 255) / 255) * 100);

  return (
    <PanelSection title={acc.razerDock.name}>
      <PanelSectionRow>
        <DropdownItem
          label="Chroma Effect"
          rgOptions={(
            ["off", "staticColor", "breathing", "spectrum", "wave"] as RazerMode[]
          ).map((m) => ({
            data: m,
            label: RAZER_MODE_LABELS[m],
          }))}
          selectedOption={razerLighting.mode ?? "spectrum"}
          onChange={(opt) => {
            const nextLighting: RazerLighting = { ...razerLighting, mode: opt.data };
            sendImmediate(
              "/api/accessories/razer-dock",
              { brightness: null, lighting: nextLighting },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  razerDock: { ...prev.accessories.razerDock, lighting: nextLighting },
                },
              })
            );
          }}
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <SliderField
          label="Underglow Brightness"
          value={razerBrightnessPct}
          min={0}
          max={100}
          step={5}
          showValue
          valueSuffix="%"
          onChange={(pct) => {
            const raw = Math.round((pct / 100) * 255);
            sendThrottled(
              "razer-dock-br",
              "/api/accessories/razer-dock",
              { brightness: raw, lighting: null },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  razerDock: { ...prev.accessories.razerDock, brightness: raw },
                },
              })
            );
          }}
        />
      </PanelSectionRow>
      <DockPortsSummary layout={acc.razerDock.ports} hasEthernet />
    </PanelSection>
  );
}
