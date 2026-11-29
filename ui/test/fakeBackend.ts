// Stands in for aeron-daemon behind `fetch`, so tests drive the real api.ts and snapshot store.
import { vi } from "vitest";
import type { AppSnapshot } from "../src/types";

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
function reduce(state: AppSnapshot, action: SentAction): AppSnapshot {
  const { type, ...fields } = action;
  const display = (patch: Partial<AppSnapshot["displays"][number]>) => ({
    ...state,
    displays: state.displays.map((d) => (d.id === fields.displayId ? { ...d, ...patch } : d)),
  });
  switch (type) {
    case "updatePreferences":
      return { ...state, preferences: fields as unknown as AppSnapshot["preferences"] };
    case "setCaffeine":
      return { ...state, caffeine: { ...state.caffeine, isActive: fields.active as boolean } };
    case "setGameMode":
      return { ...state, gameMode: { ...state.gameMode, policy: fields.policy as AppSnapshot["gameMode"]["policy"] } };
    case "setDisplayBrightness":
      return display({ brightness: fields.level as number });
    case "setDisplayVolume":
      return display({ volume: fields.level as number });
    case "setDisplayMuted":
      return display({ isMuted: fields.muted as boolean });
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
