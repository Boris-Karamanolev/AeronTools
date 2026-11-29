import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { version } from "../package.json";
import type { AccessoryKey } from "../src/components/AccessoriesSection";
import { SettingsView, type SettingsTab } from "../src/components/SettingsView";
import { RunProvider, useSnapshotStore } from "../src/snapshotStore";
import type { AppSnapshot, MxKeyboardState, PlatformCapabilities } from "../src/types";
import { installFakeBackend } from "./fakeBackend";
import { ALL_CAPABILITIES, makeSnapshot } from "./fixtures";

const TABS: SettingsTab[] = ["general", "displays", "accessories", "about"];
const ACCESSORIES: AccessoryKey[] = [
  "mxMaster",
  "logitechGMouse",
  "mxKeyboard",
  "logitechGKeyboard",
  "keychronM3Mini",
  "razerDock",
  "satechiHub",
];

/** The settings window as the app mounts it: over the real snapshot store, which loads from the backend. */
function Settings({ tab, accessory }: { tab: SettingsTab; accessory: AccessoryKey | null }) {
  const store = useSnapshotStore();
  if (!store.snapshot) return null;
  return (
    <RunProvider value={store.run}>
      <SettingsView snapshot={store.snapshot} initialTab={tab} initialAccessory={accessory} />
    </RunProvider>
  );
}

async function renderSettings(
  options: {
    snapshot?: AppSnapshot;
    tab?: SettingsTab;
    accessory?: AccessoryKey;
  } = {}
) {
  const snapshot = options.snapshot ?? makeSnapshot();
  const backend = installFakeBackend(snapshot);
  const view = render(<Settings tab={options.tab ?? "general"} accessory={options.accessory ?? null} />);
  await screen.findByRole("button", { name: "General" });
  return { ...view, backend, snapshot };
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function withCaps(caps: PlatformCapabilities | undefined): AppSnapshot {
  return makeSnapshot({ capabilities: caps });
}

function withMxKeyboard(patch: Partial<MxKeyboardState>): AppSnapshot {
  const snapshot = makeSnapshot();
  return {
    ...snapshot,
    accessories: {
      ...snapshot.accessories,
      mxKeyboard: { ...snapshot.accessories.mxKeyboard, ...patch },
    },
  };
}

/** The switch in the settings row titled `title`. */
function switchFor(title: string): HTMLElement {
  for (const label of screen.getAllByText(title, { selector: "div" })) {
    const row = label.parentElement?.parentElement;
    const switches = row ? within(row).queryAllByRole("switch") : [];
    if (switches.length === 1) return switches[0];
  }
  throw new Error(`No switch in a row titled "${title}"`);
}

const MAC_ONLY_GENERAL_ROWS = [
  "Launch at login",
  "Keep awake while external display connected",
  "Keep awake while on power adapter",
];
const MAC_ONLY_DISPLAYS_ROW = "Brightness shortcuts follow the pointer";

describe("SettingsView", () => {
  describe("renders every tab", () => {
    it.each(TABS)("%s", async (tab) => {
      const { container } = await renderSettings({ tab });
      expect(container.textContent).not.toBe("");
      // The toolbar is always there.
      expect(screen.getByRole("button", { name: "General" })).toBeInTheDocument();
    });

    it.each(ACCESSORIES)("accessories page for %s", async (accessory) => {
      const { snapshot } = await renderSettings({ tab: "accessories", accessory });
      expect(screen.getByRole("heading", { name: "Device" })).toBeInTheDocument();
      expect(screen.getAllByText(snapshot.accessories[accessory].name).length).toBeGreaterThan(0);
      expect(screen.queryByText("Offline")).not.toBeInTheDocument();
    });

    it("renders with every accessory disconnected", async () => {
      const snapshot = makeSnapshot();
      for (const key of ACCESSORIES) {
        (snapshot.accessories[key] as { connected: boolean }).connected = false;
      }
      await renderSettings({ snapshot, tab: "accessories" });
      expect(screen.getByText("Offline")).toBeInTheDocument();
    });

    it("switches tabs from the toolbar", async () => {
      await renderSettings();
      expect(screen.getByRole("heading", { name: "Caffeine" })).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Displays" }));
      expect(screen.getByRole("heading", { name: "Monitor Controls" })).toBeInTheDocument();
      expect(screen.getByText("DELL U2723QE")).toBeInTheDocument();
      expect(screen.getByText("LG 27GP850")).toBeInTheDocument();
      expect(screen.queryByText("Built-in Display")).not.toBeInTheDocument();
    });
  });

  describe("with every capability false", () => {
    const caps = { ...ALL_CAPABILITIES };
    for (const key of Object.keys(caps) as (keyof PlatformCapabilities)[]) caps[key] = false;

    it.each([
      ["false", caps],
      ["missing (older daemon)", undefined],
    ])("hides the Mac-only rows when capabilities are %s", async (_label, value) => {
      const snapshot = withCaps(value);

      const general = await renderSettings({ snapshot, tab: "general" });
      for (const title of MAC_ONLY_GENERAL_ROWS) {
        expect(screen.queryByText(title)).not.toBeInTheDocument();
      }
      expect(screen.getByText("Keep awake")).toBeInTheDocument();
      general.unmount();

      const displays = await renderSettings({ snapshot, tab: "displays" });
      expect(screen.queryByText(MAC_ONLY_DISPLAYS_ROW)).not.toBeInTheDocument();
      expect(screen.getByText("Input source switching")).toBeInTheDocument();
      displays.unmount();

      await renderSettings({ snapshot, tab: "accessories", accessory: "mxMaster" });
      expect(screen.queryByRole("heading", { name: "Battery" })).not.toBeInTheDocument();
      expect(screen.queryByText("Low battery notification")).not.toBeInTheDocument();
    });
  });

  describe("with every capability true", () => {
    it("shows the Mac-only rows", async () => {
      const snapshot = withCaps(ALL_CAPABILITIES);

      const general = await renderSettings({ snapshot, tab: "general" });
      for (const title of MAC_ONLY_GENERAL_ROWS) {
        expect(screen.getByText(title)).toBeInTheDocument();
      }
      general.unmount();

      const displays = await renderSettings({ snapshot, tab: "displays" });
      expect(screen.getByText(MAC_ONLY_DISPLAYS_ROW)).toBeInTheDocument();
      displays.unmount();

      await renderSettings({ snapshot, tab: "accessories", accessory: "mxMaster" });
      expect(screen.getByRole("heading", { name: "Battery" })).toBeInTheDocument();
      expect(screen.getByText("Low battery notification")).toBeInTheDocument();
      expect(screen.getByText("15%")).toBeInTheDocument();
    });

    it("keeps the Battery section off accessories without a battery", async () => {
      await renderSettings({ snapshot: withCaps(ALL_CAPABILITIES), tab: "accessories", accessory: "razerDock" });
      expect(screen.queryByRole("heading", { name: "Battery" })).not.toBeInTheDocument();
    });
  });

  describe("input remapping", () => {
    // The Mac app remaps buttons, gestures, the thumb wheel and keys. This app never offers it.
    const REMAPPING = /gesture|back button|forward button|middle button|thumb ?wheel|button action|remap|mode shift|haptic panel|key action/i;

    it.each([
      ["false", undefined],
      ["true", ALL_CAPABILITIES],
    ])("shows no remapping controls with capabilities %s", async (_label, caps) => {
      const snapshot = withCaps(caps);
      for (const tab of TABS) {
        const view = await renderSettings({ snapshot, tab });
        expect(view.container.textContent).not.toMatch(REMAPPING);
        view.unmount();
      }
      for (const accessory of ACCESSORIES) {
        const view = await renderSettings({ snapshot, tab: "accessories", accessory });
        expect(view.container.textContent).not.toMatch(REMAPPING);
        view.unmount();
      }
    });
  });

  describe("About tab", () => {
    it("shows the version from package.json", async () => {
      expect(__APP_VERSION__).toBe(version);
      await renderSettings({ tab: "about" });
      expect(screen.getByText(new RegExp(`Version ${version.replace(/\./g, "\\.")}$`))).toBeInTheDocument();
    });

    it("shows the platform", async () => {
      await renderSettings({ snapshot: makeSnapshot({ isSteamos: true }), tab: "about" });
      expect(screen.getByText("linux · SteamOS")).toBeInTheDocument();
    });
  });

  describe("MX keyboard", () => {
    it("shows no Backlight section until the keyboard reports it", async () => {
      await renderSettings({
        snapshot: withMxKeyboard({ backlightAvailable: false }),
        tab: "accessories",
        accessory: "mxKeyboard",
      });
      expect(screen.queryByRole("heading", { name: "Backlight" })).not.toBeInTheDocument();
      expect(screen.queryByText("Automatic brightness")).not.toBeInTheDocument();
      expect(screen.getByRole("heading", { name: "Keys" })).toBeInTheDocument();
    });

    it("treats a missing backlightAvailable as unavailable", async () => {
      await renderSettings({
        snapshot: withMxKeyboard({ backlightAvailable: undefined }),
        tab: "accessories",
        accessory: "mxKeyboard",
      });
      expect(screen.queryByRole("heading", { name: "Backlight" })).not.toBeInTheDocument();
    });

    it("shows the Backlight section once it is available", async () => {
      await renderSettings({
        snapshot: withMxKeyboard({ backlightAvailable: true }),
        tab: "accessories",
        accessory: "mxKeyboard",
      });
      expect(screen.getByRole("heading", { name: "Backlight" })).toBeInTheDocument();
      expect(screen.getByText("Automatic brightness")).toBeInTheDocument();
      expect(screen.getByText("Turn off after")).toBeInTheDocument();
    });
  });

  describe("a control sends its change to the backend", () => {
    it("updates a preference, and shows the state the backend answers with", async () => {
      const { backend, snapshot } = await renderSettings({ tab: "general" });
      expect(switchFor("Accessories cards")).toHaveAttribute("aria-checked", "true");
      fireEvent.click(switchFor("Accessories cards"));
      expect(backend.actions).toEqual([
        { type: "updatePreferences", ...snapshot.preferences, showAccessoriesCard: false },
      ]);
      await waitFor(() => expect(switchFor("Accessories cards")).toHaveAttribute("aria-checked", "false"));
    });

    it("turns on Launch at login", async () => {
      const { backend, snapshot } = await renderSettings({ snapshot: withCaps(ALL_CAPABILITIES) });
      fireEvent.click(switchFor("Launch at login"));
      expect(backend.actions).toEqual([
        { type: "updatePreferences", ...snapshot.preferences, launchAtLogin: true },
      ]);
    });

    it("turns on a keep-awake rule", async () => {
      const { backend, snapshot } = await renderSettings({ snapshot: withCaps(ALL_CAPABILITIES) });
      fireEvent.click(switchFor("Keep awake while on power adapter"));
      expect(backend.actions).toEqual([
        { type: "updatePreferences", ...snapshot.preferences, caffeineOnPowerAdapter: true },
      ]);
    });

    it("turns on Caffeine indefinitely", async () => {
      const { backend } = await renderSettings();
      fireEvent.click(switchFor("Keep awake"));
      expect(backend.actions).toEqual([{ type: "setCaffeine", active: true, durationSeconds: null }]);
      await waitFor(() => expect(switchFor("Keep awake")).toHaveAttribute("aria-checked", "true"));
    });

    it("has no Game Mode, which is the Mac app's alone", async () => {
      const snapshot = makeSnapshot();
      snapshot.preferences.hotkeys.push({ action: "toggleGameMode", label: "Toggle Game Mode", accelerator: "Ctrl+Alt+G" });
      await renderSettings({ snapshot });
      expect(screen.getByRole("heading", { name: "Global Shortcuts" })).toBeInTheDocument();
      expect(screen.queryByText(/Game Mode/)).not.toBeInTheDocument();
    });

    it("turns off input source switching", async () => {
      const { backend, snapshot } = await renderSettings({ tab: "displays" });
      fireEvent.click(switchFor("Input source switching"));
      expect(backend.actions).toEqual([
        { type: "updatePreferences", ...snapshot.preferences, showInputSwitching: false },
      ]);
    });

    it("turns off low battery notifications", async () => {
      const { backend, snapshot } = await renderSettings({
        snapshot: withCaps(ALL_CAPABILITIES),
        tab: "accessories",
        accessory: "mxMaster",
      });
      fireEvent.click(switchFor("Low battery notification"));
      expect(backend.actions).toEqual([
        { type: "updatePreferences", ...snapshot.preferences, lowBatteryAlertEnabled: false },
      ]);
    });

    it("turns off MX Master SmartShift, keeping the wheel mode and threshold", async () => {
      const { backend } = await renderSettings({ tab: "accessories", accessory: "mxMaster" });
      fireEvent.click(switchFor("SmartShift"));
      expect(backend.actions).toEqual([
        { type: "setMxMasterSmartShift", wheelMode: "ratchet", smartShiftEnabled: false, threshold: 12 },
      ]);
    });

    it("turns off the MX keyboard backlight, keeping its other settings", async () => {
      const { backend } = await renderSettings({ tab: "accessories", accessory: "mxKeyboard" });
      fireEvent.click(switchFor("Backlight"));
      expect(backend.actions).toEqual([
        {
          type: "setMxKeyboardBacklight",
          enabled: false,
          autoBrightness: false,
          batterySaving: true,
          level: 4,
          durationSeconds: 60,
          effect: "staticLight",
        },
      ]);
    });

    it("turns on standard function keys", async () => {
      const { backend } = await renderSettings({ tab: "accessories", accessory: "mxKeyboard" });
      fireEvent.click(switchFor("Use F1–F12 as standard function keys"));
      expect(backend.actions).toEqual([{ type: "setMxKeyboardFnInversion", standardFn: true }]);
    });

    it("turns off Keychron motion sync, keeping its other settings", async () => {
      const { backend } = await renderSettings({ tab: "accessories", accessory: "keychronM3Mini" });
      fireEvent.click(switchFor("Motion sync"));
      expect(backend.actions).toEqual([
        {
          type: "setKeychronSettings",
          activeStage: 1,
          dpi: 1600,
          reportRateHz: 1000,
          liftOffMm: 1,
          motionSync: false,
          angleSnapping: false,
        },
      ]);
    });

    it("rescans devices from the Accessories tab", async () => {
      const { backend } = await renderSettings({ tab: "accessories" });
      fireEvent.click(screen.getByTitle("Rescan HID & USB devices"));
      expect(backend.actions).toEqual([{ type: "refresh" }]);
    });
  });

  describe("a change the backend refuses", () => {
    it("is logged once, leaves the setting as it was and the window usable", async () => {
      const logged = vi.spyOn(console, "error").mockImplementation(() => {});
      const { backend } = await renderSettings();
      backend.failNext = "systemd-inhibit is not running";

      fireEvent.click(switchFor("Keep awake"));
      await waitFor(() => expect(logged).toHaveBeenCalledTimes(1));
      expect(String(logged.mock.calls[0][1])).toContain("systemd-inhibit is not running");
      expect(switchFor("Keep awake")).toHaveAttribute("aria-checked", "false");

      // The next change goes through.
      fireEvent.click(switchFor("Keep awake"));
      await waitFor(() => expect(switchFor("Keep awake")).toHaveAttribute("aria-checked", "true"));
      expect(logged).toHaveBeenCalledTimes(1);
    });
  });
});
