import { useCallback, useEffect, useRef, useState } from "react";
import type { AppSnapshot } from "../../../../ui/src/types";
import { getState, postAction } from "./api";

export type Patch = (prev: AppSnapshot) => AppSnapshot;
export type SendImmediate = (path: string, payload: Record<string, unknown>, optimisticPatch?: Patch) => void;
export type SendThrottled = (key: string, path: string, payload: Record<string, unknown>, optimisticPatch: Patch, delayMs?: number) => void;

/** The daemon's state, refreshed every 4 s while the panel is open, and the calls that change it.
 * Slider drags are throttled per control, and a refresh right after an interaction is dropped
 * so it can't undo the user's change. */
export function useDaemonState() {
  const [state, setState] = useState<AppSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);

  const lastInteractionRef = useRef<number>(0);
  const throttleTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  const latestPayloadsRef = useRef<
    Map<string, { path: string; payload: Record<string, unknown> }>
  >(new Map());

  const fetchState = useCallback((respectInteractionGuard = false) => {
    getState()
      .then((data) => {
        if (respectInteractionGuard && Date.now() - lastInteractionRef.current < 1200) {
          return;
        }
        setState(data);
        setError(null);
      })
      .catch(() => setError("Start aeron-daemon (systemctl --user start aeron-daemon)"));
  }, []);

  useEffect(() => {
    fetchState(false);
    const poll = setInterval(() => fetchState(true), 4000);
    return () => {
      clearInterval(poll);
      throttleTimersRef.current.forEach((t) => clearTimeout(t));
      throttleTimersRef.current.clear();
    };
  }, [fetchState]);

  const sendImmediate = useCallback(
    (
      path: string,
      payload: Record<string, unknown>,
      optimisticPatch?: (prev: AppSnapshot) => AppSnapshot
    ) => {
      lastInteractionRef.current = Date.now();
      if (optimisticPatch) {
        setState((prev) => (prev ? optimisticPatch(prev) : prev));
      }
      void postAction(path, payload)
        .then((next) => {
          setState(next);
          setError(null);
        })
        .catch(() => {
          // Keep UI responsive; next 4s poll reconciles state
        });
    },
    []
  );

  const sendThrottled = useCallback(
    (
      key: string,
      path: string,
      payload: Record<string, unknown>,
      optimisticPatch: (prev: AppSnapshot) => AppSnapshot,
      delayMs = 50
    ) => {
      lastInteractionRef.current = Date.now();
      setState((prev) => (prev ? optimisticPatch(prev) : prev));
      latestPayloadsRef.current.set(key, { path, payload });

      if (throttleTimersRef.current.has(key)) {
        return;
      }

      const timer = setTimeout(() => {
        throttleTimersRef.current.delete(key);
        const latest = latestPayloadsRef.current.get(key);
        if (!latest) return;
        latestPayloadsRef.current.delete(key);
        void postAction(latest.path, latest.payload)
          .then((next) => {
            if (Date.now() - lastInteractionRef.current >= 400) {
              setState(next);
            }
          })
          .catch(() => {});
      // Each Keychron change is a write plus a save to the mouse's flash: send far fewer while dragging.
      }, key.startsWith("keychron") ? Math.max(delayMs, 400) : delayMs);

      throttleTimersRef.current.set(key, timer);
    },
    []
  );

  const handleRefreshAll = useCallback(() => {
    setRefreshing(true);
    void postAction("/api/refresh", {})
      .then((next) => {
        setState(next);
        setError(null);
      })
      .catch(() => setError("Failed to reach aeron-daemon"))
      .finally(() => setRefreshing(false));
  }, []);

  return { state, error, refreshing, fetchState, sendImmediate, sendThrottled, handleRefreshAll };
}
