import { aeronApi } from "../../../api";
import { useRun } from "../../../snapshotStore";
import type { RgbEffect, RgbLighting } from "../../../types";
import { ColorPickerRow, LabeledRow, LevelSliderRow, MacSelect, SettingsSection, StatusDot } from "../../SettingsPrimitives";
import { RGB_EFFECT_LABELS, rgbToHex, hexToRgb, rgbEffectUsesColor, rgbEffectUsesSpeed } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** Logitech G515 TKL: lighting and keyboard Game Mode. */
export function GKeyboardPage({ acc }: SettingsPageProps) {
  const run = useRun();
  const setLighting = (brightness: number, lighting: RgbLighting) =>
    run(aeronApi.setGKeyboardLighting(brightness, lighting));

  return (
    <>
      <SettingsSection
        title="Lighting"
        footer="Quit G HUB so it doesn't overwrite onboard effects."
      >
        <LabeledRow title="Effect">
          <MacSelect<RgbEffect>
            value={acc.logitechGKeyboard.lighting.effect}
            options={acc.logitechGKeyboard.supportedEffects.map((e) => ({
              value: e,
              label: RGB_EFFECT_LABELS[e] ?? e,
            }))}
            onChange={(effect) =>
              setLighting(acc.logitechGKeyboard.brightness, {
                ...acc.logitechGKeyboard.lighting,
                effect,
              })
            }
          />
        </LabeledRow>

        {rgbEffectUsesColor(acc.logitechGKeyboard.lighting.effect) && (
          <ColorPickerRow
            title="Color"
            hex={rgbToHex(
              acc.logitechGKeyboard.lighting.color.red,
              acc.logitechGKeyboard.lighting.color.green,
              acc.logitechGKeyboard.lighting.color.blue
            )}
            onChange={(hex) =>
              setLighting(acc.logitechGKeyboard.brightness, {
                ...acc.logitechGKeyboard.lighting,
                color: hexToRgb(hex),
              })
            }
          />
        )}

        {rgbEffectUsesSpeed(acc.logitechGKeyboard.lighting.effect) && (
          <LevelSliderRow
            title="Speed"
            value={acc.logitechGKeyboard.lighting.speed}
            min={1}
            max={10}
            step={1}
            onChange={(speed) =>
              setLighting(acc.logitechGKeyboard.brightness, {
                ...acc.logitechGKeyboard.lighting,
                speed: Math.round(speed),
              })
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
            setLighting(Math.round(b), acc.logitechGKeyboard.lighting)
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
