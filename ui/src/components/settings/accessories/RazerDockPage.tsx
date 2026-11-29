import type { BreathingStyle, RazerLighting, RazerMode, WaveDirection } from "../../../types";
import { DockPortsView } from "../../DockPortsView";
import { ChromaGlowBar, ColorPickerRow, LabeledRow, LevelSliderRow, MacSegmented, MacSelect, SettingsSection } from "../../SettingsPrimitives";
import { RAZER_MODE_LABELS, rgbToHex, hexToRgb } from "../format";
import type { SettingsPageProps } from "../pageProps";

/** Razer dock: ports, Chroma lighting and details. */
export function RazerDockPage({ acc, onRazerDockLighting }: SettingsPageProps) {
  const razerLighting: RazerLighting = acc.razerDock.lighting ?? {
    mode: "spectrum",
    primary: { red: 0, green: 255, blue: 128 },
    secondary: { red: 0, green: 132, blue: 255 },
    breathing: "single",
    waveDirection: "leftToRight",
  };
  const razerBrightnessPct = Math.round(((acc.razerDock.brightness ?? 255) / 255) * 100);

  return (
    <>
      <SettingsSection
        title="Ports"
        footer="Click a port to see what's plugged into it. Thunderbolt devices take the first free Thunderbolt port, since macOS doesn't tell which one they're in."
      >
        <div className="space-y-3 p-3.5">
          <DockPortsView layout={acc.razerDock.ports} hasEthernet />
          <ChromaGlowBar
            lighting={acc.razerDock.lighting ?? razerLighting}
            brightness={acc.razerDock.brightness ?? 255}
          />
        </div>
      </SettingsSection>

      <SettingsSection
        title="Lighting"
        footer="Saved on the dock, so it keeps its Chroma underglow without the app."
      >
        <LabeledRow title="Effect">
          <MacSelect<RazerMode>
            value={razerLighting.mode ?? "spectrum"}
            options={(
              ["off", "staticColor", "breathing", "spectrum", "wave"] as RazerMode[]
            ).map((m) => ({
              value: m,
              label: RAZER_MODE_LABELS[m],
            }))}
            onChange={(mode) =>
              onRazerDockLighting(null, { ...razerLighting, mode })
            }
          />
        </LabeledRow>

        {razerLighting.mode === "staticColor" && (
          <ColorPickerRow
            title="Color"
            hex={rgbToHex(
              razerLighting.primary.red,
              razerLighting.primary.green,
              razerLighting.primary.blue
            )}
            onChange={(hex) =>
              onRazerDockLighting(null, {
                ...razerLighting,
                primary: hexToRgb(hex),
              })
            }
          />
        )}

        {razerLighting.mode === "breathing" && (
          <>
            <LabeledRow title="Colors">
              <MacSegmented<BreathingStyle>
                value={razerLighting.breathing}
                options={[
                  { value: "single", label: "Single" },
                  { value: "dual", label: "Dual" },
                  { value: "random", label: "Random" },
                ]}
                onChange={(breathing) =>
                  onRazerDockLighting(null, { ...razerLighting, breathing })
                }
              />
            </LabeledRow>
            {razerLighting.breathing !== "random" && (
              <ColorPickerRow
                title={razerLighting.breathing === "dual" ? "First Color" : "Color"}
                hex={rgbToHex(
                  razerLighting.primary.red,
                  razerLighting.primary.green,
                  razerLighting.primary.blue
                )}
                onChange={(hex) =>
                  onRazerDockLighting(null, {
                    ...razerLighting,
                    primary: hexToRgb(hex),
                  })
                }
              />
            )}
            {razerLighting.breathing === "dual" && (
              <ColorPickerRow
                title="Second Color"
                hex={rgbToHex(
                  razerLighting.secondary.red,
                  razerLighting.secondary.green,
                  razerLighting.secondary.blue
                )}
                onChange={(hex) =>
                  onRazerDockLighting(null, {
                    ...razerLighting,
                    secondary: hexToRgb(hex),
                  })
                }
              />
            )}
          </>
        )}

        {razerLighting.mode === "wave" && (
          <LabeledRow title="Direction">
            <MacSegmented<WaveDirection>
              value={razerLighting.waveDirection}
              options={[
                { value: "leftToRight", label: "Left → Right" },
                { value: "rightToLeft", label: "Right → Left" },
              ]}
              onChange={(waveDirection) =>
                onRazerDockLighting(null, { ...razerLighting, waveDirection })
              }
            />
          </LabeledRow>
        )}

        {razerLighting.mode !== "off" && (
          <LevelSliderRow
            title="Brightness"
            value={razerBrightnessPct}
            min={0}
            max={100}
            step={1}
            lowestLabel="Off"
            format={(v) => `${Math.round(v)}%`}
            onChange={(pct) =>
              onRazerDockLighting(Math.round((pct / 100) * 255), null)
            }
          />
        )}
      </SettingsSection>

      {(acc.razerDock.serialNumber || acc.razerDock.firmware) && (
        <SettingsSection title="About">
          {acc.razerDock.serialNumber && (
            <LabeledRow title="Serial Number">
              <span className="font-mono-tabular text-[12px] text-white/70">
                {acc.razerDock.serialNumber}
              </span>
            </LabeledRow>
          )}
          {acc.razerDock.firmware && (
            <LabeledRow title="Lighting Firmware">
              <span className="font-mono-tabular text-[12px] text-white/70">
                {acc.razerDock.firmware}
              </span>
            </LabeledRow>
          )}
        </SettingsSection>
      )}
    </>
  );
}
