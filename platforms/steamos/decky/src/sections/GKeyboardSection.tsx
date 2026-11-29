import { DropdownItem, PanelSection, PanelSectionRow, SliderField } from "@decky/ui";
import {
  gKeyboardLightingFields,
  readGKeyboardLighting,
  type GKeyboardLighting,
} from "../../../../../ui/src/compositeSettings";
import type { RgbEffect } from "../../../../../ui/src/types";
import { RGB_EFFECT_LABELS, formatBatterySubtitle } from "../format";
import type { SectionProps } from "./SectionProps";

const LIGHTING_PATH = "/api/accessories/g-keyboard/lighting";

/** Logitech G515 TKL: brightness and lighting effect. */
export function GKeyboardSection({ state, compose, sendImmediate, sendThrottled }: SectionProps) {
  const acc = state.accessories;
  // Brightness and effect go to the keyboard in one write, so each change sends both, merged
  // with the changes still on their way.
  const lightingBody = (patch: Partial<GKeyboardLighting>) =>
    gKeyboardLightingFields(compose(LIGHTING_PATH, readGKeyboardLighting, patch));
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
              LIGHTING_PATH,
              lightingBody({ brightness }),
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
              LIGHTING_PATH,
              lightingBody({ effect: opt.data }),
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
