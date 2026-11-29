import { PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import { formatBatterySubtitle } from "../format";
import type { SectionProps } from "./SectionProps";

/** MX keyboard: backlight and function keys. */
export function MxKeyboardSection({ state, sendImmediate, sendThrottled }: SectionProps) {
  const acc = state.accessories;

  return (
    <PanelSection title={acc.mxKeyboard.name}>
      {/* Hidden until the keyboard reports a backlight, as in the Mac and desktop apps. */}
      {acc.mxKeyboard.backlightAvailable && (
        <>
          <PanelSectionRow>
            <ToggleField
              label="Backlight"
              description={
                formatBatterySubtitle(
                  acc.mxKeyboard.batteryPercent,
                  acc.mxKeyboard.isCharging,
                  acc.mxKeyboard.connection
                ) || undefined
              }
              checked={acc.mxKeyboard.backlightEnabled}
              onChange={(enabled) =>
                sendImmediate(
                  "/api/accessories/mx-keyboard/backlight",
                  {
                    enabled,
                    autoBrightness: acc.mxKeyboard.automaticBrightness,
                    batterySaving: acc.mxKeyboard.batterySaving,
                    level: acc.mxKeyboard.backlightLevel,
                    durationSeconds: acc.mxKeyboard.durationSeconds,
                    effect: acc.mxKeyboard.backlightEffect,
                  },
                  (prev) => ({
                    ...prev,
                    accessories: {
                      ...prev.accessories,
                      mxKeyboard: { ...prev.accessories.mxKeyboard, backlightEnabled: enabled },
                    },
                  })
                )
              }
            />
          </PanelSectionRow>
          <PanelSectionRow>
            <SliderField
              label="Backlight Level"
              value={acc.mxKeyboard.backlightLevel}
              min={0}
              max={7}
              step={1}
              showValue
              onChange={(level) =>
                sendThrottled(
                  "mx-kb-level",
                  "/api/accessories/mx-keyboard/backlight",
                  {
                    enabled: level > 0,
                    autoBrightness: false,
                    batterySaving: acc.mxKeyboard.batterySaving,
                    level,
                    durationSeconds: acc.mxKeyboard.durationSeconds,
                    effect: acc.mxKeyboard.backlightEffect,
                  },
                  (prev) => ({
                    ...prev,
                    accessories: {
                      ...prev.accessories,
                      mxKeyboard: {
                        ...prev.accessories.mxKeyboard,
                        backlightEnabled: level > 0,
                        automaticBrightness: false,
                        backlightLevel: level,
                      },
                    },
                  })
                )
              }
            />
          </PanelSectionRow>
        </>
      )}
      {!acc.mxKeyboard.backlightAvailable && acc.mxKeyboard.fnInversion === null && (
        <PanelSectionRow>
          <div>
            {formatBatterySubtitle(
              acc.mxKeyboard.batteryPercent,
              acc.mxKeyboard.isCharging,
              acc.mxKeyboard.connection
            ) || "Connected"}
          </div>
        </PanelSectionRow>
      )}
      {acc.mxKeyboard.fnInversion !== null && (
        <PanelSectionRow>
          <ToggleField
            label="Standard Fn Keys (F1–F12)"
            description={
              acc.mxKeyboard.backlightAvailable
                ? undefined
                : formatBatterySubtitle(
                    acc.mxKeyboard.batteryPercent,
                    acc.mxKeyboard.isCharging,
                    acc.mxKeyboard.connection
                  ) || undefined
            }
            checked={acc.mxKeyboard.fnInversion}
            onChange={(standardFn) =>
              sendImmediate(
                "/api/accessories/mx-keyboard/fn-inversion",
                { standardFn },
                (prev) => ({
                  ...prev,
                  accessories: {
                    ...prev.accessories,
                    mxKeyboard: { ...prev.accessories.mxKeyboard, fnInversion: standardFn },
                  },
                })
              )
            }
          />
        </PanelSectionRow>
      )}
    </PanelSection>
  );
}
