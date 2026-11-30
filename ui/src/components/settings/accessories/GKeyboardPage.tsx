import { aeronApi } from "../../../api";
import {
  G_LIGHTING_KEY,
  gKeyboardLightingFields,
  readGKeyboardLighting,
  type GKeyboardLighting,
} from "../../../compositeSettings";
import { useWrite } from "../../../snapshotStore";
import type { RgbEffect } from "../../../types";
import { ColorPickerRow, LabeledRow, LevelSliderRow, MacSelect, SettingsSection, StatusDot } from "../../SettingsPrimitives";
import { RGB_EFFECT_LABELS, rgbToHex, hexToRgb, rgbEffectUsesColor, rgbEffectUsesSpeed } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** Logitech G515 TKL: lighting and keyboard Game Mode. */
export function GKeyboardPage({ acc }: SettingsPageProps) {
  const write = useWrite();
  // Brightness, effect, color and speed go to the keyboard in one write.
  const setLighting = (patch: Partial<GKeyboardLighting>) =>
    write(G_LIGHTING_KEY, readGKeyboardLighting, patch, (value) => {
      const { brightness, lighting } = gKeyboardLightingFields(value);
      return aeronApi.setGKeyboardLighting(brightness, lighting);
    });

  // No effects: the keyboard's onboard profile keeps the lighting, and only brightness is the
  // app's to set.
  const offersEffects = acc.logitechGKeyboard.supportedEffects.length > 0;

  return (
    <>
      <SettingsSection
        title="Lighting"
        footer={
          offersEffects
            ? "Quit G HUB so it doesn't overwrite onboard effects."
            : "Lighting effects on this keyboard are controlled by its onboard profile."
        }
      >
        {offersEffects && (
          <LabeledRow title="Effect">
            <MacSelect<RgbEffect>
              value={acc.logitechGKeyboard.lighting.effect}
              options={acc.logitechGKeyboard.supportedEffects.map((e) => ({
                value: e,
                label: RGB_EFFECT_LABELS[e] ?? e,
              }))}
              onChange={(effect) =>
                setLighting({ effect })
              }
            />
          </LabeledRow>
        )}

        {offersEffects && rgbEffectUsesColor(acc.logitechGKeyboard.lighting.effect) && (
          <ColorPickerRow
            title="Color"
            hex={rgbToHex(
              acc.logitechGKeyboard.lighting.color.red,
              acc.logitechGKeyboard.lighting.color.green,
              acc.logitechGKeyboard.lighting.color.blue
            )}
            onChange={(hex) =>
              setLighting({ color: hexToRgb(hex) })
            }
          />
        )}

        {offersEffects && rgbEffectUsesSpeed(acc.logitechGKeyboard.lighting.effect) && (
          <LevelSliderRow
            title="Speed"
            value={acc.logitechGKeyboard.lighting.speed}
            min={1}
            max={10}
            step={1}
            onChange={(speed) =>
              setLighting({ speed: Math.round(speed) })
            }
          />
        )}

        <LevelSliderRow
          title="Brightness"
          value={acc.logitechGKeyboard.brightness}
          min={0}
          max={acc.logitechGKeyboard.maxBrightness}
          step={1}
          lowestLabel="Off"
          format={(v) => `${Math.round(v)}%`}
          onChange={(b) =>
            setLighting({ brightness: Math.round(b) })
          }
        />
      </SettingsSection>

      <SettingsSection
        title="Game Mode"
        footer="Switch game mode with the game mode key on the keyboard."
      >
        <LabeledRow title="Keyboard Game Mode">
          <div className="flex items-center gap-2">
            <StatusDot isActive={acc.logitechGKeyboard.gameModeOn} />
            <span className="text-[12px] text-white/80">
              {acc.logitechGKeyboard.gameModeOn ? "On" : "Off"}
            </span>
          </div>
        </LabeledRow>
      </SettingsSection>
    </>
  );
}
