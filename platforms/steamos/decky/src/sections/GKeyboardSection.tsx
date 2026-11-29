import { DropdownItem, PanelSection, PanelSectionRow, SliderField } from "@decky/ui";
import type { RgbEffect } from "../../../../../ui/src/types";
import { RGB_EFFECT_LABELS, formatBatterySubtitle } from "../format";
import type { SectionProps } from "./SectionProps";

/** Logitech G515 TKL: brightness and lighting effect. */
export function GKeyboardSection({ state, sendImmediate, sendThrottled }: SectionProps) {
  const acc = state.accessories;
  const gKeyboardEffects: RgbEffect[] =
    acc.logitechGKeyboard.supportedEffects.length > 0
      ? acc.logitechGKeyboard.supportedEffects
      : ["off", "fixed", "breathing", "colorCycle", "colorWave"];

  return (
    <PanelSection title={acc.logitechGKeyboard.name}>
      <PanelSectionRow>
        <SliderField
          label="Backlight Brightness"
          description={
            [
              formatBatterySubtitle(
                acc.logitechGKeyboard.batteryPercent,
                acc.logitechGKeyboard.isCharging,
                acc.logitechGKeyboard.connection
              ),
              acc.logitechGKeyboard.gameModeOn ? "Game Mode On" : "",
            ]
              .filter(Boolean)
              .join(" · ") || undefined
          }
          value={acc.logitechGKeyboard.brightness}
          min={0}
          max={acc.logitechGKeyboard.maxBrightness || 100}
          step={5}
          showValue
          valueSuffix="%"
          onChange={(brightness) =>
            sendThrottled(
              "g-kb-br",
              "/api/accessories/g-keyboard/lighting",
              {
                brightness,
                lighting: acc.logitechGKeyboard.lighting,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  logitechGKeyboard: {
                    ...prev.accessories.logitechGKeyboard,
                    brightness,
                  },
                },
              })
            )
          }
        />
      </PanelSectionRow>
      <PanelSectionRow>
        <DropdownItem
          label="RGB Effect"
          rgOptions={gKeyboardEffects.map((effect) => ({
            data: effect,
            label: RGB_EFFECT_LABELS[effect] ?? effect,
          }))}
          selectedOption={acc.logitechGKeyboard.lighting.effect}
          onChange={(opt) => {
            const lighting = { ...acc.logitechGKeyboard.lighting, effect: opt.data };
            sendImmediate(
              "/api/accessories/g-keyboard/lighting",
              {
                brightness: acc.logitechGKeyboard.brightness,
                lighting,
              },
              (prev) => ({
                ...prev,
                accessories: {
                  ...prev.accessories,
                  logitechGKeyboard: {
                    ...prev.accessories.logitechGKeyboard,
                    lighting,
                  },
                },
              })
            );
          }}
        />
      </PanelSectionRow>
    </PanelSection>
  );
}
