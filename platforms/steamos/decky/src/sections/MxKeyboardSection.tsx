import { PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import { readMxBacklight } from "../../../../../ui/src/compositeSettings";
import { formatBatterySubtitle } from "../format";
import type { SectionProps } from "./SectionProps";

// The keyboard takes its backlight settings in one write, so every change sends the full set,
// merged with the changes still on their way.
const BACKLIGHT_PATH = "/api/accessories/mx-keyboard/backlight";

/** MX keyboard: backlight and function keys. */
export function MxKeyboardSection({ state, compose, sendImmediate, sendThrottled }: SectionProps) {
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
                  BACKLIGHT_PATH,
                  compose(BACKLIGHT_PATH, readMxBacklight, { enabled }),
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
                  BACKLIGHT_PATH,
                  compose(BACKLIGHT_PATH, readMxBacklight, {
                    enabled: level > 0,
                    autoBrightness: false,
                    level,
                  }),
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
