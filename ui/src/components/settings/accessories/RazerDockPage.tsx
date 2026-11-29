import { aeronApi } from "../../../api";
import { useRun, useWrite } from "../../../snapshotStore";
import type { AppSnapshot, BreathingStyle, RazerLighting, RazerMode, WaveDirection } from "../../../types";
import { DockPortsView } from "../../DockPortsView";
import { ChromaGlowBar, ColorPickerRow, LabeledRow, LevelSliderRow, MacSegmented, MacSelect, SettingsSection } from "../../SettingsPrimitives";
import { DEFAULT_RAZER_LIGHTING, RAZER_MODE_LABELS, rgbToHex, hexToRgb } from "../format";
import type { SettingsPageProps } from "../pageProps";

const readLighting = (snapshot: AppSnapshot): RazerLighting =>
  snapshot.accessories.razerDock.lighting ?? DEFAULT_RAZER_LIGHTING;

/** Razer dock: ports, Chroma lighting and details. */
export function RazerDockPage({ acc }: SettingsPageProps) {
  const run = useRun();
  const write = useWrite();
  // The effect and its colors go to the dock in one write; the brightness goes on its own.
  const setLighting = (patch: Partial<RazerLighting>) =>
    write("razer-lighting", readLighting, patch, (lighting) =>
      aeronApi.setRazerDockLighting(null, lighting)
    );
  const setBrightness = (brightness: number) =>
    run(aeronApi.setRazerDockLighting(brightness, null));
  const razerLighting = acc.razerDock.lighting ?? DEFAULT_RAZER_LIGHTING;
  const razerBrightnessPct = Math.round(((acc.razerDock.brightness ?? 255) / 255) * 100);

  return (
    <>
      <SettingsSection
        title="Ports"
        footer="Click a port to see what's plugged into it. Thunderbolt devices take the first free Thunderbolt port, since the system doesn't tell which one they're in."
      >
        <div className="space-y-3 p-3.5">
          <DockPortsView layout={acc.razerDock.ports} hasEthernet />
          <ChromaGlowBar
            lighting={razerLighting}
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
              setLighting({ mode })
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
              setLighting({ primary: hexToRgb(hex) })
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
                  setLighting({ breathing })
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
                  setLighting({ primary: hexToRgb(hex) })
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
                  setLighting({ secondary: hexToRgb(hex) })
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
                setLighting({ waveDirection })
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
              setBrightness(Math.round((pct / 100) * 255))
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
