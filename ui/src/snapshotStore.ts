import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { aeronApi } from "./api";
import type { AppSnapshot } from "./types";

const POLL_MS = 3000;

/**
 * Sees a backend call through: the snapshot it answers with becomes the app's state, and a
 * failure is logged and leaves the state as it was. The promise it returns never rejects, and
 * settles once the answer has been applied.
 */
export type Run = (call: Promise<AppSnapshot | void>) => Promise<void>;

const RunContext = createContext<Run | null>(null);

export const RunProvider = RunContext.Provider;

/** For a component that changes something: `run(aeronApi.setX(...))`. */
export function useRun(): Run {
  const run = useContext(RunContext);
  if (!run) throw new Error("useRun needs a RunProvider above it");
  return run;
}

/** The backend's state, polled while the window is visible, and the `run` that changes it. */
export function useSnapshotStore() {
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Counts every start and end of a `run` call.
  const callEdges = useRef(0);

  const reload = useCallback(async () => {
    const edgesAtStart = callEdges.current;
    try {
      const data = await aeronApi.getSnapshot();
      // Guard: a poll that overlapped a call may have read the state from before it, so it is dropped.
      if (callEdges.current === edgesAtStart) setSnapshot(data);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  const run = useCallback<Run>((call) => {
    callEdges.current += 1;
    return call
      .then((next) => {
        if (next) setSnapshot(next);
      })
      .catch((err) => console.error("AeronTools backend call failed:", err))
      .finally(() => {
        callEdges.current += 1;
      });
  }, []);

  useEffect(() => {
    void reload();
    const interval = window.setInterval(() => {
      if (document.visibilityState === "visible") {
        void reload();
      }
    }, POLL_MS);
    return () => window.clearInterval(interval);
  }, [reload]);

  return { snapshot, error, reload, run };
}
