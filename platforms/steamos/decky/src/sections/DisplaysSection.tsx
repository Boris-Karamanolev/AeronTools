import { DropdownItem, PanelSection, PanelSectionRow, SliderField, ToggleField } from "@decky/ui";
import type { SectionProps } from "./SectionProps";

/** External displays: brightness, volume, mute and input over DDC/CI. */
export function DisplaysSection({ state, sendImmediate, sendThrottled }: SectionProps) {

  return (
    <PanelSection title="External Displays">
      {state.displays.length === 0 ? (
        <PanelSectionRow>
          <div style={{ fontSize: "12px", opacity: 0.7 }}>
            No external DDC/CI monitors detected
          </div>
        </PanelSectionRow>
      ) : (
        state.displays.map((d) => (
          <div key={d.id}>
            <PanelSectionRow>
              <SliderField
                label={`${d.name} Brightness`}
                description={d.hasHardwareControl ? "DDC/CI Hardware" : "Software"}
                value={Math.round(d.brightness * 100)}
                min={0}
                max={100}
                step={5}
                showValue
                valueSuffix="%"
                onChange={(val) =>
                  sendThrottled(
                    `disp-br-${d.id}`,
                    `/api/displays/${encodeURIComponent(d.id)}/brightness`,
                    { level: val / 100 },
                    (prev) => ({
                      ...prev,
                      displays: prev.displays.map((item) =>
                        item.id === d.id ? { ...item, brightness: val / 100 } : item
                      ),
                    })
                  )
                }
              />
            </PanelSectionRow>
            <PanelSectionRow>
              <SliderField
                label={`${d.name} Volume`}
                value={Math.round(d.volume * 100)}
                min={0}
                max={100}
                step={5}
                showValue
                valueSuffix="%"
                onChange={(val) =>
                  sendThrottled(
                    `disp-vol-${d.id}`,
                    `/api/displays/${encodeURIComponent(d.id)}/volume`,
                    { level: val / 100 },
                    (prev) => ({
                      ...prev,
                      displays: prev.displays.map((item) =>
                        item.id === d.id ? { ...item, volume: val / 100 } : item
                      ),
                    })
                  )
                }
              />
            </PanelSectionRow>
            <PanelSectionRow>
              <ToggleField
                label={`${d.name} Mute`}
                checked={d.isMuted}
                onChange={(muted) =>
                  sendImmediate(
                    `/api/displays/${encodeURIComponent(d.id)}/mute`,
                    { muted },
                    (prev) => ({
                      ...prev,
                      displays: prev.displays.map((item) =>
                        item.id === d.id ? { ...item, isMuted: muted } : item
                      ),
                    })
                  )
                }
              />
            </PanelSectionRow>
            {d.inputSources.length > 0 && (
              <PanelSectionRow>
                <DropdownItem
                  label={`${d.name} Input`}
                  rgOptions={d.inputSources.map((src) => ({
                    data: src.code,
                    label: src.name,
                  }))}
                  selectedOption={d.currentInput ?? d.inputSources[0].code}
                  onChange={(opt) =>
                    sendImmediate(
                      `/api/displays/${encodeURIComponent(d.id)}/input`,
                      { code: opt.data },
                      (prev) => ({
                        ...prev,
                        displays: prev.displays.map((item) =>
                          item.id === d.id ? { ...item, currentInput: opt.data } : item
                        ),
                      })
                    )
                  }
                />
              </PanelSectionRow>
            )}
          </div>
        ))
      )}

    </PanelSection>
  );
}
