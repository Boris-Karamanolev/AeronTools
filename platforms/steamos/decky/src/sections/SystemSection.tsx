import { DropdownItem, PanelSection, PanelSectionRow, ToggleField } from "@decky/ui";
import { GAME_MODE_OPTIONS } from "../format";
import type { SectionProps } from "./SectionProps";

/** Keep-awake, Game Mode and a line of live readings. */
export function SystemSection({ state, sendImmediate }: SectionProps) {
  const caffeine = state.caffeine;
  const gameMode = state.gameMode;
  const thermals = state.thermals;
  const wattage = state.wattage;
  const telemetryParts: string[] = [];
  if (thermals.cpuCelsius !== null) telemetryParts.push(`CPU ${Math.round(thermals.cpuCelsius)}°C`);
  if (thermals.gpuCelsius !== null) telemetryParts.push(`GPU ${Math.round(thermals.gpuCelsius)}°C`);
  if (thermals.fans.length > 0) {
    telemetryParts.push(`Fan ${thermals.fans[0].rpm} RPM`);
  }
  if (wattage.systemLoadWatts !== null) {
    telemetryParts.push(`${wattage.systemLoadWatts.toFixed(1)} W`);
  }
  if (wattage.batteryLevel !== null) {
    telemetryParts.push(
      wattage.isCharging ? `Bat ${wattage.batteryLevel}% ⚡` : `Bat ${wattage.batteryLevel}%`
    );
  }

  return (
    <PanelSection title="System">
      <PanelSectionRow>
        <ToggleField
          label="Caffeine (Keep Awake)"
          description={caffeine.isAutomatic ? "Auto-enabled" : undefined}
          checked={caffeine.isActive}
          onChange={(active) =>
            sendImmediate("/api/caffeine", { active, durationSeconds: null }, (prev) => ({
              ...prev,
              caffeine: { ...prev.caffeine, isActive: active },
            }))
          }
        />
      </PanelSectionRow>

      {gameMode.supported && (
        <PanelSectionRow>
          <DropdownItem
            label="Game Mode"
            description={
              gameMode.isActive
                ? `Active · ${gameMode.backendName}`
                : gameMode.backendName
            }
            rgOptions={GAME_MODE_OPTIONS}
            selectedOption={gameMode.policy}
            onChange={(opt) =>
              sendImmediate("/api/game-mode", { policy: opt.data }, (prev) => ({
                ...prev,
                gameMode: { ...prev.gameMode, policy: opt.data },
              }))
            }
          />
        </PanelSectionRow>
      )}

      {telemetryParts.length > 0 && (
        <PanelSectionRow>
          <div style={{ fontSize: "12px", opacity: 0.85, lineHeight: 1.4 }}>
            {telemetryParts.join(" · ")}
          </div>
        </PanelSectionRow>
      )}
    </PanelSection>
  );
}
