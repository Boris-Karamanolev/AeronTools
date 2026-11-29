// Stands in for aeron-daemon behind `fetch`, so tests drive the real api.ts and snapshot store.
import { vi } from "vitest";
import type { Action, AppSnapshot } from "../src/types";

export type SentAction = { type: string } & Record<string, unknown>;

/** A request the test answers by hand. */
export interface HeldRequest {
  /** The action a write carries; null for a state poll. */
  action: SentAction | null;
  /** Answers with this snapshot, or with the backend's state after the action. */
  reply: (snapshot?: AppSnapshot) => void;
  fail: (message?: string) => void;
}

/** What the engine does with the actions the tests send; any other leaves the state alone. */
function reduce(state: AppSnapshot, sent: SentAction): AppSnapshot {
  // The app can only send what `Action` allows, so the body is read back as one.
  const action = sent as Action;
  const display = (displayId: string, patch: Partial<AppSnapshot["displays"][number]>) => ({
    ...state,
    displays: state.displays.map((d) => (d.id === displayId ? { ...d, ...patch } : d)),
  });
  const accessory = <K extends keyof AppSnapshot["accessories"]>(
    key: K,
    patch: Partial<AppSnapshot["accessories"][K]>
  ) => ({
    ...state,
    accessories: { ...state.accessories, [key]: { ...state.accessories[key], ...patch } },
  });
  switch (action.type) {
    case "updatePreferences": {
      const { type: _type, ...preferences } = action;
      return { ...state, preferences };
    }
    case "setCaffeine":
      return { ...state, caffeine: { ...state.caffeine, isActive: action.active } };
    case "setDisplayBrightness":
      return display(action.displayId, { brightness: action.level });
    case "setDisplayVolume":
      return display(action.displayId, { volume: action.level });
    case "setDisplayMuted":
      return display(action.displayId, { isMuted: action.muted });
    case "setKeychronSettings":
      return accessory("keychronM3Mini", {
        activeStage: action.activeStage,
        reportRateHz: action.reportRateHz,
        liftOffMm: action.liftOffMm,
        motionSync: action.motionSync,
        angleSnapping: action.angleSnapping,
      });
    case "setMxKeyboardBacklight":
      return accessory("mxKeyboard", {
        backlightEnabled: action.enabled,
        automaticBrightness: action.autoBrightness,
        batterySaving: action.batterySaving,
        backlightLevel: action.level,
        durationSeconds: action.durationSeconds,
        backlightEffect: action.effect,
      });
    case "setMxMasterSmartShift":
      return accessory("mxMaster", {
        wheelMode: action.wheelMode,
        smartShiftEnabled: action.smartShiftEnabled,
        smartShiftThreshold: action.threshold,
      });
    default:
      return state;
  }
}

export function installFakeBackend(initial: AppSnapshot) {
  const backend = {
    /** The engine's state. A write changes it when it is answered, as the device would. */
    state: initial,
    /** Every action sent, in the order it reached the backend. */
    actions: [] as SentAction[],
    /** When true, requests wait in `held` for the test to answer them. */
    hold: false,
    held: [] as HeldRequest[],
    /** When set, the next write fails with this message. */
    failNext: null as string | null,
  };

  const ok = (snapshot: AppSnapshot) => ({ ok: true, status: 200, json: async () => snapshot, text: async () => "" });
  const refused = (message: string) => ({ ok: false, status: 500, json: async () => ({}), text: async () => message });

  vi.stubGlobal(
    "fetch",
    vi.fn((url: string, init?: { method?: string; body?: string }) => {
      const isWrite = init?.method === "POST";
      const action = isWrite ? (JSON.parse(init?.body ?? "{}") as SentAction) : null;
      if (isWrite && !url.endsWith("/api/action")) throw new Error(`unexpected POST to ${url}`);
      if (action) backend.actions.push(action);

      const answer = (snapshot?: AppSnapshot) => {
        if (action) backend.state = reduce(backend.state, action);
        return ok(snapshot ?? backend.state);
      };
      if (backend.hold) {
        return new Promise((resolve) => {
          backend.held.push({
            action,
            reply: (snapshot) => resolve(answer(snapshot)),
            fail: (message = "refused") => resolve(refused(message)),
          });
        });
      }
      if (action && backend.failNext !== null) {
        const message = backend.failNext;
        backend.failNext = null;
        return Promise.resolve(refused(message));
      }
      return Promise.resolve(answer());
    })
  );
  return backend;
}
