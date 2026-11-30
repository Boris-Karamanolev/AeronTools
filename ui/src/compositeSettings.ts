// The settings a device takes as one write of several fields, each as it reads out of a snapshot.
// A frontend changes one field and sends the whole value, built by pendingPatches.ts. The key
// names the setting there; two frontends never share a store, so the keys only have to differ
// from each other.
import type { ActionFields, AppSnapshot, RgbColor, RgbEffect, TriggerSettings } from "./types";

/** The Razer dock's brightness and effect. A null half is left as the dock has it. */
export type RazerDockLighting = ActionFields<"setRazerDockLighting">;

export type KeychronSettings = ActionFields<"setKeychronSettings">;
export type MxBacklight = Required<ActionFields<"setMxKeyboardBacklight">>;
export type SmartShift = ActionFields<"setMxMasterSmartShift">;
/** The G keyboard's brightness and lighting side by side, so each field is patched on its own. */
export interface GKeyboardLighting {
  brightness: number;
  effect: RgbEffect;
  color: RgbColor;
  speed: number;
}

export const KEYCHRON_KEY = "keychron";
export const MX_BACKLIGHT_KEY = "mx-backlight";
export const SMART_SHIFT_KEY = "mx-smart-shift";
export const G_TRIGGERS_KEY = "g-triggers";
export const G_LIGHTING_KEY = "g-lighting";

/** The mouse's settings, with the DPI of its active stage. */
export function readKeychron(snapshot: AppSnapshot): KeychronSettings {
  const mouse = snapshot.accessories.keychronM3Mini;
  return {
    activeStage: mouse.activeStage,
    dpi: mouse.stageDpis[mouse.activeStage] ?? 1600,
    reportRateHz: mouse.reportRateHz,
    liftOffMm: mouse.liftOffMm,
    motionSync: mouse.motionSync,
    angleSnapping: mouse.angleSnapping,
  };
}

export function readMxBacklight(snapshot: AppSnapshot): MxBacklight {
  const keyboard = snapshot.accessories.mxKeyboard;
  return {
    enabled: keyboard.backlightEnabled,
    autoBrightness: keyboard.automaticBrightness,
    batterySaving: keyboard.batterySaving,
    level: keyboard.backlightLevel,
    durationSeconds: keyboard.durationSeconds,
    effect: keyboard.backlightEffect,
  };
}

export function readSmartShift(snapshot: AppSnapshot): SmartShift {
  const mouse = snapshot.accessories.mxMaster;
  return {
    wheelMode: mouse.wheelMode,
    smartShiftEnabled: mouse.smartShiftEnabled,
    threshold: mouse.smartShiftThreshold,
  };
}

/** The G mouse's triggers, or the mouse's defaults until it reports them. */
export function readGTriggers(snapshot: AppSnapshot): TriggerSettings {
  return snapshot.accessories.logitechGMouse.triggers ?? { actuation: 5, rapidTrigger: 0, haptics: 2 };
}

export function readGKeyboardLighting(snapshot: AppSnapshot): GKeyboardLighting {
  const keyboard = snapshot.accessories.logitechGKeyboard;
  return { brightness: keyboard.brightness, ...keyboard.lighting };
}

/** The lighting as the `setGKeyboardLighting` action carries it. */
export function gKeyboardLightingFields({
  brightness,
  ...lighting
}: GKeyboardLighting): ActionFields<"setGKeyboardLighting"> {
  return { brightness, lighting };
}

/**
 * A Razer dock write that changes nothing, for a change to be patched onto. It doesn't read the
 * snapshot: the half the user didn't touch is sent as null and not as the value on screen, which
 * for a dock that hasn't reported its lighting is only a default.
 */
export function razerLightingUnchanged(): RazerDockLighting {
  return { brightness: null, lighting: null };
}
