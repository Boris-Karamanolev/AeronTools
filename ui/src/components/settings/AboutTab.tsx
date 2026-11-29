import { StatusDot } from "../SettingsPrimitives";
import type { SettingsPageProps } from "./pageProps";

/** App name, version and platform. */
export function AboutTab({ snapshot }: SettingsPageProps) {
  return (
    <div className="mx-auto flex h-full max-w-[420px] flex-col items-center justify-center py-8 text-center">
      {/* Official Aeron Tools macOS app icon */}
      <img
        src="/app-icon.png"
        alt="Aeron Tools"
        draggable={false}
        className="mb-5 h-[92px] w-[92px] select-none drop-shadow-[0_12px_28px_rgba(0,0,0,0.5)]"
      />

      <h2 className="text-[20px] font-bold tracking-[-0.02em] text-white/95">Aeron Tools</h2>
      <p className="mt-1 text-[11.5px] font-medium text-white/45">
        Cross-Platform Edition · Version {__APP_VERSION__}
      </p>
      <p className="mt-4 max-w-[340px] text-[12px] leading-relaxed text-white/60">
        Hardware DDC/CI monitor brightness, volume &amp; input switching, Logitech &amp;
        Keychron HID accessories, Razer &amp; Satechi Thunderbolt docks, Game Mode, Caffeine,
        and live power &amp; thermal telemetry.
      </p>
      <div className="mt-5 inline-flex items-center gap-2 rounded-full border border-white/[0.1] bg-white/[0.04] px-3 py-1 text-[11px] text-white/60">
        <StatusDot isActive={true} />
        <span>
          {snapshot.platform}
          {snapshot.isSteamos ? " · SteamOS" : ""} · {snapshot.gameMode.backendName}
        </span>
      </div>
      <p className="mt-7 text-[10.5px] text-white/30">© 2026 Aeron Labs</p>
    </div>
  );
}
