import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { aeronApi } from "./api";
import { createPendingPatches } from "./pendingPatches";
import type { AppSnapshot } from "./types";

const POLL_MS = 3000;
/** This many polls failing in a row means the backend is gone, not busy. */
const OFFLINE_AFTER_FAILED_POLLS = 2;

/**
 * Sees a backend call through: the snapshot it answers with becomes the app's state, and a
 * failure is logged, kept as `lastError` for the banner, and leaves the state as it was. The
 * promise it returns never rejects, and settles once the answer has been applied.
 */
export type Run = (call: Promise<AppSnapshot | void>) => Promise<void>;

/**
 * Changes some fields of a setting the device takes as one write (see pendingPatches.ts).
 * `read` picks the setting's whole value out of a snapshot, `patch` is what the user changed,
 * and `send` writes the merged value. Settles like `run`.
 */
export type Write = <T extends object>(
  key: string,
  read: (snapshot: AppSnapshot) => T,
  patch: NoInfer<Partial<T>>,
  send: (value: T) => Promise<AppSnapshot>
) => Promise<void>;

/** What the banner shows: a write the backend refused, or a backend that stopped answering. */
export interface StoreNotice {
  kind: "writeFailed" | "offline";
  message: string;
}

export interface StoreActions {
  run: Run;
  write: Write;
}

const StoreContext = createContext<StoreActions | null>(null);

export const StoreProvider = StoreContext.Provider;

function useStoreActions(): StoreActions {
  const store = useContext(StoreContext);
  if (!store) throw new Error("useRun and useWrite need a StoreProvider above them");
  return store;
}

/** For a component that changes something: `run(aeronApi.setX(...))`. */
export function useRun(): Run {
  return useStoreActions().run;
}

/** For a component that changes one field of a setting sent whole. */
export function useWrite(): Write {
  return useStoreActions().write;
}

const messageOf = (err: unknown) => (err instanceof Error ? err.message : String(err));

/** The backend's state, polled while the window is visible, and the calls that change it. */
export function useSnapshotStore() {
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The newest write the backend refused, until it is dismissed or a later write goes through. */
  const [lastError, setLastError] = useState<string | null>(null);
  /** Polling keeps failing, so the snapshot on screen is the last one that arrived. */
  const [offline, setOffline] = useState(false);
  const [offlineDismissed, setOfflineDismissed] = useState(false);
  // Counts every start and end of a `run` call.
  const callEdges = useRef(0);
  const failedPolls = useRef(0);
  // The newest snapshot applied, readable before React has rendered it.
  const newest = useRef<AppSnapshot | null>(null);
  const patches = useRef(createPendingPatches()).current;

  const apply = useCallback((next: AppSnapshot) => {
    newest.current = next;
    setSnapshot(next);
  }, []);

  const reachable = useCallback(() => {
    failedPolls.current = 0;
    setOffline(false);
    setOfflineDismissed(false);
    setError(null);
  }, []);

  const reload = useCallback(async () => {
    const edgesAtStart = callEdges.current;
    try {
      const data = await aeronApi.getSnapshot();
      // Guard: a poll that overlapped a call may have read the state from before it, so it is dropped.
      if (callEdges.current === edgesAtStart) apply(data);
      reachable();
    } catch (err) {
      setError(messageOf(err));
      failedPolls.current += 1;
      if (failedPolls.current >= OFFLINE_AFTER_FAILED_POLLS) setOffline(true);
    }
  }, [apply, reachable]);

  const settleCall = useCallback(
    (call: Promise<AppSnapshot | void>, settle?: () => void) => {
      callEdges.current += 1;
      return call
        .then((next) => {
          if (next) {
            // The answer is applied before the write's patch is forgotten, so the next write is
            // never built on a state that lacks both.
            apply(next);
            reachable();
            setLastError(null);
          }
          settle?.();
        })
        .catch((err) => {
          settle?.();
          console.error("AeronTools backend call failed:", err);
          setLastError(messageOf(err));
        })
        .finally(() => {
          callEdges.current += 1;
        });
    },
    [apply, reachable]
  );

  const run = useCallback<Run>((call) => settleCall(call), [settleCall]);

  const write = useCallback<Write>(
    (key, read, patch, send) => {
      if (!newest.current) return Promise.resolve();
      const reported = read(newest.current);
      // This state is only ever what the backend reported, so a change it shows has landed.
      patches.reconcile(key, reported);
      const { value, settle } = patches.compose(key, reported, patch);
      return settleCall(send(value), settle);
    },
    [patches, settleCall]
  );

  useEffect(() => {
    void reload();
    const interval = window.setInterval(() => {
      if (document.visibilityState === "visible") {
        void reload();
      }
    }, POLL_MS);
    return () => window.clearInterval(interval);
  }, [reload]);

  const notice = useMemo<StoreNotice | null>(() => {
    if (lastError !== null) return { kind: "writeFailed", message: lastError };
    if (offline && !offlineDismissed && snapshot !== null) {
      return { kind: "offline", message: error ?? "The backend stopped answering." };
    }
    return null;
  }, [lastError, offline, offlineDismissed, snapshot, error]);

  const dismissNotice = useCallback(() => {
    setLastError(null);
    setOfflineDismissed(true);
  }, []);

  const actions = useMemo<StoreActions>(() => ({ run, write }), [run, write]);

  return { snapshot, error, lastError, offline, notice, dismissNotice, reload, run, write, actions };
}
