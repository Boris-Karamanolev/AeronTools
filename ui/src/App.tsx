import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Coffee } from "lucide-react";
import { aeronApi, isTauriRuntime } from "./api";
import { AccessoriesSection, isAccessoryKey, type AccessoryKey } from "./components/AccessoriesSection";
import { DisplayCard } from "./components/DisplayCard";
import { HeaderBar } from "./components/HeaderBar";
import { SettingsView, type SettingsTab } from "./components/SettingsView";
import { StatusBanner } from "./components/StatusBanner";
import { StoreProvider, useSnapshotStore } from "./snapshotStore";
import { ThermalsCard } from "./components/ThermalsCard";
import { WattageCard } from "./components/WattageCard";

function formatCountdown(endsAtMs: number, nowMs: number): string {
  const remainingSec = Math.max(0, Math.floor((endsAtMs - nowMs) / 1000));
  const h = Math.floor(remainingSec / 3600);
  const m = Math.floor((remainingSec % 3600) / 60);
  const s = remainingSec % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }
  return `${m}:${String(s).padStart(2, "0")}`;
}

export default function App() {
  const store = useSnapshotStore();
  return (
    <StoreProvider value={store.actions}>
      <Shell {...store} />
    </StoreProvider>
  );
}

/** The popover, or the settings window when the URL asks for it. */
function Shell({
  snapshot,
  error,
  notice,
  dismissNotice,
  reload,
  run,
}: ReturnType<typeof useSnapshotStore>) {
  const isSettingsWindow =
    typeof window !== "undefined" &&
    new URLSearchParams(window.location.search).get("window") === "settings";

  const [settingsTab, setSettingsTab] = useState<SettingsTab>("general");
  const [selectedAccessory, setSelectedAccessory] = useState<AccessoryKey | null>(null);
  const [inlineSettingsOpen, setInlineSettingsOpen] = useState(false);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const popoverRootRef = useRef<HTMLElement | null>(null);
  const lastPopoverHeightRef = useRef<number>(0);

  // Live 1-second tick only while timed caffeine is active
  useEffect(() => {
    if (!snapshot?.caffeine.isActive || snapshot.caffeine.endsAtMs === null) {
      return;
    }
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [snapshot?.caffeine.isActive, snapshot?.caffeine.endsAtMs]);

  // Listen for `navigate-settings` event sent by `open_settings` Tauri command
  useEffect(() => {
    if (!isSettingsWindow || !isTauriRuntime()) return;
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    void listen<{ tab?: string; accessory?: string | null }>("navigate-settings", (ev) => {
      const t = ev.payload.tab;
      if (t === "general" || t === "displays" || t === "accessories" || t === "about") {
        setSettingsTab(t);
      }
      // The payload comes from outside the app's types, so an unknown key is ignored.
      if (isAccessoryKey(ev.payload.accessory)) {
        setSelectedAccessory(ev.payload.accessory);
      }
      void reload();
    }).then((fn) => {
      // Guard: the effect may have been cleaned up before the listener was registered.
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [isSettingsWindow, reload]);

  const hasSnapshot = snapshot !== null;

  // Auto-size the frameless 340px popover ONLY when its actual pixel height changes
  useEffect(() => {
    if (isSettingsWindow || !isTauriRuntime() || !hasSnapshot) return;
    const el = popoverRootRef.current;
    if (!el) return;
    const updateSize = () => {
      const h = Math.ceil(el.getBoundingClientRect().height);
      if (h > 40 && h !== lastPopoverHeightRef.current) {
        lastPopoverHeightRef.current = h;
        void run(aeronApi.resizePopover(h));
      }
    };
    updateSize();
    const observer = new ResizeObserver(updateSize);
    observer.observe(el);
    return () => observer.disconnect();
  }, [isSettingsWindow, hasSnapshot, run]);

  const openSettingsTarget = (tab: SettingsTab = "general", accessory?: AccessoryKey) => {
    if (isTauriRuntime()) {
      void run(aeronApi.openSettings(tab, accessory));
    } else {
      setSettingsTab(tab);
      if (accessory) setSelectedAccessory(accessory);
      setInlineSettingsOpen(true);
    }
  };

  if (error && !snapshot) {
    return (
      <main className="aeron-popover-surface w-[340px] p-[18px] text-[12px] text-[#ff453a]">
        <p className="font-semibold">Unable to reach AeronTools backend</p>
        <p className="mt-1.5 text-white/55">{error}</p>
      </main>
    );
  }

  if (!snapshot) {
    return (
      <main className="aeron-popover-surface flex h-[200px] w-[340px] items-center justify-center p-[18px] text-[12px] text-white/45">
        Loading Aeron Tools…
      </main>
    );
  }

  if (isSettingsWindow || inlineSettingsOpen) {
    return (
      <SettingsView
        snapshot={snapshot}
        initialTab={settingsTab}
        initialAccessory={selectedAccessory}
        banner={notice && <StatusBanner notice={notice} onDismiss={dismissNotice} />}
      />
    );
  }

  const prefs = snapshot.preferences;
  const externalDisplays = snapshot.displays.filter((d) => !d.isBuiltin);
  const hasExternalDisplays = externalDisplays.length > 0;

  return (
    <main
      ref={popoverRootRef}
      className="aeron-popover-surface w-[340px] space-y-[13px] p-[18px]"
    >
      <StatusBanner notice={notice} onDismiss={dismissNotice} />

      {/* Header Bar */}
      <HeaderBar
        caffeine={snapshot.caffeine}
        hasExternalDisplays={hasExternalDisplays}
        onOpenSettings={() => openSettingsTarget("general")}
      />

      {/* External Displays Only (no internal monitor card) */}
      {externalDisplays.map((display) => (
        <DisplayCard
          key={display.id}
          display={display}
          showInputSwitching={prefs.showInputSwitching}
        />
      ))}

      {/* Connected Accessories (compact cards; click opens Settings to that device) */}
      {prefs.showAccessoriesCard && (
        <AccessoriesSection
          accessories={snapshot.accessories}
          onOpenAccessory={(key) => openSettingsTarget("accessories", key)}
        />
      )}

      {/* Power & Battery */}
      {prefs.showWattageMeter && (
        <WattageCard
          wattage={snapshot.wattage}
          showBatteryHealth={prefs.showBatteryHealth}
        />
      )}

      {/* Thermals */}
      {prefs.showThermals && <ThermalsCard thermals={snapshot.thermals} />}

      {/* Active Status Footer (only shown while Caffeine is active) */}
      {snapshot.caffeine.isActive && (
        <footer className="px-[4px] pt-[2px]">
          <div className="flex items-center gap-[6px] text-[11px] font-medium text-[#ff9f0a]">
            <Coffee className="h-[12.5px] w-[12.5px]" strokeWidth={2.2} />
            <span>
              {snapshot.caffeine.endsAtMs !== null
                ? `Awake for ${formatCountdown(snapshot.caffeine.endsAtMs, nowMs)}`
                : "Awake until turned off"}
            </span>
          </div>
        </footer>
      )}
    </main>
  );
}
