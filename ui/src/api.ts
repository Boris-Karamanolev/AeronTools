import { invoke } from "@tauri-apps/api/core";
import type {
  AppPreferences,
  AppSnapshot,
  BacklightEffect,
  GameModePolicy,
  MxWheelMode,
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

/** A change for the engine, as the `Action` enum in core/daemon/src/action.rs decodes it. */
type Action = { type: string } & Record<string, unknown>;

/** The Tauri app and the daemon take the same action, so each change is spelled once. */
function send(action: Action): Promise<AppSnapshot> {
  return isTauriRuntime()
    ? invoke("apply_action", { action })
    : httpJson("/api/action", "POST", action);
}

const inFlight = new Map<string, Promise<AppSnapshot>>();
const queued = new Map<
  string,
  { run: () => Promise<AppSnapshot>; waiters: Array<[(s: AppSnapshot) => void, (e: unknown) => void]> }
>();

// Guard: one call in flight per setting, then only the newest value, so writes reach the device in order.
function latest(key: string, run: () => Promise<AppSnapshot>): Promise<AppSnapshot> {
  if (!inFlight.has(key)) {
    const call = run().finally(() => {
      inFlight.delete(key);
      const next = queued.get(key);
      if (next) {
        queued.delete(key);
        latest(key, next.run).then(
          (snapshot) => next.waiters.forEach(([resolve]) => resolve(snapshot)),
          (error) => next.waiters.forEach(([, reject]) => reject(error))
        );
      }
    });
    inFlight.set(key, call);
    return call;
  }
  return new Promise((resolve, reject) => {
    const next = queued.get(key) ?? { run, waiters: [] };
    next.run = run;
    next.waiters.push([resolve, reject]);
    queued.set(key, next);
  });
}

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

  setGameModePolicy(policy: GameModePolicy): Promise<AppSnapshot> {
    return send({ type: "setGameMode", policy });
  },

  toggleGameModeForced(): Promise<AppSnapshot> {
    return send({ type: "toggleGameModeForced" });
  },

  updatePreferences(prefs: AppPreferences): Promise<AppSnapshot> {
    return latest("preferences", () => send({ type: "updatePreferences", ...prefs }));
  },

  setMxMasterDpi(dpi: number): Promise<AppSnapshot> {
    return latest("mx-dpi", () => send({ type: "setMxMasterDpi", dpi }));
  },

  setMxMasterSmartShift(
    wheelMode: MxWheelMode,
    smartShiftEnabled: boolean,
    threshold: number
  ): Promise<AppSnapshot> {
    return latest("mx-smart-shift", () =>
      send({ type: "setMxMasterSmartShift", wheelMode, smartShiftEnabled, threshold })
    );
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

  setMxKeyboardBacklight(params: {
    enabled: boolean;
    autoBrightness: boolean;
    batterySaving: boolean;
    level: number;
    durationSeconds: number;
    effect: BacklightEffect;
  }): Promise<AppSnapshot> {
    return latest("mx-backlight", () => send({ type: "setMxKeyboardBacklight", ...params }));
  },

  setMxKeyboardFnInversion(standardFn: boolean): Promise<AppSnapshot> {
    return send({ type: "setMxKeyboardFnInversion", standardFn });
  },

  setGKeyboardLighting(brightness: number, lighting: RgbLighting): Promise<AppSnapshot> {
    return latest("g-lighting", () => send({ type: "setGKeyboardLighting", brightness, lighting }));
  },

  setKeychronSettings(params: {
    activeStage: number;
    dpi: number;
    reportRateHz: number;
    liftOffMm: number;
    motionSync: boolean;
    angleSnapping: boolean;
  }): Promise<AppSnapshot> {
    return latest("keychron", () => send({ type: "setKeychronSettings", ...params }));
  },

  setRazerDockLighting(
    brightness: number | null,
    lighting: RazerLighting | null
  ): Promise<AppSnapshot> {
    return latest("razer-lighting", () =>
      send({ type: "setRazerDockLighting", brightness, lighting })
    );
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
