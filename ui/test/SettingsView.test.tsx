import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { version } from "../package.json";
import type { AccessoryKey } from "../src/components/AccessoriesSection";
import { SettingsView, type SettingsTab } from "../src/components/SettingsView";
import type { SettingsActions } from "../src/components/settings/pageProps";
import type { AppSnapshot, MxKeyboardState, PlatformCapabilities } from "../src/types";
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

function makeActions() {
  return {
    onRefresh: vi.fn(),
    onUpdatePreferences: vi.fn(),
    onSetGameMode: vi.fn(),
    onSetCaffeine: vi.fn(),
    onDisplayBrightness: vi.fn(),
    onDisplayVolume: vi.fn(),
    onDisplayMute: vi.fn(),
    onDisplayInput: vi.fn(),
    onMxMasterDpi: vi.fn(),
    onMxMasterSmartShift: vi.fn(),
    onLogitechGDpi: vi.fn(),
    onLogitechGReportRate: vi.fn(),
    onLogitechGTriggers: vi.fn(),
    onMxKeyboardBacklight: vi.fn(),
    onMxKeyboardFnInversion: vi.fn(),
    onGKeyboardLighting: vi.fn(),
    onKeychronUpdate: vi.fn(),
    onRazerDockLighting: vi.fn(),
  } satisfies SettingsActions;
}

function renderSettings(
  options: {
    snapshot?: AppSnapshot;
    tab?: SettingsTab;
    accessory?: AccessoryKey;
  } = {}
) {
  const actions = makeActions();
  const snapshot = options.snapshot ?? makeSnapshot();
  const view = render(
    <SettingsView
      snapshot={snapshot}
      initialTab={options.tab ?? "general"}
      initialAccessory={options.accessory ?? null}
      {...actions}
    />
  );
  return { ...view, actions, snapshot };
}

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
    it.each(TABS)("%s", (tab) => {
      const { container } = renderSettings({ tab });
      expect(container.textContent).not.toBe("");
      // The toolbar is always there.
      expect(screen.getByRole("button", { name: "General" })).toBeInTheDocument();
    });

    it.each(ACCESSORIES)("accessories page for %s", (accessory) => {
      const { snapshot } = renderSettings({ tab: "accessories", accessory });
      expect(screen.getByRole("heading", { name: "Device" })).toBeInTheDocument();
      expect(screen.getAllByText(snapshot.accessories[accessory].name).length).toBeGreaterThan(0);
      expect(screen.queryByText("Offline")).not.toBeInTheDocument();
    });

    it("renders with every accessory disconnected", () => {
      const snapshot = makeSnapshot();
      for (const key of ACCESSORIES) {
        (snapshot.accessories[key] as { connected: boolean }).connected = false;
      }
      renderSettings({ snapshot, tab: "accessories" });
      expect(screen.getByText("Offline")).toBeInTheDocument();
    });

    it("switches tabs from the toolbar", () => {
      renderSettings();
      expect(screen.getByRole("heading", { name: "Game Mode" })).toBeInTheDocument();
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
    ])("hides the Mac-only rows when capabilities are %s", (_label, value) => {
      const snapshot = withCaps(value);

      const general = renderSettings({ snapshot, tab: "general" });
      for (const title of MAC_ONLY_GENERAL_ROWS) {
        expect(screen.queryByText(title)).not.toBeInTheDocument();
      }
      expect(screen.getByText("Keep awake")).toBeInTheDocument();
      general.unmount();

      const displays = renderSettings({ snapshot, tab: "displays" });
      expect(screen.queryByText(MAC_ONLY_DISPLAYS_ROW)).not.toBeInTheDocument();
      expect(screen.getByText("Input source switching")).toBeInTheDocument();
      displays.unmount();

      renderSettings({ snapshot, tab: "accessories", accessory: "mxMaster" });
      expect(screen.queryByRole("heading", { name: "Battery" })).not.toBeInTheDocument();
      expect(screen.queryByText("Low battery notification")).not.toBeInTheDocument();
    });
  });

  describe("with every capability true", () => {
    it("shows the Mac-only rows", () => {
      const snapshot = withCaps(ALL_CAPABILITIES);

      const general = renderSettings({ snapshot, tab: "general" });
      for (const title of MAC_ONLY_GENERAL_ROWS) {
        expect(screen.getByText(title)).toBeInTheDocument();
      }
      general.unmount();

      const displays = renderSettings({ snapshot, tab: "displays" });
      expect(screen.getByText(MAC_ONLY_DISPLAYS_ROW)).toBeInTheDocument();
      displays.unmount();

      renderSettings({ snapshot, tab: "accessories", accessory: "mxMaster" });
      expect(screen.getByRole("heading", { name: "Battery" })).toBeInTheDocument();
      expect(screen.getByText("Low battery notification")).toBeInTheDocument();
      expect(screen.getByText("15%")).toBeInTheDocument();
    });

    it("keeps the Battery section off accessories without a battery", () => {
      renderSettings({ snapshot: withCaps(ALL_CAPABILITIES), tab: "accessories", accessory: "razerDock" });
      expect(screen.queryByRole("heading", { name: "Battery" })).not.toBeInTheDocument();
    });
  });

  describe("input remapping", () => {
    // The Mac app remaps buttons, gestures, the thumb wheel and keys. This app never offers it.
    const REMAPPING = /gesture|back button|forward button|middle button|thumb ?wheel|button action|remap|mode shift|haptic panel|key action/i;

    it.each([
      ["false", undefined],
      ["true", ALL_CAPABILITIES],
    ])("shows no remapping controls with capabilities %s", (_label, caps) => {
      const snapshot = withCaps(caps);
      for (const tab of TABS) {
        const view = renderSettings({ snapshot, tab });
        expect(view.container.textContent).not.toMatch(REMAPPING);
        view.unmount();
      }
      for (const accessory of ACCESSORIES) {
        const view = renderSettings({ snapshot, tab: "accessories", accessory });
        expect(view.container.textContent).not.toMatch(REMAPPING);
        view.unmount();
      }
    });
  });

  describe("About tab", () => {
    it("shows the version from package.json", () => {
      expect(__APP_VERSION__).toBe(version);
      renderSettings({ tab: "about" });
      expect(screen.getByText(new RegExp(`Version ${version.replace(/\./g, "\\.")}$`))).toBeInTheDocument();
    });

    it("shows the platform and Game Mode backend", () => {
      renderSettings({ snapshot: makeSnapshot({ isSteamos: true }), tab: "about" });
      expect(screen.getByText("linux · SteamOS · gamemoded")).toBeInTheDocument();
    });
  });

  describe("MX keyboard", () => {
    it("shows no Backlight section until the keyboard reports it", () => {
      renderSettings({
        snapshot: withMxKeyboard({ backlightAvailable: false }),
        tab: "accessories",
        accessory: "mxKeyboard",
      });
      expect(screen.queryByRole("heading", { name: "Backlight" })).not.toBeInTheDocument();
      expect(screen.queryByText("Automatic brightness")).not.toBeInTheDocument();
      expect(screen.getByRole("heading", { name: "Keys" })).toBeInTheDocument();
    });

    it("treats a missing backlightAvailable as unavailable", () => {
      renderSettings({
        snapshot: withMxKeyboard({ backlightAvailable: undefined }),
        tab: "accessories",
        accessory: "mxKeyboard",
      });
      expect(screen.queryByRole("heading", { name: "Backlight" })).not.toBeInTheDocument();
    });

    it("shows the Backlight section once it is available", () => {
      renderSettings({
        snapshot: withMxKeyboard({ backlightAvailable: true }),
        tab: "accessories",
        accessory: "mxKeyboard",
      });
      expect(screen.getByRole("heading", { name: "Backlight" })).toBeInTheDocument();
      expect(screen.getByText("Automatic brightness")).toBeInTheDocument();
      expect(screen.getByText("Turn off after")).toBeInTheDocument();
    });
  });

  describe("toggles call their action", () => {
    it("updates a preference with the new value", () => {
      const { actions, snapshot } = renderSettings({ tab: "general" });
      fireEvent.click(switchFor("Accessories cards"));
      expect(actions.onUpdatePreferences).toHaveBeenCalledTimes(1);
      expect(actions.onUpdatePreferences).toHaveBeenCalledWith({
        ...snapshot.preferences,
        showAccessoriesCard: false,
      });
    });

    it("turns on Launch at login", () => {
      const { actions, snapshot } = renderSettings({ snapshot: withCaps(ALL_CAPABILITIES) });
      fireEvent.click(switchFor("Launch at login"));
      expect(actions.onUpdatePreferences).toHaveBeenCalledWith({
        ...snapshot.preferences,
        launchAtLogin: true,
      });
    });

    it("turns on a keep-awake rule", () => {
      const { actions, snapshot } = renderSettings({ snapshot: withCaps(ALL_CAPABILITIES) });
      fireEvent.click(switchFor("Keep awake while on power adapter"));
      expect(actions.onUpdatePreferences).toHaveBeenCalledWith({
        ...snapshot.preferences,
        caffeineOnPowerAdapter: true,
      });
    });

    it("turns on Caffeine indefinitely", () => {
      const { actions } = renderSettings();
      fireEvent.click(switchFor("Keep awake"));
      expect(actions.onSetCaffeine).toHaveBeenCalledWith(true, null);
    });

    it("sets the Game Mode policy", () => {
      const { actions } = renderSettings();
      fireEvent.click(screen.getByRole("button", { name: "Force On" }));
      expect(actions.onSetGameMode).toHaveBeenCalledWith("forcedOn");
    });

    it("turns off input source switching", () => {
      const { actions, snapshot } = renderSettings({ tab: "displays" });
      fireEvent.click(switchFor("Input source switching"));
      expect(actions.onUpdatePreferences).toHaveBeenCalledWith({
        ...snapshot.preferences,
        showInputSwitching: false,
      });
    });

    it("turns off low battery notifications", () => {
      const { actions, snapshot } = renderSettings({
        snapshot: withCaps(ALL_CAPABILITIES),
        tab: "accessories",
        accessory: "mxMaster",
      });
      fireEvent.click(switchFor("Low battery notification"));
      expect(actions.onUpdatePreferences).toHaveBeenCalledWith({
        ...snapshot.preferences,
        lowBatteryAlertEnabled: false,
      });
    });

    it("turns off MX Master SmartShift, keeping the wheel mode and threshold", () => {
      const { actions } = renderSettings({ tab: "accessories", accessory: "mxMaster" });
      fireEvent.click(switchFor("SmartShift"));
      expect(actions.onMxMasterSmartShift).toHaveBeenCalledWith("ratchet", false, 12);
    });

    it("turns off the MX keyboard backlight, keeping its other settings", () => {
      const { actions } = renderSettings({ tab: "accessories", accessory: "mxKeyboard" });
      fireEvent.click(switchFor("Backlight"));
      expect(actions.onMxKeyboardBacklight).toHaveBeenCalledWith({
        enabled: false,
        autoBrightness: false,
        batterySaving: true,
        level: 4,
        durationSeconds: 60,
        effect: "staticLight",
      });
    });

    it("turns on standard function keys", () => {
      const { actions } = renderSettings({ tab: "accessories", accessory: "mxKeyboard" });
      fireEvent.click(switchFor("Use F1–F12 as standard function keys"));
      expect(actions.onMxKeyboardFnInversion).toHaveBeenCalledWith(true);
    });

    it("turns off Keychron motion sync, keeping its other settings", () => {
      const { actions } = renderSettings({ tab: "accessories", accessory: "keychronM3Mini" });
      fireEvent.click(switchFor("Motion sync"));
      expect(actions.onKeychronUpdate).toHaveBeenCalledWith({
        activeStage: 1,
        dpi: 1600,
        reportRateHz: 1000,
        liftOffMm: 1,
        motionSync: false,
        angleSnapping: false,
      });
    });
  });
});
