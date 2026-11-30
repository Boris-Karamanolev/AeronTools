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
  // No effects: the keyboard's onboard profile keeps the lighting, and only brightness is the
  // panel's to set.
  const gKeyboardEffects: RgbEffect[] = acc.logitechGKeyboard.supportedEffects;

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
      {gKeyboardEffects.length === 0 ? (
        <PanelSectionRow>
          <div style={{ fontSize: "12px", opacity: 0.85, lineHeight: 1.4 }}>
            Lighting effects on this keyboard are controlled by its onboard profile.
          </div>
        </PanelSectionRow>
      ) : (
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
      )}
    </PanelSection>
  );
}
