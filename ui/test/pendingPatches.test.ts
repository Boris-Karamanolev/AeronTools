import { describe, expect, it } from "vitest";
import { createPendingPatches } from "../src/pendingPatches";

interface Mouse {
  dpi: number;
  motionSync: boolean;
  angleSnapping: boolean;
  color: { red: number; green: number; blue: number };
}

const device: Mouse = { dpi: 800, motionSync: false, angleSnapping: false, color: { red: 0, green: 0, blue: 0 } };

describe("pending patches", () => {
  it("builds a write from the state plus the one change", () => {
    const patches = createPendingPatches();
    expect(patches.compose("mouse", device, { motionSync: true }).value).toEqual({ ...device, motionSync: true });
  });

  it("carries an unanswered change into the next write, though the state still lacks it", () => {
    const patches = createPendingPatches();
    patches.compose("mouse", device, { motionSync: true });
    const second = patches.compose("mouse", device, { angleSnapping: true });
    expect(second.value).toEqual({ ...device, motionSync: true, angleSnapping: true });
  });

  it("lets the newest change to a field win", () => {
    const patches = createPendingPatches();
    patches.compose("mouse", device, { dpi: 1600 });
    patches.compose("mouse", device, { motionSync: true });
    expect(patches.compose("mouse", device, { dpi: 3200 }).value).toMatchObject({ dpi: 3200, motionSync: true });
  });

  it("keeps settings apart by key", () => {
    const patches = createPendingPatches();
    patches.compose("mouse", device, { motionSync: true });
    expect(patches.compose("other-mouse", device, { dpi: 1600 }).value).toEqual({ ...device, dpi: 1600 });
  });

  it("forgets a change when its write settles", () => {
    const patches = createPendingPatches();
    const first = patches.compose("mouse", device, { motionSync: true });
    expect(patches.count("mouse")).toBe(1);

    // The write failed, so the device still has the old value and the next write must not carry it.
    first.settle();
    expect(patches.count("mouse")).toBe(0);
    expect(patches.compose("mouse", device, { angleSnapping: true }).value).toEqual({ ...device, angleSnapping: true });
  });

  it("forgets only the settled change", () => {
    const patches = createPendingPatches();
    const first = patches.compose("mouse", device, { motionSync: true });
    patches.compose("mouse", device, { angleSnapping: true });
    first.settle();
    first.settle();
    expect(patches.count("mouse")).toBe(1);
    expect(patches.overlay("mouse", device)).toEqual({ ...device, angleSnapping: true });
  });

  it("forgets a change once the reported state shows it", () => {
    const patches = createPendingPatches();
    patches.compose("mouse", device, { motionSync: true, color: { red: 9, green: 8, blue: 7 } });
    const landed: Mouse = { ...device, motionSync: true, color: { red: 9, green: 8, blue: 7 } };

    // Something else then changed the mouse; the landed change must not be sent over it.
    patches.reconcile("mouse", landed);
    expect(patches.count("mouse")).toBe(0);
    expect(patches.overlay("mouse", landed)).toBe(landed);
    const elsewhere: Mouse = { ...landed, motionSync: false };
    expect(patches.compose("mouse", elsewhere, { dpi: 1600 }).value).toEqual({ ...elsewhere, dpi: 1600 });
  });

  it("keeps a change the reported state shows only in part", () => {
    const patches = createPendingPatches();
    patches.compose("mouse", device, { motionSync: true, dpi: 1600 });
    patches.reconcile("mouse", { ...device, motionSync: true });
    expect(patches.count("mouse")).toBe(1);
    expect(patches.overlay("mouse", device)).toMatchObject({ motionSync: true, dpi: 1600 });
  });

  it("keeps a landed change that still covers an older one to the same field", () => {
    const patches = createPendingPatches();
    patches.compose("mouse", device, { dpi: 1600 });
    patches.compose("mouse", device, { dpi: 800 });
    // The state shows 800, but dropping that change would leave the older 1600 to be sent.
    patches.reconcile("mouse", device);
    expect(patches.compose("mouse", device, { motionSync: true }).value).toMatchObject({ dpi: 800 });
  });

  it("returns the state untouched when nothing is on its way", () => {
    expect(createPendingPatches().overlay("mouse", device)).toBe(device);
  });
});
