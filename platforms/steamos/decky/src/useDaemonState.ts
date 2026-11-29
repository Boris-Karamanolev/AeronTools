import { useCallback, useEffect, useRef, useState } from "react";
import { createLatestQueue } from "../../../../ui/src/latestQueue";
import { createPendingPatches } from "../../../../ui/src/pendingPatches";
import type { AppSnapshot } from "../../../../ui/src/types";
import { getState, postAction } from "./api";
import type { BodyFor } from "./routes";

export type Patch = (prev: AppSnapshot) => AppSnapshot;
export type SendImmediate = <P extends string>(path: P, payload: BodyFor<P>, optimisticPatch?: Patch) => void;
export type SendThrottled = <P extends string>(
  key: string,
  path: P,
  payload: BodyFor<P>,
  optimisticPatch: Patch,
  delayMs?: number
) => void;
/**
 * Builds the body for a route that takes several fields in one write: what `read` picks out of
 * the state, with `patch` and every change still on its way to that route applied (see
 * ui/src/pendingPatches.ts). Pass the result straight to a send for the same path.
 */
export type Compose = <T extends object>(path: string, read: (state: AppSnapshot) => T, patch: NoInfer<Partial<T>>) => T;

/** This many polls failing in a row means the daemon is gone, not busy. */
const STALE_AFTER_FAILED_POLLS = 2;
const NOT_RUNNING = "Start aeron-daemon (systemctl --user start aeron-daemon)";

const messageOf = (err: unknown) => (err instanceof Error ? err.message : String(err));

/** The daemon's state, refreshed every 4 s while the panel is open, and the calls that change it.
 * Slider drags are throttled per control, and a refresh right after an interaction is dropped
 * so it can't undo the user's change. A write that fails is kept as `lastError`, and `stale`
 * says the daemon stopped answering and the state shown is the last one it gave. */
export function useDaemonState() {
  const [state, setState] = useState<AppSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [lastError, setLastError] = useState<string | null>(null);
  const [stale, setStale] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  const lastInteractionRef = useRef<number>(0);
  const failedPollsRef = useRef(0);
  const throttleTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  const latestPayloadsRef = useRef<Map<string, { path: string; payload: object }>>(new Map());
  // The state as last set, readable before React has rendered it.
  const stateRef = useRef<AppSnapshot | null>(null);
  // One write in flight per route, then only the newest, so they reach the device in order.
  const queue = useRef(createLatestQueue<AppSnapshot>()).current;
  const patches = useRef(createPendingPatches()).current;
  /** Per route, what forgets the composed changes the next write to it will carry. */
  const unsettledRef = useRef<Map<string, Array<() => void>>>(new Map());

  const replaceState = useCallback((next: AppSnapshot) => {
    stateRef.current = next;
    setState(next);
  }, []);

  const patchState = useCallback((patch: Patch) => {
    if (!stateRef.current) return;
    stateRef.current = patch(stateRef.current);
    setState(stateRef.current);
  }, []);

  const reachable = useCallback(() => {
    failedPollsRef.current = 0;
    setStale(false);
    setError(null);
  }, []);

  const fetchState = useCallback(
    (respectInteractionGuard = false) => {
      getState()
        .then((data) => {
          reachable();
          if (respectInteractionGuard && Date.now() - lastInteractionRef.current < 1200) {
            return;
          }
          replaceState(data);
        })
        .catch(() => {
          setError(NOT_RUNNING);
          failedPollsRef.current += 1;
          if (failedPollsRef.current >= STALE_AFTER_FAILED_POLLS) setStale(true);
        });
    },
    [reachable, replaceState]
  );

  useEffect(() => {
    fetchState(false);
    const poll = setInterval(() => fetchState(true), 4000);
    return () => {
      clearInterval(poll);
      throttleTimersRef.current.forEach((t) => clearTimeout(t));
      throttleTimersRef.current.clear();
    };
  }, [fetchState]);

  /** Posts the body and sees the write through: `accept` says whether its answer becomes the state. */
  const deliver = useCallback(
    (path: string, payload: object, accept: () => boolean) => {
      const settles = unsettledRef.current.get(path) ?? [];
      unsettledRef.current.delete(path);
      const settle = () => settles.forEach((forget) => forget());
      // The typed sends checked the body against the path; here it is only passed on.
      queue(path, () => postAction(path, payload as never)).then(
        (next) => {
          // The answer is applied before the changes are forgotten, so the next write is never
          // built on a state that lacks both.
          if (accept()) replaceState(next);
          reachable();
          setLastError(null);
          settle();
        },
        (err) => {
          settle();
          setLastError(messageOf(err));
          // The panel shows the change already; fetch what the device really has.
          fetchState(false);
        }
      );
    },
    [queue, replaceState, reachable, fetchState]
  );

  const compose = useCallback<Compose>(
    (path, read, patch) => {
      // Before the first state arrives no section is on screen to call this.
      const { value, settle } = patches.compose(path, read(stateRef.current!), patch);
      const settles = unsettledRef.current.get(path) ?? [];
      settles.push(settle);
      unsettledRef.current.set(path, settles);
      return value;
    },
    [patches]
  );

  const sendImmediate = useCallback<SendImmediate>(
    (path, payload, optimisticPatch) => {
      lastInteractionRef.current = Date.now();
      if (optimisticPatch) patchState(optimisticPatch);
      deliver(path, payload, () => true);
    },
    [patchState, deliver]
  );

  const sendThrottled = useCallback<SendThrottled>(
    (key, path, payload, optimisticPatch, delayMs = 50) => {
      lastInteractionRef.current = Date.now();
      patchState(optimisticPatch);
      latestPayloadsRef.current.set(key, { path, payload });

      if (throttleTimersRef.current.has(key)) {
        return;
      }

      const timer = setTimeout(() => {
        throttleTimersRef.current.delete(key);
        const latest = latestPayloadsRef.current.get(key);
        if (!latest) return;
        latestPayloadsRef.current.delete(key);
        // While the user is still dragging, the answer would move the slider under their finger.
        deliver(latest.path, latest.payload, () => Date.now() - lastInteractionRef.current >= 400);
      }, delayMs);

      throttleTimersRef.current.set(key, timer);
    },
    [patchState, deliver]
  );

  const handleRefreshAll = useCallback(() => {
    setRefreshing(true);
    void postAction("/api/refresh", {})
      .then((next) => {
        replaceState(next);
        reachable();
        setLastError(null);
      })
      .catch(() => setLastError("Failed to reach aeron-daemon"))
      .finally(() => setRefreshing(false));
  }, [replaceState, reachable]);

  const dismissError = useCallback(() => setLastError(null), []);

  return {
    state,
    error,
    lastError,
    stale,
    refreshing,
    fetchState,
    compose,
    sendImmediate,
    sendThrottled,
    handleRefreshAll,
    dismissError,
  };
}
