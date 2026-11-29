import { invoke } from "@tauri-apps/api/core";
import { createLatestQueue } from "./latestQueue";
import type {
  Action,
  ActionFields,
  AppPreferences,
  AppSnapshot,
  RazerLighting,
  RgbLighting,
  TriggerSettings,
} from "./types";

const DAEMON_BASE = "http://127.0.0.1:47620";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function httpJson<T>(
  path: string,
  method: "GET" | "POST" = "GET",
  body?: unknown
): Promise<T> {
  const res = await fetch(`${DAEMON_BASE}${path}`, {
    method,
    headers: body !== undefined ? { "Content-Type": "application/json" } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  if (!res.ok) {
    throw new Error(`Daemon API error (${res.status}): ${await res.text()}`);
  }
  return (await res.json()) as T;
}

/** The Tauri app and the daemon take the same action, so each change is spelled once. */
function send(action: Action): Promise<AppSnapshot> {
  return isTauriRuntime()
    ? invoke("apply_action", { action })
    : httpJson("/api/action", "POST", action);
}

// Guard: one call in flight per setting, then only the newest value, so writes reach the device in order.
const latest = createLatestQueue<AppSnapshot>();

/** The Razer dock write still waiting its turn behind one in flight. */
let razerWaiting: ActionFields<"setRazerDockLighting"> | null = null;

export const aeronApi = {
  getSnapshot(): Promise<AppSnapshot> {
    return isTauriRuntime() ? invoke("get_snapshot") : httpJson("/api/state");
  },

  refreshAll(): Promise<AppSnapshot> {
    return send({ type: "refresh" });
  },

  setDisplayBrightness(displayId: string, level: number): Promise<AppSnapshot> {
    return latest(`brightness:${displayId}`, () =>
      send({ type: "setDisplayBrightness", displayId, level })
    );
  },

  setDisplayVolume(displayId: string, level: number): Promise<AppSnapshot> {
    return latest(`volume:${displayId}`, () => send({ type: "setDisplayVolume", displayId, level }));
  },

  setDisplayMuted(displayId: string, muted: boolean): Promise<AppSnapshot> {
    return send({ type: "setDisplayMuted", displayId, muted });
  },

  setDisplayInput(displayId: string, code: number): Promise<AppSnapshot> {
    return latest(`input:${displayId}`, () => send({ type: "setDisplayInput", displayId, code }));
  },

  setCaffeine(active: boolean, durationSeconds: number | null): Promise<AppSnapshot> {
    return send({ type: "setCaffeine", active, durationSeconds });
  },

  toggleCaffeine(): Promise<AppSnapshot> {
    return send({ type: "toggleCaffeine" });
  },

  updatePreferences(prefs: AppPreferences): Promise<AppSnapshot> {
    return latest("preferences", () => send({ type: "updatePreferences", ...prefs }));
  },

  setMxMasterDpi(dpi: number): Promise<AppSnapshot> {
    return latest("mx-dpi", () => send({ type: "setMxMasterDpi", dpi }));
  },

  setMxMasterSmartShift(settings: ActionFields<"setMxMasterSmartShift">): Promise<AppSnapshot> {
    return latest("mx-smart-shift", () => send({ type: "setMxMasterSmartShift", ...settings }));
  },

  setLogitechGDpi(dpi: number): Promise<AppSnapshot> {
    return latest("g-dpi", () => send({ type: "setLogitechGDpi", dpi }));
  },

  setLogitechGReportRate(hz: number): Promise<AppSnapshot> {
    return latest("g-rate", () => send({ type: "setLogitechGReportRate", hz }));
  },

  setLogitechGTriggers(triggers: TriggerSettings): Promise<AppSnapshot> {
    return latest("g-triggers", () => send({ type: "setLogitechGTriggers", ...triggers }));
  },

  setMxKeyboardBacklight(
    params: Required<ActionFields<"setMxKeyboardBacklight">>
  ): Promise<AppSnapshot> {
    return latest("mx-backlight", () => send({ type: "setMxKeyboardBacklight", ...params }));
  },

  setMxKeyboardFnInversion(standardFn: boolean): Promise<AppSnapshot> {
    return send({ type: "setMxKeyboardFnInversion", standardFn });
  },

  setGKeyboardLighting(brightness: number, lighting: RgbLighting): Promise<AppSnapshot> {
    return latest("g-lighting", () => send({ type: "setGKeyboardLighting", brightness, lighting }));
  },

  setKeychronSettings(params: ActionFields<"setKeychronSettings">): Promise<AppSnapshot> {
    return latest("keychron", () => send({ type: "setKeychronSettings", ...params }));
  },

  /** Null leaves that half as the dock has it. */
  setRazerDockLighting(
    brightness: number | null,
    lighting: RazerLighting | null
  ): Promise<AppSnapshot> {
    // A half waiting behind the write in flight rides along with the call that replaces it, so a
    // brightness isn't dropped by an effect change made right after it.
    const merged = {
      brightness: brightness ?? razerWaiting?.brightness ?? null,
      lighting: lighting ?? razerWaiting?.lighting ?? null,
    };
    razerWaiting = merged;
    return latest("razer-lighting", () => {
      if (razerWaiting === merged) razerWaiting = null;
      return send({ type: "setRazerDockLighting", ...merged });
    });
  },

  openSettings(tab?: string, accessory?: string): Promise<void> {
    if (isTauriRuntime()) {
      return invoke("open_settings", { tab: tab ?? null, accessory: accessory ?? null });
    }
    return Promise.resolve();
  },

  resizePopover(height: number): Promise<void> {
    if (isTauriRuntime()) {
      return invoke("resize_popover", { height });
    }
    return Promise.resolve();
  },

  quitApp(): Promise<void> {
    return isTauriRuntime() ? invoke("quit_app") : Promise.resolve();
  },
};
