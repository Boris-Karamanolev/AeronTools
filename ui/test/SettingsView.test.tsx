import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { version } from "../package.json";
import type { AccessoryKey } from "../src/components/AccessoriesSection";
import { SettingsView, type SettingsTab } from "../src/components/SettingsView";
import { StatusBanner } from "../src/components/StatusBanner";
import { StoreProvider, useSnapshotStore } from "../src/snapshotStore";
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
    <StoreProvider value={store.actions}>
      <SettingsView
        snapshot={store.snapshot}
        initialTab={tab}
        initialAccessory={accessory}
        banner={store.notice && <StatusBanner notice={store.notice} onDismiss={store.dismissNotice} />}
      />
    </StoreProvider>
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

  describe("G keyboard", () => {
    const ONBOARD_NOTE = "Lighting effects on this keyboard are controlled by its onboard profile.";

    function withEffects(supportedEffects: AppSnapshot["accessories"]["logitechGKeyboard"]["supportedEffects"]) {
      const snapshot = makeSnapshot();
      return {
        ...snapshot,
        accessories: {
          ...snapshot.accessories,
          logitechGKeyboard: { ...snapshot.accessories.logitechGKeyboard, supportedEffects },
        },
      };
    }

    it("offers the effect, its color and the brightness", async () => {
      await renderSettings({ tab: "accessories", accessory: "logitechGKeyboard" });
      expect(screen.getByText("Effect")).toBeInTheDocument();
      expect(screen.getByText("Color")).toBeInTheDocument();
      expect(screen.getByText("Brightness")).toBeInTheDocument();
      expect(screen.queryByText(ONBOARD_NOTE)).not.toBeInTheDocument();
    });

    it("keeps only the brightness when the onboard profile controls the effects", async () => {
      await renderSettings({
        snapshot: withEffects([]),
        tab: "accessories",
        accessory: "logitechGKeyboard",
      });
      expect(screen.queryByText("Effect")).not.toBeInTheDocument();
      expect(screen.queryByText("Color")).not.toBeInTheDocument();
      expect(screen.queryByText("Speed")).not.toBeInTheDocument();
      expect(screen.getByText("Brightness")).toBeInTheDocument();
      expect(screen.getByText(ONBOARD_NOTE)).toBeInTheDocument();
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
          dpi: 1600,
          reportRateHz: 1000,
          liftOffMm: 1,
          motionSync: false,
          angleSnapping: false,
        },
      ]);
    });

    it("sets the Keychron's one DPI and offers no stages", async () => {
      const { backend } = await renderSettings({ tab: "accessories", accessory: "keychronM3Mini" });
      expect(screen.queryByText(/stage/i)).toBeNull();
      const field = screen.getByLabelText("Custom DPI");
      expect(field).toHaveValue("1600");
      field.focus();
      fireEvent.change(field, { target: { value: "2400" } });
      fireEvent.keyDown(field, { key: "Enter" });
      expect(backend.actions).toEqual([
        {
          type: "setKeychronSettings",
          dpi: 2400,
          reportRateHz: 1000,
          liftOffMm: 1,
          motionSync: true,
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

    it("says so in a banner, which goes when dismissed", async () => {
      vi.spyOn(console, "error").mockImplementation(() => {});
      const { backend } = await renderSettings();
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      backend.failNext = "systemd-inhibit is not running";

      fireEvent.click(switchFor("Keep awake"));
      const banner = await screen.findByRole("alert");
      expect(banner).toHaveTextContent("That change didn't go through.");
      expect(banner).toHaveTextContent("systemd-inhibit is not running");

      fireEvent.click(within(banner).getByRole("button", { name: "Dismiss" }));
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });

    it("clears the banner once a later change goes through", async () => {
      vi.spyOn(console, "error").mockImplementation(() => {});
      const { backend } = await renderSettings();
      backend.failNext = "refused";
      fireEvent.click(switchFor("Keep awake"));
      await screen.findByRole("alert");

      fireEvent.click(switchFor("Keep awake"));
      await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
    });
  });

  // Each of these settings reaches the device as one write of all its fields. The second change is
  // made before the first is answered, while the window still shows the state from before both.
  describe("two quick changes to one setting", () => {
    /** Answers the held writes one at a time, as the backend would. */
    async function answerAll(backend: Awaited<ReturnType<typeof renderSettings>>["backend"], writes: number) {
      for (let answered = 0; answered < writes; answered++) {
        await waitFor(() => expect(backend.held.length).toBeGreaterThan(answered));
        backend.held[answered].reply();
      }
      await waitFor(() => expect(backend.actions).toHaveLength(writes));
    }

    it("keeps both preferences", async () => {
      const { backend, snapshot } = await renderSettings({ tab: "general" });
      backend.hold = true;

      fireEvent.click(switchFor("Accessories cards"));
      fireEvent.click(switchFor("Thermals card"));
      await answerAll(backend, 2);

      expect(backend.actions[1]).toEqual({
        type: "updatePreferences",
        ...snapshot.preferences,
        showAccessoriesCard: false,
        showThermals: false,
      });
      expect(backend.state.preferences).toMatchObject({ showAccessoriesCard: false, showThermals: false });
      await waitFor(() => expect(switchFor("Accessories cards")).toHaveAttribute("aria-checked", "false"));
      expect(switchFor("Thermals card")).toHaveAttribute("aria-checked", "false");
    });

    it("keeps all three preferences when the middle write never goes out", async () => {
      const { backend } = await renderSettings({ tab: "general" });
      backend.hold = true;

      // The second waits behind the first and is replaced by the third.
      fireEvent.click(switchFor("Accessories cards"));
      fireEvent.click(switchFor("Thermals card"));
      fireEvent.click(switchFor("Power & Battery card"));
      await answerAll(backend, 2);

      expect(backend.state.preferences).toMatchObject({
        showAccessoriesCard: false,
        showThermals: false,
        showWattageMeter: false,
      });
    });

    it("keeps the second preference when the first write is refused", async () => {
      vi.spyOn(console, "error").mockImplementation(() => {});
      const { backend } = await renderSettings({ tab: "general" });
      backend.hold = true;

      fireEvent.click(switchFor("Accessories cards"));
      fireEvent.click(switchFor("Thermals card"));
      await waitFor(() => expect(backend.held).toHaveLength(1));
      backend.held[0].fail("disk full");
      await waitFor(() => expect(backend.held).toHaveLength(2));
      backend.held[1].reply();

      await waitFor(() => expect(switchFor("Thermals card")).toHaveAttribute("aria-checked", "false"));
      // A change made after the failure no longer carries the refused one.
      backend.hold = false;
      fireEvent.click(switchFor("Power & Battery card"));
      await waitFor(() => expect(backend.actions).toHaveLength(3));
      expect(backend.actions[2]).toMatchObject({ showThermals: false, showWattageMeter: false });
    });

    it("keeps both Keychron sensor settings", async () => {
      const { backend } = await renderSettings({ tab: "accessories", accessory: "keychronM3Mini" });
      backend.hold = true;

      fireEvent.click(switchFor("Motion sync"));
      fireEvent.click(switchFor("Angle snapping"));
      await answerAll(backend, 2);

      expect(backend.actions[1]).toEqual({
        type: "setKeychronSettings",
        dpi: 1600,
        reportRateHz: 1000,
        liftOffMm: 1,
        motionSync: false,
        angleSnapping: true,
      });
      expect(backend.state.accessories.keychronM3Mini).toMatchObject({ motionSync: false, angleSnapping: true });
    });

    it("keeps both MX keyboard backlight settings", async () => {
      const { backend } = await renderSettings({ tab: "accessories", accessory: "mxKeyboard" });
      backend.hold = true;

      fireEvent.click(switchFor("Automatic brightness"));
      fireEvent.click(switchFor("Battery saving"));
      await answerAll(backend, 2);

      expect(backend.actions[1]).toMatchObject({
        type: "setMxKeyboardBacklight",
        enabled: true,
        autoBrightness: true,
        batterySaving: false,
      });
      expect(backend.state.accessories.mxKeyboard).toMatchObject({
        automaticBrightness: true,
        batterySaving: false,
      });
    });

    it("keeps both MX Master wheel settings", async () => {
      const { backend } = await renderSettings({ tab: "accessories", accessory: "mxMaster" });
      backend.hold = true;

      fireEvent.click(switchFor("SmartShift"));
      fireEvent.click(screen.getByRole("button", { name: "Free-Spin" }));
      await answerAll(backend, 2);

      expect(backend.actions[1]).toEqual({
        type: "setMxMasterSmartShift",
        wheelMode: "freeSpin",
        smartShiftEnabled: false,
        threshold: 12,
      });
    });
  });
});
