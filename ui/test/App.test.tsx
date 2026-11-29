// The app shell: what it shows when the backend goes quiet, and how the settings window listens
// for the tray's "open this page" event.
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../src/App";
import { installFakeBackend } from "./fakeBackend";
import { makeSnapshot } from "./fixtures";

const tauri = vi.hoisted(() => ({
  listen: vi.fn(),
  invoke: vi.fn(),
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: tauri.listen }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri.invoke }));

const POLL_MS = 3000;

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

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  tauri.listen.mockReset();
  tauri.invoke.mockReset();
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  window.history.replaceState(null, "", "/");
});

describe("a backend that stops answering", () => {
  async function renderLoaded() {
    const backend = installFakeBackend(makeSnapshot());
    render(<App />);
    await settle();
    expect(screen.getByText("DELL U2723QE")).toBeInTheDocument();
    backend.hold = true;
    return backend;
  }

  it("keeps the last state on screen and says it is stale after two failed polls", async () => {
    const backend = await renderLoaded();

    await advance(POLL_MS);
    backend.held[0].fail("connection refused");
    await settle();
    // One failed poll may be a busy backend.
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    await advance(POLL_MS);
    backend.held[1].fail("connection refused");
    await settle();
    const banner = screen.getByRole("alert");
    expect(banner).toHaveTextContent("Not connected. Showing the last known state.");
    expect(banner).toHaveTextContent("connection refused");
    expect(screen.getByText("DELL U2723QE")).toBeInTheDocument();
  });

  it("drops the banner when the backend answers again", async () => {
    const backend = await renderLoaded();
    for (const poll of [0, 1]) {
      await advance(POLL_MS);
      backend.held[poll].fail();
      await settle();
    }
    expect(screen.getByRole("alert")).toBeInTheDocument();

    await advance(POLL_MS);
    backend.held[2].reply();
    await settle();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("stays dismissed while the backend is still down, and returns after it comes and goes", async () => {
    const backend = await renderLoaded();
    const failPoll = async (index: number) => {
      await advance(POLL_MS);
      backend.held[index].fail();
      await settle();
    };
    await failPoll(0);
    await failPoll(1);

    fireEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await failPoll(2);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    await advance(POLL_MS);
    backend.held[3].reply();
    await settle();
    await failPoll(4);
    await failPoll(5);
    expect(screen.getByRole("alert")).toBeInTheDocument();
  });

  it("shows only the error, with no banner, when the backend was never reached", async () => {
    const backend = installFakeBackend(makeSnapshot());
    backend.hold = true;
    render(<App />);
    await settle();
    backend.held[0].fail("connection refused");
    await settle();
    expect(screen.getByText("Unable to reach AeronTools backend")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});

describe("the settings window's navigate-settings listener", () => {
  type Handler = (event: { payload: { tab?: string; accessory?: string | null } }) => void;

  function openSettingsWindow() {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    window.history.replaceState(null, "", "/?window=settings");
    tauri.invoke.mockImplementation(async (command: string) =>
      command === "get_snapshot" ? makeSnapshot() : undefined
    );
  }

  it("is removed when the window unmounts before the listener was registered", async () => {
    openSettingsWindow();
    const unlisten = vi.fn();
    let registered!: (fn: () => void) => void;
    tauri.listen.mockReturnValue(new Promise((resolve) => (registered = resolve)));

    const view = render(<App />);
    await settle();
    expect(tauri.listen).toHaveBeenCalledTimes(1);
    view.unmount();
    expect(unlisten).not.toHaveBeenCalled();

    registered(unlisten);
    await settle();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("is removed once when the window unmounts after it was registered", async () => {
    openSettingsWindow();
    const unlisten = vi.fn();
    tauri.listen.mockResolvedValue(unlisten);

    const view = render(<App />);
    await settle();
    expect(unlisten).not.toHaveBeenCalled();
    view.unmount();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("opens the accessory the event names, and ignores one it doesn't know", async () => {
    openSettingsWindow();
    let handler!: Handler;
    tauri.listen.mockImplementation(async (_event: string, fn: Handler) => {
      handler = fn;
      return () => {};
    });
    render(<App />);
    await settle();

    await act(async () => handler({ payload: { tab: "accessories", accessory: "keychronM3Mini" } }));
    await settle();
    expect(screen.getByRole("heading", { name: "Sensor" })).toBeInTheDocument();

    // An unknown key would index the accessories with a name they don't have.
    await act(async () => handler({ payload: { tab: "accessories", accessory: "noSuchAccessory" } }));
    await settle();
    expect(screen.getByRole("heading", { name: "Sensor" })).toBeInTheDocument();
  });
});
