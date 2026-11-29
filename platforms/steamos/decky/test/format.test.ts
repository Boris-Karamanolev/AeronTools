import { describe, expect, it } from "vitest";
import type { RazerMode, RgbEffect } from "../../../../ui/src/types";
import {
  DEFAULT_RAZER_LIGHTING,
  GAME_MODE_OPTIONS,
  RAZER_MODE_LABELS,
  RGB_EFFECT_LABELS,
  formatBatterySubtitle,
  formatRateHz,
} from "../src/format";

describe("labels", () => {
  it("offers the three Game Mode policies in order", () => {
    expect(GAME_MODE_OPTIONS).toEqual([
      { data: "automatic", label: "Automatic" },
      { data: "forcedOn", label: "Force On" },
      { data: "forcedOff", label: "Off" },
    ]);
  });

  it("labels every RGB effect", () => {
    const effects: RgbEffect[] = ["off", "fixed", "breathing", "colorCycle", "colorWave"];
    expect(Object.keys(RGB_EFFECT_LABELS).sort()).toEqual([...effects].sort());
    expect(RGB_EFFECT_LABELS.fixed).toBe("Fixed Color");
    expect(RGB_EFFECT_LABELS.colorWave).toBe("Color Wave");
  });

  it("labels every Razer mode", () => {
    const modes: RazerMode[] = ["off", "staticColor", "breathing", "spectrum", "wave"];
    expect(Object.keys(RAZER_MODE_LABELS).sort()).toEqual([...modes].sort());
    expect(RAZER_MODE_LABELS.staticColor).toBe("Static");
    expect(RAZER_MODE_LABELS.spectrum).toBe("Spectrum Cycle");
  });

  it("defaults the Razer dock to a valid spectrum lighting", () => {
    expect(DEFAULT_RAZER_LIGHTING.mode).toBe("spectrum");
    for (const color of [DEFAULT_RAZER_LIGHTING.primary, DEFAULT_RAZER_LIGHTING.secondary]) {
      for (const channel of [color.red, color.green, color.blue]) {
        expect(channel).toBeGreaterThanOrEqual(0);
        expect(channel).toBeLessThanOrEqual(255);
      }
    }
  });
});

describe("formatBatterySubtitle", () => {
  it("joins battery and connection", () => {
    expect(formatBatterySubtitle(82, false, "Bolt")).toBe("82% · Bolt");
  });

  it("marks charging", () => {
    expect(formatBatterySubtitle(64, true, "Bluetooth")).toBe("64% (Charging) · Bluetooth");
  });

  it("shows only what it knows", () => {
    expect(formatBatterySubtitle(null, false, "USB")).toBe("USB");
    expect(formatBatterySubtitle(40, false, null)).toBe("40%");
    expect(formatBatterySubtitle(null, true, null)).toBe("");
  });

  it("keeps a 0% battery", () => {
    expect(formatBatterySubtitle(0, false, null)).toBe("0%");
  });
});

describe("formatRateHz", () => {
  it.each([
    [125, "125 Hz"],
    [500, "500 Hz"],
    [999, "999 Hz"],
    [1000, "1 kHz"],
    [2000, "2 kHz"],
    [2500, "2.5 kHz"],
    [8000, "8 kHz"],
  ])("formats %i as %s", (hz, label) => {
    expect(formatRateHz(hz)).toBe(label);
  });
});
