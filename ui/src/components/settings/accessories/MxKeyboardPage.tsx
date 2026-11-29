import type { BacklightEffect } from "../../../types";
import { LabeledRow, LevelSliderRow, MacSelect, MacToggle, SettingsSection } from "../../SettingsPrimitives";
import { MX_BACKLIGHT_DURATIONS, BACKLIGHT_EFFECT_LABELS, formatDuration } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** MX keyboard: backlight and function keys. */
export function MxKeyboardPage({ acc, onMxKeyboardBacklight, onMxKeyboardFnInversion }: SettingsPageProps) {
  return (
    <>
      {/* Until the keyboard reports its backlight, the fields are placeholders. */}
      {acc.mxKeyboard.backlightAvailable && (
      <SettingsSection
        title="Backlight"
        footer="Battery saving turns the backlight off below 10% battery. The keyboard's own backlight keys still work."
      >
        <LabeledRow title="Backlight">
          <MacToggle
            checked={acc.mxKeyboard.backlightEnabled}
            onChange={(enabled) =>
              onMxKeyboardBacklight({
                enabled,
                autoBrightness: acc.mxKeyboard.automaticBrightness,
                batterySaving: acc.mxKeyboard.batterySaving,
                level: acc.mxKeyboard.backlightLevel,
                durationSeconds: acc.mxKeyboard.durationSeconds,
                effect: acc.mxKeyboard.backlightEffect,
              })
            }
          />
        </LabeledRow>

        {acc.mxKeyboard.supportedEffects.length > 1 && (
          <LabeledRow title="Effect" disabled={!acc.mxKeyboard.backlightEnabled}>
            <MacSelect<BacklightEffect>
              value={acc.mxKeyboard.backlightEffect}
              disabled={!acc.mxKeyboard.backlightEnabled}
              options={acc.mxKeyboard.supportedEffects.map((e) => ({
                value: e,
                label: BACKLIGHT_EFFECT_LABELS[e] ?? e,
              }))}
              onChange={(effect) =>
                onMxKeyboardBacklight({
                  enabled: acc.mxKeyboard.backlightEnabled,
                  autoBrightness: acc.mxKeyboard.automaticBrightness,
                  batterySaving: acc.mxKeyboard.batterySaving,
                  level: acc.mxKeyboard.backlightLevel,
                  durationSeconds: acc.mxKeyboard.durationSeconds,
                  effect,
                })
              }
            />
          </LabeledRow>
        )}

        <LabeledRow
          title="Automatic brightness"
          disabled={!acc.mxKeyboard.backlightEnabled}
        >
          <MacToggle
            checked={acc.mxKeyboard.automaticBrightness}
            disabled={!acc.mxKeyboard.backlightEnabled}
            onChange={(autoBrightness) =>
              onMxKeyboardBacklight({
                enabled: acc.mxKeyboard.backlightEnabled,
                autoBrightness,
                batterySaving: acc.mxKeyboard.batterySaving,
                level: acc.mxKeyboard.backlightLevel,
                durationSeconds: acc.mxKeyboard.durationSeconds,
                effect: acc.mxKeyboard.backlightEffect,
              })
            }
          />
        </LabeledRow>

        {!acc.mxKeyboard.automaticBrightness && (
          <LevelSliderRow
            title="Brightness"
            value={acc.mxKeyboard.backlightLevel}
            min={1}
            max={7}
            step={1}
            disabled={!acc.mxKeyboard.backlightEnabled}
            onChange={(level) =>
              onMxKeyboardBacklight({
                enabled: acc.mxKeyboard.backlightEnabled,
                autoBrightness: acc.mxKeyboard.automaticBrightness,
                batterySaving: acc.mxKeyboard.batterySaving,
                level: Math.round(level),
                durationSeconds: acc.mxKeyboard.durationSeconds,
                effect: acc.mxKeyboard.backlightEffect,
              })
            }
          />
        )}

        <LabeledRow title="Turn off after" disabled={!acc.mxKeyboard.backlightEnabled}>
          <MacSelect<number>
            value={acc.mxKeyboard.durationSeconds}
            disabled={!acc.mxKeyboard.backlightEnabled}
            options={(MX_BACKLIGHT_DURATIONS.includes(acc.mxKeyboard.durationSeconds)
              ? MX_BACKLIGHT_DURATIONS
              : [...MX_BACKLIGHT_DURATIONS, acc.mxKeyboard.durationSeconds].sort(
                  (a, b) => a - b
                )
            ).map((sec) => ({
              value: sec,
              label: formatDuration(sec),
            }))}
            onChange={(durationSeconds) =>
              onMxKeyboardBacklight({
                enabled: acc.mxKeyboard.backlightEnabled,
                autoBrightness: acc.mxKeyboard.automaticBrightness,
                batterySaving: acc.mxKeyboard.batterySaving,
                level: acc.mxKeyboard.backlightLevel,
                durationSeconds,
                effect: acc.mxKeyboard.backlightEffect,
              })
            }
          />
        </LabeledRow>

        <LabeledRow title="Battery saving" disabled={!acc.mxKeyboard.backlightEnabled}>
          <MacToggle
            checked={acc.mxKeyboard.batterySaving}
            disabled={!acc.mxKeyboard.backlightEnabled}
            onChange={(batterySaving) =>
              onMxKeyboardBacklight({
                enabled: acc.mxKeyboard.backlightEnabled,
                autoBrightness: acc.mxKeyboard.automaticBrightness,
                batterySaving,
                level: acc.mxKeyboard.backlightLevel,
                durationSeconds: acc.mxKeyboard.durationSeconds,
                effect: acc.mxKeyboard.backlightEffect,
              })
            }
          />
        </LabeledRow>
      </SettingsSection>
      )}

      <SettingsSection
        title="Keys"
        footer="When on, press Fn for the media functions printed on the keys."
      >
        <LabeledRow title="Use F1–F12 as standard function keys">
          <MacToggle
            checked={acc.mxKeyboard.fnInversion ?? false}
            onChange={onMxKeyboardFnInversion}
          />
        </LabeledRow>
      </SettingsSection>

    </>
  );
}
