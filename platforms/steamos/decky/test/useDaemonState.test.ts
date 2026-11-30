import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { razerLightingUnchanged, readKeychron, readMxBacklight } from "../../../../ui/src/compositeSettings";
import type { AppSnapshot, KeychronM3MiniState, RazerLighting } from "../../../../ui/src/types";
import { makeSnapshot } from "../../../../ui/test/fixtures";
import { getState, postAction } from "../src/api";
import { displayPath } from "../src/routes";
import { useDaemonState, type Patch } from "../src/useDaemonState";

vi.mock("../src/api", () => ({
  getState: vi.fn(),
  postAction: vi.fn(),
}));

const mockGetState = vi.mocked(getState);
const mockPostAction = vi.mocked(postAction);

const DELL = "dell-u2723qe";
const BRIGHTNESS = displayPath(DELL, "brightness");
const VOLUME = displayPath(DELL, "volume");
const KEYCHRON = "/api/accessories/keychron";
const BACKLIGHT = "/api/accessories/mx-keyboard/backlight";
const RAZER = "/api/accessories/razer-dock";

const brightnessOf = (s: AppSnapshot | null) => s?.displays.find((d) => d.id === DELL)?.brightness;
const withBrightness = (level: number): Patch => (prev) => ({
  ...prev,
  displays: prev.displays.map((d) => (d.id === DELL ? { ...d, brightness: level } : d)),
});
const withKeychron = (changes: Partial<KeychronM3MiniState>): Patch => (prev) => ({
  ...prev,
  accessories: {
    ...prev.accessories,
    keychronM3Mini: { ...prev.accessories.keychronM3Mini, ...changes },
  },
});
const keychronOf = (s: AppSnapshot | null) => s!.accessories.keychronM3Mini;
/** The mouse's settings as the fixture has them, which is what a write carries unchanged. */
const keychronSettings = readKeychron(makeSnapshot());

/** Runs timers and lets the mocked calls' promises settle. */
const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

/** Makes each post wait for the test to answer it, in the order they were sent. */
function holdPosts() {
  const held: Array<{ resolve: (s: AppSnapshot) => void; reject: (e: unknown) => void }> = [];
  mockPostAction.mockImplementation(
    () => new Promise<AppSnapshot>((resolve, reject) => held.push({ resolve, reject }))
  );
  return held;
}

async function mountWithState(server: AppSnapshot = makeSnapshot()) {
  mockGetState.mockResolvedValue(server);
  const hook = renderHook(() => useDaemonState());
  await advance(0);
  expect(brightnessOf(hook.result.current.state)).toBe(0.55);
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
        for (const level of [0.1, 0.2, 0.3, 0.4]) {
          result.current.sendThrottled(`brightness:${DELL}`, BRIGHTNESS, { level }, withBrightness(level));
        }
      });

      // The UI follows the drag right away; nothing is sent yet.
      expect(brightnessOf(result.current.state)).toBe(0.4);
      expect(mockPostAction).not.toHaveBeenCalled();

      await advance(49);
      expect(mockPostAction).not.toHaveBeenCalled();
      await advance(1);
      expect(mockPostAction).toHaveBeenCalledTimes(1);
      expect(mockPostAction).toHaveBeenCalledWith(BRIGHTNESS, { level: 0.4 });

      // Nothing left over for a later tick.
      await advance(1000);
      expect(mockPostAction).toHaveBeenCalledTimes(1);
    });

    it("throttles each control separately", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() => {
        result.current.sendThrottled("brightness:a", BRIGHTNESS, { level: 0.1 }, (s) => s);
        result.current.sendThrottled("volume:a", VOLUME, { level: 0.2 }, (s) => s);
        result.current.sendThrottled("brightness:a", BRIGHTNESS, { level: 0.3 }, (s) => s);
      });
      await advance(50);

      expect(mockPostAction).toHaveBeenCalledTimes(2);
      expect(mockPostAction).toHaveBeenCalledWith(BRIGHTNESS, { level: 0.3 });
      expect(mockPostAction).toHaveBeenCalledWith(VOLUME, { level: 0.2 });
    });

    it("starts a new window after a send", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());
      const send = (level: number) =>
        result.current.sendThrottled(`brightness:${DELL}`, BRIGHTNESS, { level }, withBrightness(level));

      act(() => send(0.1));
      await advance(50);
      act(() => send(0.2));
      act(() => send(0.3));
      await advance(50);

      expect(mockPostAction.mock.calls).toEqual([
        [BRIGHTNESS, { level: 0.1 }],
        [BRIGHTNESS, { level: 0.3 }],
      ]);
    });

    it("waits as long as the control asks, as Keychron does to spare the mouse's flash", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() => {
        result.current.sendThrottled("keychron:dpi", KEYCHRON, { ...keychronSettings, dpi: 800 }, (s) => s, 400);
        result.current.sendThrottled("keychron:dpi", KEYCHRON, { ...keychronSettings, dpi: 3200 }, (s) => s, 400);
      });
      await advance(399);
      expect(mockPostAction).not.toHaveBeenCalled();
      await advance(1);
      expect(mockPostAction).toHaveBeenCalledExactlyOnceWith(KEYCHRON, { ...keychronSettings, dpi: 3200 });
    });

    it("ignores the daemon's reply while the user is still dragging", async () => {
      const { result } = await mountWithState();
      // The daemon answers with the old brightness, as if the write hadn't landed yet.
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() =>
        result.current.sendThrottled(`brightness:${DELL}`, BRIGHTNESS, { level: 0.9 }, withBrightness(0.9))
      );
      await advance(50);

      expect(mockPostAction).toHaveBeenCalledTimes(1);
      expect(brightnessOf(result.current.state)).toBe(0.9);
    });

    it("applies the daemon's reply once the user has let go", async () => {
      const { result } = await mountWithState();
      const confirmed = withBrightness(0.88)(makeSnapshot());
      mockPostAction.mockResolvedValue(confirmed);

      act(() =>
        result.current.sendThrottled(
          "keychron:dpi",
          KEYCHRON,
          { ...keychronSettings, dpi: 3200 },
          withBrightness(0.9),
          400
        )
      );
      // Keychron's send goes out 400 ms after the last interaction, so its reply counts.
      await advance(400);
      expect(brightnessOf(result.current.state)).toBe(0.88);
    });
  });

  describe("polling after an interaction", () => {
    it("doesn't overwrite optimistic state from a slider", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      // Interact 500 ms before the next poll. The daemon still reports 55%.
      await advance(3500);
      act(() =>
        result.current.sendThrottled(`brightness:${DELL}`, BRIGHTNESS, { level: 0.2 }, withBrightness(0.2))
      );
      await advance(500);

      expect(mockGetState).toHaveBeenCalledTimes(2);
      expect(brightnessOf(result.current.state)).toBe(0.2);
    });

    it("doesn't overwrite optimistic state from a toggle", async () => {
      const { result } = await mountWithState();
      // The daemon never answers the toggle, so only the poll could change the state.
      mockPostAction.mockReturnValue(new Promise(() => {}));

      await advance(3000);
      act(() => result.current.sendImmediate(BRIGHTNESS, { level: 0 }, withBrightness(0)));
      await advance(1000);

      expect(mockGetState).toHaveBeenCalledTimes(2);
      expect(brightnessOf(result.current.state)).toBe(0);
    });

    it("accepts polls again once the interaction is 1.2 s old", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockReturnValue(new Promise(() => {}));

      await advance(2000);
      act(() => result.current.sendImmediate(BRIGHTNESS, { level: 0 }, withBrightness(0)));
      // The poll at 4 s comes 2 s after the toggle and reports the daemon's 55%.
      await advance(2000);
      expect(brightnessOf(result.current.state)).toBe(0.55);
    });

    it("refreshes even right after an interaction when asked directly", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockReturnValue(new Promise(() => {}));

      act(() => result.current.sendImmediate(BRIGHTNESS, { level: 0 }, withBrightness(0)));
      act(() => result.current.fetchState(false));
      await advance(0);
      expect(brightnessOf(result.current.state)).toBe(0.55);
    });
  });

  describe("sendImmediate", () => {
    it("applies the patch, sends once and takes the daemon's reply", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(withBrightness(0.7)(makeSnapshot()));

      act(() => result.current.sendImmediate(BRIGHTNESS, { level: 0.75 }, withBrightness(0.75)));
      expect(brightnessOf(result.current.state)).toBe(0.75);
      expect(mockPostAction).toHaveBeenCalledExactlyOnceWith(BRIGHTNESS, { level: 0.75 });

      await advance(0);
      expect(brightnessOf(result.current.state)).toBe(0.7);
    });

    it("sends one write at a time to a route, and after it only the newest", async () => {
      const { result } = await mountWithState();
      const held = holdPosts();

      act(() => {
        for (const level of [0.1, 0.2, 0.3]) {
          result.current.sendImmediate(BRIGHTNESS, { level }, withBrightness(level));
        }
        result.current.sendImmediate(VOLUME, { level: 0.5 });
      });
      // Another route doesn't wait behind this one.
      expect(mockPostAction.mock.calls).toEqual([
        [BRIGHTNESS, { level: 0.1 }],
        [VOLUME, { level: 0.5 }],
      ]);

      held[0].resolve(withBrightness(0.1)(makeSnapshot()));
      await advance(0);
      expect(mockPostAction.mock.calls[2]).toEqual([BRIGHTNESS, { level: 0.3 }]);
      expect(mockPostAction).toHaveBeenCalledTimes(3);
    });
  });

  // The mouse and the keyboard backlight take all of their fields in one write.
  describe("two quick changes to one setting", () => {
    const change = (
      result: { current: ReturnType<typeof useDaemonState> },
      patch: Partial<Pick<KeychronM3MiniState, "motionSync" | "angleSnapping" | "liftOffMm">>
    ) =>
      act(() =>
        result.current.sendImmediate(
          KEYCHRON,
          result.current.compose(KEYCHRON, readKeychron, patch),
          withKeychron(patch)
        )
      );

    it("keeps both when the second is made before the first is answered", async () => {
      const { result } = await mountWithState();
      const held = holdPosts();

      change(result, { motionSync: false });
      change(result, { angleSnapping: true });
      expect(mockPostAction).toHaveBeenCalledExactlyOnceWith(KEYCHRON, { ...keychronSettings, motionSync: false });

      held[0].resolve(withKeychron({ motionSync: false })(makeSnapshot()));
      await advance(0);
      expect(mockPostAction).toHaveBeenLastCalledWith(KEYCHRON, {
        ...keychronSettings,
        motionSync: false,
        angleSnapping: true,
      });
    });

    it("keeps the first even after a poll put its old value back on screen", async () => {
      const { result } = await mountWithState();
      const held = holdPosts();

      change(result, { motionSync: false });
      // The write is slow, and the poll at 4 s still reads the mouse as it was.
      await advance(4000);
      expect(keychronOf(result.current.state).motionSync).toBe(true);

      change(result, { angleSnapping: true });
      held[0].resolve(withKeychron({ motionSync: false })(makeSnapshot()));
      await advance(0);
      expect(mockPostAction).toHaveBeenLastCalledWith(KEYCHRON, {
        ...keychronSettings,
        motionSync: false,
        angleSnapping: true,
      });
    });

    it("stops carrying a change once its write was answered", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(withKeychron({ motionSync: false })(makeSnapshot()));
      change(result, { motionSync: false });
      await advance(0);

      // Something else then turned motion sync back on, and the panel saw it.
      mockGetState.mockResolvedValue(makeSnapshot());
      act(() => result.current.fetchState(false));
      await advance(0);

      change(result, { liftOffMm: 2 });
      expect(mockPostAction).toHaveBeenLastCalledWith(KEYCHRON, { ...keychronSettings, liftOffMm: 2 });
    });

    it("stops carrying a change whose write failed", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockRejectedValueOnce(new Error("mouse is asleep"));
      change(result, { motionSync: false });
      await advance(0);

      mockPostAction.mockResolvedValue(makeSnapshot());
      change(result, { angleSnapping: true });
      expect(mockPostAction).toHaveBeenLastCalledWith(KEYCHRON, { ...keychronSettings, angleSnapping: true });
    });

    it("keeps a toggle made while a slider's write is still held back", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());
      const backlight = readMxBacklight(makeSnapshot());

      act(() => {
        result.current.sendThrottled(
          "mx-kb-level",
          BACKLIGHT,
          result.current.compose(BACKLIGHT, readMxBacklight, { level: 6 }),
          (s) => s
        );
        result.current.sendImmediate(
          BACKLIGHT,
          result.current.compose(BACKLIGHT, readMxBacklight, { batterySaving: false })
        );
      });
      expect(mockPostAction).toHaveBeenLastCalledWith(BACKLIGHT, { ...backlight, level: 6, batterySaving: false });
    });
  });

  // The dock's brightness and effect share one route, as RazerDockSection sends them.
  describe("the Razer dock's brightness and effect", () => {
    type Hook = { current: ReturnType<typeof useDaemonState> };
    const wave: RazerLighting = { ...makeSnapshot().accessories.razerDock.lighting!, mode: "wave" };
    const setEffect = (result: Hook, lighting: RazerLighting) =>
      result.current.sendImmediate(RAZER, result.current.compose(RAZER, razerLightingUnchanged, { lighting }));
    const dragBrightness = (result: Hook, brightness: number) =>
      result.current.sendThrottled(
        "razer-dock-br",
        RAZER,
        result.current.compose(RAZER, razerLightingUnchanged, { brightness }),
        (s) => s
      );

    it("sends only the half that changed", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() => setEffect(result, wave));
      expect(mockPostAction).toHaveBeenLastCalledWith(RAZER, { brightness: null, lighting: wave });
      await advance(0);

      act(() => dragBrightness(result, 128));
      await advance(50);
      expect(mockPostAction).toHaveBeenLastCalledWith(RAZER, { brightness: 128, lighting: null });
    });

    it("keeps a brightness that an effect change replaced in the queue", async () => {
      const { result } = await mountWithState();
      const held = holdPosts();

      // A first brightness is on its way to the dock.
      act(() => dragBrightness(result, 64));
      await advance(50);
      expect(mockPostAction).toHaveBeenCalledExactlyOnceWith(RAZER, { brightness: 64, lighting: null });

      // The drag ends on 128, which waits behind it, and then the effect is changed.
      act(() => dragBrightness(result, 128));
      await advance(50);
      act(() => setEffect(result, wave));
      expect(mockPostAction).toHaveBeenCalledTimes(1);

      held[0].resolve(makeSnapshot());
      await advance(0);
      expect(mockPostAction).toHaveBeenCalledTimes(2);
      expect(mockPostAction).toHaveBeenLastCalledWith(RAZER, { brightness: 128, lighting: wave });
    });

    it("keeps an effect that a brightness drag replaced in the queue", async () => {
      const { result } = await mountWithState();
      const held = holdPosts();

      act(() => setEffect(result, { ...wave, mode: "spectrum" }));
      act(() => setEffect(result, wave));
      act(() => dragBrightness(result, 200));
      await advance(50);
      expect(mockPostAction).toHaveBeenCalledTimes(1);

      held[0].resolve(makeSnapshot());
      await advance(0);
      expect(mockPostAction).toHaveBeenCalledTimes(2);
      expect(mockPostAction).toHaveBeenLastCalledWith(RAZER, { brightness: 200, lighting: wave });
    });

    it("keeps an effect changed while a brightness is still held back by the throttle", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockResolvedValue(makeSnapshot());

      act(() => {
        dragBrightness(result, 128);
        setEffect(result, wave);
      });
      expect(mockPostAction).toHaveBeenCalledExactlyOnceWith(RAZER, { brightness: 128, lighting: wave });
    });
  });

  describe("a write that fails", () => {
    it("is kept as lastError and the daemon's state is fetched again", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockRejectedValue(new Error("DDC write failed"));
      expect(result.current.lastError).toBeNull();

      act(() => result.current.sendImmediate(BRIGHTNESS, { level: 0.9 }, withBrightness(0.9)));
      expect(brightnessOf(result.current.state)).toBe(0.9);
      await advance(0);

      expect(result.current.lastError).toBe("DDC write failed");
      // The panel showed 90% ahead of the write; the display is still at 55%.
      expect(mockGetState).toHaveBeenCalledTimes(2);
      expect(brightnessOf(result.current.state)).toBe(0.55);
    });

    it("is kept as lastError from a slider too", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockRejectedValue("timed out");

      act(() =>
        result.current.sendThrottled(`brightness:${DELL}`, BRIGHTNESS, { level: 0.9 }, withBrightness(0.9))
      );
      await advance(50);
      expect(result.current.lastError).toBe("timed out");
    });

    it("stays until it is dismissed", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockRejectedValue(new Error("refused"));
      act(() => result.current.sendImmediate(BRIGHTNESS, { level: 0.9 }));
      await advance(8000);
      expect(result.current.lastError).toBe("refused");

      act(() => result.current.dismissError());
      expect(result.current.lastError).toBeNull();
    });

    it("is cleared by a later write that goes through", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockRejectedValueOnce(new Error("refused"));
      act(() => result.current.sendImmediate(BRIGHTNESS, { level: 0.9 }));
      await advance(0);
      expect(result.current.lastError).toBe("refused");

      mockPostAction.mockResolvedValue(makeSnapshot());
      act(() => result.current.sendImmediate(BRIGHTNESS, { level: 0.8 }));
      await advance(0);
      expect(result.current.lastError).toBeNull();
    });

    it("reports a refresh the daemon didn't answer", async () => {
      const { result } = await mountWithState();
      mockPostAction.mockRejectedValue(new Error("connection refused"));
      act(() => result.current.handleRefreshAll());
      await advance(0);
      expect(result.current.lastError).toMatch(/aeron-daemon/);
      expect(result.current.refreshing).toBe(false);
    });
  });

  describe("a daemon that stops answering", () => {
    it("keeps the last state and marks it stale after two failed polls", async () => {
      const { result } = await mountWithState();
      mockGetState.mockRejectedValue(new Error("connection refused"));

      await advance(4000);
      // One failed poll may be a daemon busy with a device.
      expect(result.current.stale).toBe(false);

      await advance(4000);
      expect(result.current.stale).toBe(true);
      expect(result.current.error).toMatch(/aeron-daemon/);
      expect(brightnessOf(result.current.state)).toBe(0.55);
    });

    it("is no longer stale once a poll succeeds", async () => {
      const { result } = await mountWithState();
      mockGetState.mockRejectedValue(new Error("connection refused"));
      await advance(8000);
      expect(result.current.stale).toBe(true);

      mockGetState.mockResolvedValue(withBrightness(0.3)(makeSnapshot()));
      await advance(4000);
      expect(result.current.stale).toBe(false);
      expect(result.current.error).toBeNull();
      expect(brightnessOf(result.current.state)).toBe(0.3);
    });

    it("counts failures in a row, not in total", async () => {
      const { result } = await mountWithState();
      mockGetState.mockRejectedValueOnce(new Error("busy"));
      await advance(4000);
      await advance(4000);
      mockGetState.mockRejectedValueOnce(new Error("busy"));
      await advance(4000);
      expect(result.current.stale).toBe(false);
    });
  });

  it("stops polling and drops pending sends on unmount", async () => {
    const hook = await mountWithState();
    mockPostAction.mockResolvedValue(makeSnapshot());

    act(() =>
      hook.result.current.sendThrottled(`brightness:${DELL}`, BRIGHTNESS, { level: 0.05 }, withBrightness(0.05))
    );
    hook.unmount();
    await advance(10000);

    expect(mockPostAction).not.toHaveBeenCalled();
    expect(mockGetState).toHaveBeenCalledTimes(1);
  });

  it("refreshes everything through the daemon", async () => {
    const { result } = await mountWithState();
    mockPostAction.mockResolvedValue(withBrightness(0.33)(makeSnapshot()));

    act(() => result.current.handleRefreshAll());
    expect(result.current.refreshing).toBe(true);
    await advance(0);

    expect(mockPostAction).toHaveBeenCalledWith("/api/refresh", {});
    expect(result.current.refreshing).toBe(false);
    expect(brightnessOf(result.current.state)).toBe(0.33);
  });
});
