// The races a brightness or volume slider has to survive, driven through the whole app: the real
// slider, snapshot store and api.ts, with the backend's answers released by hand.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../src/App";
import { MacSlider } from "../src/components/MacSlider";
import type { AppSnapshot } from "../src/types";
import { installFakeBackend } from "./fakeBackend";
import { makeSnapshot } from "./fixtures";

const POLL_MS = 3000;

function snapshotAt(brightness: number, volume = 0.3): AppSnapshot {
  const base = makeSnapshot();
  const dell = base.displays.find((d) => d.id === "dell-u2723qe")!;
  return { ...base, displays: [{ ...dell, brightness, volume }] };
}

/** Lets every settled promise run its handlers, and React render what they changed. */
async function settle() {
  await act(async () => {
    for (let i = 0; i < 5; i++) await vi.advanceTimersByTimeAsync(0);
  });
}

async function advance(ms: number) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
  await settle();
}

const brightness = () => screen.getByRole("slider", { name: "DELL U2723QE brightness" });
const volume = () => screen.getByRole("slider", { name: "DELL U2723QE volume" });
const shown = (slider: HTMLElement) => Number(slider.getAttribute("aria-valuenow"));
const press = (slider: HTMLElement, key = "ArrowRight") => fireEvent.keyDown(slider, { key });

/** Pointer positions map straight to values: the track is 100px wide from x = 0. */
function onTrack(slider: HTMLElement) {
  slider.getBoundingClientRect = () => ({ left: 0, width: 100 }) as DOMRect;
  // jsdom's pointer events carry no position, so mouse events stand in under the pointer names.
  const pointer = (type: string) => (x: number) =>
    fireEvent(slider, new MouseEvent(type, { bubbles: true, clientX: x }));
  return { down: pointer("pointerdown"), move: pointer("pointermove"), up: pointer("pointerup") };
}

beforeEach(() => {
  vi.useFakeTimers();
  // jsdom has no pointer capture.
  Element.prototype.setPointerCapture = () => {};
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("display sliders", () => {
  let backend: ReturnType<typeof installFakeBackend>;

  async function renderApp(initial = snapshotAt(0.5)) {
    backend = installFakeBackend(initial);
    render(<App />);
    await settle();
    expect(shown(brightness())).toBe(0.5);
    backend.hold = true;
    return backend;
  }

  // api.ts queues writes per setting for the life of the module, so a test that stops early
  // must not leave one unanswered for the next test to queue behind.
  afterEach(async () => {
    backend.hold = false;
    for (let answered = 0; answered < backend.held.length; answered++) {
      backend.held[answered].reply();
      await settle();
    }
  });

  it("keeps the dragged value while answers to older writes and a poll arrive mid-drag", async () => {
    await renderApp();
    const pointer = onTrack(brightness());

    // The fake clock starts at zero, which the throttle would read as "just sent".
    await advance(100);
    pointer.down(60);
    expect(backend.actions).toEqual([{ type: "setDisplayBrightness", displayId: "dell-u2723qe", level: 0.6 }]);
    await advance(30);
    pointer.move(80);
    expect(screen.getByText("80%")).toBeInTheDocument();

    // The first write's answer says 60%, and a poll that read the state before it says 50%.
    await advance(POLL_MS);
    const [firstWrite, poll] = backend.held;
    expect(poll.action).toBeNull();
    firstWrite.reply();
    poll.reply(snapshotAt(0.5));
    await settle();
    expect(shown(brightness())).toBe(0.8);
    expect(screen.getByText("80%")).toBeInTheDocument();

    pointer.up(80);
    await settle();
    backend.held.slice(2).forEach((request) => request.reply());
    await settle();
    backend.held.slice(3).forEach((request) => request.reply());
    await settle();
    expect(shown(brightness())).toBe(0.8);
    expect(backend.state.displays[0].brightness).toBe(0.8);
  });

  it("holds the released value until the newest write is answered, then follows the backend again", async () => {
    await renderApp();

    press(brightness());
    press(brightness());
    expect(shown(brightness())).toBe(0.6);

    // The answer to the first write carries the older 55%.
    backend.held[0].reply();
    await settle();
    expect(shown(brightness())).toBe(0.6);
    expect(screen.getByText("60%")).toBeInTheDocument();

    backend.held[1].reply();
    await settle();
    expect(shown(brightness())).toBe(0.6);

    // Nothing is pending now, so a change made elsewhere (a hotkey) shows up with the next poll.
    backend.state = snapshotAt(0.2);
    await advance(POLL_MS);
    backend.held[2].reply();
    await settle();
    expect(shown(brightness())).toBe(0.2);
    expect(screen.getByText("20%")).toBeInTheDocument();
  });

  it("drops a poll that started before a write was answered", async () => {
    await renderApp();

    await advance(POLL_MS);
    press(brightness());
    const [poll, write] = backend.held;
    expect(poll.action).toBeNull();

    write.reply();
    await settle();
    expect(shown(brightness())).toBe(0.55);

    // The poll read the state before the write reached the device.
    poll.reply(snapshotAt(0.5));
    await settle();
    expect(shown(brightness())).toBe(0.55);
    expect(screen.getByText("55%")).toBeInTheDocument();
  });

  it("drops a poll that started while a write was on its way", async () => {
    await renderApp();

    press(volume());
    await advance(POLL_MS);
    const [write, poll] = backend.held;
    expect(write.action).toMatchObject({ type: "setDisplayVolume", level: 0.35 });

    poll.reply(snapshotAt(0.5, 0.3));
    await settle();
    expect(shown(volume())).toBe(0.35);

    write.reply();
    await settle();
    expect(shown(volume())).toBe(0.35);
    expect(screen.getByText("35%")).toBeInTheDocument();
  });

  it("sends one write at a time, and after it only the newest value", async () => {
    await renderApp();

    for (let i = 0; i < 4; i++) press(brightness());
    expect(shown(brightness())).toBe(0.7);
    expect(backend.actions.map((a) => a.level)).toEqual([0.55]);

    backend.held[0].reply();
    await settle();
    expect(backend.actions.map((a) => a.level)).toEqual([0.55, 0.7]);

    backend.held[1].reply();
    await settle();
    expect(backend.actions).toHaveLength(2);
    expect(backend.state.displays[0].brightness).toBe(0.7);
    expect(shown(brightness())).toBe(0.7);
  });

  it("leaves the other slider alone while one is being changed", async () => {
    await renderApp();

    press(volume());
    press(brightness());
    const [volumeWrite, brightnessWrite] = backend.held;

    // The brightness answer was read before the volume write landed, so it carries the old volume.
    brightnessWrite.reply(snapshotAt(0.55, 0.3));
    await settle();
    expect(shown(volume())).toBe(0.35);
    expect(shown(brightness())).toBe(0.55);

    volumeWrite.reply(snapshotAt(0.55, 0.35));
    await settle();
    expect(shown(volume())).toBe(0.35);
  });

  it("logs a write the backend refuses and returns the knob to the backend's value", async () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});
    await renderApp();

    press(brightness());
    expect(shown(brightness())).toBe(0.55);
    backend.held[0].fail("DDC write failed");
    await settle();
    expect(logged).toHaveBeenCalledTimes(1);
    expect(String(logged.mock.calls[0][1])).toContain("DDC write failed");
    expect(shown(brightness())).toBe(0.5);

    // The slider still works.
    press(brightness());
    backend.held[1].reply();
    await settle();
    expect(shown(brightness())).toBe(0.55);
    expect(logged).toHaveBeenCalledTimes(1);
  });
});

describe("MacSlider", () => {
  it("passes on at most one value every 25 ms while dragging, and always the released one", async () => {
    const onChange = vi.fn();
    render(<MacSlider value={0.5} ariaLabel="level" onChange={onChange} />);
    const pointer = onTrack(screen.getByRole("slider", { name: "level" }));

    // The fake clock starts at zero, which the throttle would read as "just sent".
    await advance(100);
    pointer.down(10);
    pointer.move(20);
    pointer.move(30);
    expect(onChange.mock.calls).toEqual([[0.1]]);

    await advance(25);
    expect(onChange.mock.calls).toEqual([[0.1], [0.3]]);

    pointer.move(40);
    pointer.up(45);
    expect(onChange.mock.calls).toEqual([[0.1], [0.3], [0.45]]);

    // The value the throttle was holding back was replaced by the released one.
    await advance(100);
    expect(onChange).toHaveBeenCalledTimes(3);
  });

  it("sends a click's value once, not again on release", async () => {
    const onChange = vi.fn();
    render(<MacSlider value={0.5} ariaLabel="level" onChange={onChange} />);
    const pointer = onTrack(screen.getByRole("slider", { name: "level" }));

    await advance(100);
    pointer.down(70);
    pointer.up(70);
    await advance(100);
    expect(onChange.mock.calls).toEqual([[0.7]]);
  });

  it("doesn't resend the value a drag ended on", async () => {
    const onChange = vi.fn();
    render(<MacSlider value={0.5} ariaLabel="level" onChange={onChange} />);
    const pointer = onTrack(screen.getByRole("slider", { name: "level" }));

    await advance(100);
    pointer.down(10);
    await advance(30);
    pointer.move(80);
    expect(onChange.mock.calls).toEqual([[0.1], [0.8]]);
    pointer.up(80);
    await advance(100);
    expect(onChange.mock.calls).toEqual([[0.1], [0.8]]);
  });

  it("sends nothing for a key press at the end of the track", async () => {
    const onChange = vi.fn();
    render(<MacSlider value={1} ariaLabel="level" onChange={onChange} />);
    press(screen.getByRole("slider", { name: "level" }));
    expect(onChange).not.toHaveBeenCalled();
  });

  it("takes up a new value from outside when the user isn't editing", async () => {
    const view = render(<MacSlider value={0.5} ariaLabel="level" onChange={() => {}} />);
    view.rerender(<MacSlider value={0.2} ariaLabel="level" onChange={() => {}} />);
    await settle();
    expect(shown(screen.getByRole("slider", { name: "level" }))).toBe(0.2);
  });
});
