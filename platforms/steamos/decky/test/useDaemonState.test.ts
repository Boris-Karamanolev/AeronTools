import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppSnapshot } from "../../../../ui/src/types";
import { makeSnapshot } from "../../../../ui/test/fixtures";
import { getState, postAction } from "../src/api";
import { useDaemonState, type Patch } from "../src/useDaemonState";

vi.mock("../src/api", () => ({
  getState: vi.fn(),
  postAction: vi.fn(),
}));

const mockGetState = vi.mocked(getState);
const mockPostAction = vi.mocked(postAction);

const DELL = "dell-u2723qe";
const brightnessOf = (s: AppSnapshot | null) => s?.displays.find((d) => d.id === DELL)?.brightness;
const withBrightness = (level: number): Patch => (prev) => ({
  ...prev,
  displays: prev.displays.map((d) => (d.id === DELL ? { ...d, brightness: level } : d)),
});

/** Runs timers and lets the mocked calls' promises settle. */
const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

async function mountWithState(server: AppSnapshot = makeSnapshot()) {
  mockGetState.mockResolvedValue(server);
  const hook = renderHook(() => useDaemonState());
  await advance(0);
  expect(brightnessOf(hook.result.current.state)).toBe(55);
  return hook;
}

beforeEach(() => {
  vi.useFakeTimers();
  mockGetState.mockReset();
  mockPostAction.mockReset();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("useDaemonState", () => {
  it("loads the state on mount and polls every 4 s", async () => {
    const hook = await mountWithState();
    expect(mockGetState).toHaveBeenCalledTimes(1);
    expect(hook.result.current.error).toBeNull();

    await advance(4000);
    expect(mockGetState).toHaveBeenCalledTimes(2);
    await advance(4000);
    expect(mockGetState).toHaveBeenCalledTimes(3);
  });

  it("reports a daemon that isn't running", async () => {
    mockGetState.mockRejectedValue(new Error("connection refused"));
    const { result } = renderHook(() => useDaemonState());
    await advance(0);
    expect(result.current.state).toBeNull();
    expect(result.current.error).toMatch(/aeron-daemon/);
  });

  describe("sendThrottled", () => {
    it("coalesces rapid calls into one send of the last payload", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() => {
        for (const level of [10, 20, 30, 40]) {
          result.current.sendThrottled(
            `brightness:${DELL}`,
            "/api/display/brightness",
            { id: DELL, level },
            withBrightness(level)
          );
        }
      });

      // The UI follows the drag right away; nothing is sent yet.
      expect(brightnessOf(result.current.state)).toBe(40);
      expect(mockPostAction).not.toHaveBeenCalled();

      await advance(49);
      expect(mockPostAction).not.toHaveBeenCalled();
      await advance(1);
      expect(mockPostAction).toHaveBeenCalledTimes(1);
      expect(mockPostAction).toHaveBeenCalledWith("/api/display/brightness", { id: DELL, level: 40 });

      // Nothing left over for a later tick.
      await advance(1000);
      expect(mockPostAction).toHaveBeenCalledTimes(1);
    });

    it("throttles each control separately", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() => {
        result.current.sendThrottled("brightness:a", "/api/display/brightness", { id: "a", level: 1 }, (s) => s);
        result.current.sendThrottled("volume:a", "/api/display/volume", { id: "a", level: 2 }, (s) => s);
        result.current.sendThrottled("brightness:a", "/api/display/brightness", { id: "a", level: 3 }, (s) => s);
      });
      await advance(50);

      expect(mockPostAction).toHaveBeenCalledTimes(2);
      expect(mockPostAction).toHaveBeenCalledWith("/api/display/brightness", { id: "a", level: 3 });
      expect(mockPostAction).toHaveBeenCalledWith("/api/display/volume", { id: "a", level: 2 });
    });

    it("starts a new window after a send", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());
      const send = (level: number) =>
        result.current.sendThrottled(`brightness:${DELL}`, "/api/display/brightness", { level }, withBrightness(level));

      act(() => send(10));
      await advance(50);
      act(() => send(20));
      act(() => send(30));
      await advance(50);

      expect(mockPostAction.mock.calls).toEqual([
        ["/api/display/brightness", { level: 10 }],
        ["/api/display/brightness", { level: 30 }],
      ]);
    });

    it("waits as long as the control asks, as Keychron does to spare the mouse's flash", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() => {
        result.current.sendThrottled("keychron:dpi", "/api/keychron", { dpi: 800 }, (s) => s, 400);
        result.current.sendThrottled("keychron:dpi", "/api/keychron", { dpi: 3200 }, (s) => s, 400);
      });
      await advance(399);
      expect(mockPostAction).not.toHaveBeenCalled();
      await advance(1);
      expect(mockPostAction).toHaveBeenCalledExactlyOnceWith("/api/keychron", { dpi: 3200 });
    });

    it("ignores the daemon's reply while the user is still dragging", async () => {
      const { result } = await mountWithState();
      // The daemon answers with the old brightness, as if the write hadn't landed yet.
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() =>
        result.current.sendThrottled(`brightness:${DELL}`, "/api/display/brightness", { level: 90 }, withBrightness(90))
      );
      await advance(50);

      expect(mockPostAction).toHaveBeenCalledTimes(1);
      expect(brightnessOf(result.current.state)).toBe(90);
    });

    it("applies the daemon's reply once the user has let go", async () => {
      const { result } = await mountWithState();
      const confirmed = withBrightness(88)(makeSnapshot());
      mockPostAction.mockResolvedValue(confirmed);

      act(() =>
        result.current.sendThrottled("keychron:dpi", "/api/keychron", { dpi: 3200 }, withBrightness(90), 400)
      );
      // Keychron's send goes out 400 ms after the last interaction, so its reply counts.
      await advance(400);
      expect(brightnessOf(result.current.state)).toBe(88);
    });
  });

  describe("polling after an interaction", () => {
    it("doesn't overwrite optimistic state from a slider", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      // Interact 500 ms before the next poll. The daemon still reports 55.
      await advance(3500);
      act(() =>
        result.current.sendThrottled(`brightness:${DELL}`, "/api/display/brightness", { level: 20 }, withBrightness(20))
      );
      await advance(500);

      expect(mockGetState).toHaveBeenCalledTimes(2);
      expect(brightnessOf(result.current.state)).toBe(20);
    });

    it("doesn't overwrite optimistic state from a toggle", async () => {
      const { result } = await mountWithState();
      // The daemon never answers the toggle, so only the poll could change the state.
      mockPostAction.mockReturnValue(new Promise(() => {}));

      await advance(3000);
      act(() =>
        result.current.sendImmediate("/api/display/brightness", { level: 0 }, withBrightness(0))
      );
      await advance(1000);

      expect(mockGetState).toHaveBeenCalledTimes(2);
      expect(brightnessOf(result.current.state)).toBe(0);
    });

    it("accepts polls again once the interaction is 1.2 s old", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockReturnValue(new Promise(() => {}));

      await advance(2000);
      act(() =>
        result.current.sendImmediate("/api/display/brightness", { level: 0 }, withBrightness(0))
      );
      // The poll at 4 s comes 2 s after the toggle and reports the daemon's 55.
      await advance(2000);
      expect(brightnessOf(result.current.state)).toBe(55);
    });

    it("refreshes even right after an interaction when asked directly", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockReturnValue(new Promise(() => {}));

      act(() =>
        result.current.sendImmediate("/api/display/brightness", { level: 0 }, withBrightness(0))
      );
      act(() => result.current.fetchState(false));
      await advance(0);
      expect(brightnessOf(result.current.state)).toBe(55);
    });
  });

  describe("sendImmediate", () => {
    it("applies the patch, sends once and takes the daemon's reply", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(withBrightness(70)(makeSnapshot()));

      act(() =>
        result.current.sendImmediate("/api/display/brightness", { level: 75 }, withBrightness(75))
      );
      expect(brightnessOf(result.current.state)).toBe(75);
      expect(mockPostAction).toHaveBeenCalledExactlyOnceWith("/api/display/brightness", { level: 75 });

      await advance(0);
      expect(brightnessOf(result.current.state)).toBe(70);
    });
  });

  it("stops polling and drops pending sends on unmount", async () => {
    const hook = await mountWithState();
    mockPostAction.mockResolvedValue(makeSnapshot());

    act(() =>
      hook.result.current.sendThrottled(`brightness:${DELL}`, "/api/display/brightness", { level: 5 }, withBrightness(5))
    );
    hook.unmount();
    await advance(10000);

    expect(mockPostAction).not.toHaveBeenCalled();
    expect(mockGetState).toHaveBeenCalledTimes(1);
  });

  it("refreshes everything through the daemon", async () => {
    const { result } = await mountWithState();
    mockPostAction.mockResolvedValue(withBrightness(33)(makeSnapshot()));

    act(() => result.current.handleRefreshAll());
    expect(result.current.refreshing).toBe(true);
    await advance(0);

    expect(mockPostAction).toHaveBeenCalledWith("/api/refresh", {});
    expect(result.current.refreshing).toBe(false);
    expect(brightnessOf(result.current.state)).toBe(33);
  });
});
