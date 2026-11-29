import type { RazerLighting, RazerMode, RgbEffect } from "./types";

// Labels, defaults and formatters shared by the desktop settings pages and the Steam Deck panel.

export const RGB_EFFECT_LABELS: Record<RgbEffect, string> = {
  off: "Off",
  fixed: "Fixed",
  breathing: "Breathing",
  colorCycle: "Color Cycle",
  colorWave: "Color Wave",
};

export const RAZER_MODE_LABELS: Record<RazerMode, string> = {
  off: "Off",
  staticColor: "Static",
  breathing: "Breathing",
  spectrum: "Spectrum Cycling",
  wave: "Wave",
};

/** Shown until the dock reports its own lighting. */
export const DEFAULT_RAZER_LIGHTING: RazerLighting = {
  mode: "spectrum",
  primary: { red: 0, green: 255, blue: 128 },
  secondary: { red: 0, green: 132, blue: 255 },
  breathing: "single",
  waveDirection: "leftToRight",
};

export function formatRateHz(hz: number): string {
  return hz >= 1000 ? `${hz / 1000} kHz` : `${hz} Hz`;
}
