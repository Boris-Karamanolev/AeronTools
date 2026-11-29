import type { GameModePolicy, RazerLighting, RazerMode, RgbEffect } from "../../../../ui/src/types";

// Labels, defaults and formatters shared by the panel sections.

export const GAME_MODE_OPTIONS: Array<{ data: GameModePolicy; label: string }> = [
  { data: "automatic", label: "Automatic" },
  { data: "forcedOn", label: "Force On" },
  { data: "forcedOff", label: "Off" },
];

export const RGB_EFFECT_LABELS: Record<RgbEffect, string> = {
  off: "Off",
  fixed: "Fixed Color",
  breathing: "Breathing",
  colorCycle: "Color Cycle",
  colorWave: "Color Wave",
};

export const RAZER_MODE_LABELS: Record<RazerMode, string> = {
  off: "Off",
  staticColor: "Static",
  breathing: "Breathing",
  spectrum: "Spectrum Cycle",
  wave: "Wave",
};

export const DEFAULT_RAZER_LIGHTING: RazerLighting = {
  mode: "spectrum",
  primary: { red: 0, green: 255, blue: 128 },
  secondary: { red: 0, green: 140, blue: 255 },
  breathing: "single",
  waveDirection: "leftToRight",
};

export function formatBatterySubtitle(
  batteryPercent: number | null,
  isCharging: boolean,
  connection: string | null
): string {
  const parts: string[] = [];
  if (batteryPercent !== null) {
    parts.push(isCharging ? `${batteryPercent}% (Charging)` : `${batteryPercent}%`);
  }
  if (connection) {
    parts.push(connection);
  }
  return parts.join(" · ");
}

export function formatRateHz(hz: number): string {
  return hz >= 1000 ? `${hz / 1000} kHz` : `${hz} Hz`;
}
