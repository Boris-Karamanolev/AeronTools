import type { BacklightEffect, RazerMode, RgbEffect } from "../../types";

// Labels, presets and formatters shared by the settings pages.

export const MX_MASTER_DPI_PRESETS = [800, 1200, 1600, 2400, 4000, 8000];
export const GAMING_MOUSE_DPI_PRESETS = [400, 800, 1600, 3200, 6400];
export const MX_BACKLIGHT_DURATIONS = [5, 10, 15, 30, 45, 60, 90, 120, 180, 300];

export const BACKLIGHT_EFFECT_LABELS: Record<BacklightEffect, string> = {
  staticLight: "Static",
  contrast: "Contrast",
  breathing: "Breathing",
  waves: "Waves",
  reaction: "Reaction",
  random: "Random",
};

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

export function rgbToHex(r: number, g: number, b: number): string {
  return `#${[r, g, b].map((c) => c.toString(16).padStart(2, "0")).join("")}`;
}

export function hexToRgb(hex: string): { red: number; green: number; blue: number } {
  const clean = hex.replace("#", "");
  return {
    red: parseInt(clean.slice(0, 2), 16) || 0,
    green: parseInt(clean.slice(2, 4), 16) || 0,
    blue: parseInt(clean.slice(4, 6), 16) || 0,
  };
}

export function formatRateHz(hz: number): string {
  return hz >= 1000 ? `${hz / 1000} kHz` : `${hz} Hz`;
}

export function formatDuration(sec: number): string {
  return sec < 60 ? `${sec} sec` : `${sec / 60} min`;
}

export function rgbEffectUsesColor(effect: RgbEffect): boolean {
  return effect === "fixed" || effect === "breathing";
}

export function rgbEffectUsesSpeed(effect: RgbEffect): boolean {
  return effect === "breathing" || effect === "colorCycle" || effect === "colorWave";
}
