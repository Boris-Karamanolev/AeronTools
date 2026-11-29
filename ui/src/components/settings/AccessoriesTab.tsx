import { RefreshCw } from "lucide-react";
import { aeronApi } from "../../api";
import { useRun } from "../../snapshotStore";
import { formatConnectionLabel } from "../AccessoriesSection";
import { LabeledRow, MacStepper, MacToggle, SettingsSection, StatusDot } from "../SettingsPrimitives";
import { ACCESSORIES } from "./accessoryCatalog";
import type { SettingsPageProps } from "./pageProps";

/** The accessory picker, the selected accessory's status and settings, and battery alerts. */
export function AccessoriesTab(page: SettingsPageProps) {
  const { prefs, caps, acc, setPref, selectedAcc, setSelectedAcc, setUserPickedAcc } = page;
  const run = useRun();
  const accessoryCatalog = ACCESSORIES.map((entry) => {
    const state = acc[entry.key];
    const wireless = "batteryPercent" in state ? state : null;
    return {
      ...entry,
      fullName: state.name,
      connected: state.connected,
      // Docks don't report a link; they only connect over Thunderbolt.
      connection: wireless ? wireless.connection : state.connected ? "thunderbolt" : null,
      batteryPercent: wireless ? wireless.batteryPercent : null,
      isCharging: wireless ? wireless.isCharging : false,
    };
  });

  const selectedItem = accessoryCatalog.find((c) => c.key === selectedAcc);
  const activeCatalogItem = selectedItem ?? accessoryCatalog[0];
  const SelectedPage = selectedItem?.page;

  return (
    <div className="mx-auto max-w-[544px] space-y-6">
      {/* Accessory Tile Strip */}
      <div className="flex items-center gap-2">
        <div className="no-scrollbar flex flex-1 items-start gap-[6px] overflow-x-auto py-1">
          {accessoryCatalog.map((item) => {
            const selected = selectedAcc === item.key;
            return (
              <button
                key={item.key}
                type="button"
                onClick={() => { setUserPickedAcc(true); setSelectedAcc(item.key); }}
                title={
                  item.connected
                    ? `${item.fullName} · Connected`
                    : `${item.shortName} · Not connected`
                }
                className={`group flex w-[72px] shrink-0 flex-col items-center gap-[5px] transition-opacity ${
                  item.connected
                    ? "opacity-100"
                    : selected
                      ? "opacity-85"
                      : "opacity-45 hover:opacity-75"
                }`}
              >
                <div
                  className={`flex h-[42px] w-[60px] items-center justify-center rounded-[10px] border transition-all ${
                    selected
                      ? "border-[#0a84ff] bg-[#0a84ff]/[0.16] text-[#0a84ff] shadow-[0_0_0_1px_rgba(10,132,255,0.35)]"
                      : "border-white/[0.1] bg-white/[0.05] text-white/85 group-hover:border-white/[0.18] group-hover:bg-white/[0.08]"
                  }`}
                >
                  <item.icon className="h-[19px] w-[19px]" strokeWidth={1.65} />
                </div>
                <div className="flex max-w-[72px] items-center gap-[4px]">
                  <StatusDot isActive={item.connected} />
                  <span
                    className={`truncate text-[10.5px] leading-tight ${
                      selected ? "font-semibold text-white" : "font-normal text-white/75"
                    }`}
                  >
                    {item.shortName}
                  </span>
                </div>
              </button>
            );
          })}
        </div>

        <button
          type="button"
          onClick={() => void run(aeronApi.refreshAll())}
          title="Rescan HID & USB devices"
          className="aeron-btn !h-[30px] !w-[30px] shrink-0 self-start !mt-[7px] !p-0"
        >
          <RefreshCw className="h-[13px] w-[13px]" />
        </button>
      </div>

      {/* Shared Device Status Section */}
      <SettingsSection
        title="Device"
        footer={
          activeCatalogItem.connected
            ? undefined
            : `Not connected right now. Controls below are disabled until ${activeCatalogItem.shortName} connects.`
        }
      >
        <div className="flex items-center justify-between px-3.5 py-2.5">
          <div className="flex items-center gap-2">
            <StatusDot isActive={activeCatalogItem.connected} />
            <span className="text-[13px] font-semibold text-white/95">
              {activeCatalogItem.fullName}
            </span>
          </div>
          <span
            className={`rounded-full px-2 py-[2px] text-[10.5px] font-medium ${
              activeCatalogItem.connected
                ? "bg-[#30d158]/[0.16] text-[#30d158]"
                : "bg-white/[0.07] text-white/45"
            }`}
          >
            {activeCatalogItem.connected ? "Connected" : "Offline"}
          </span>
        </div>

        <LabeledRow title="Connection">
          <span className="text-[12px] text-white/65">
            {activeCatalogItem.connected
              ? formatConnectionLabel(activeCatalogItem.connection)
              : "Not connected"}
          </span>
        </LabeledRow>

        {activeCatalogItem.batteryPercent !== null && (
          <LabeledRow title="Battery">
            <span className="font-mono-tabular text-[12px] text-white/80">
              {activeCatalogItem.isCharging
                ? `${activeCatalogItem.batteryPercent}% · Charging`
                : `${activeCatalogItem.batteryPercent}%`}
            </span>
          </LabeledRow>
        )}
      </SettingsSection>

      {/* Device-specific controls: fully grayed out and non-interactive when disconnected */}
      <fieldset
        disabled={!activeCatalogItem.connected}
        aria-disabled={!activeCatalogItem.connected}
        className={
          activeCatalogItem.connected
            ? "m-0 min-w-0 space-y-6 border-0 p-0 transition-opacity"
            : "pointer-events-none m-0 min-w-0 select-none space-y-6 border-0 p-0 opacity-35 grayscale saturate-0 transition-opacity"
        }
      >
        {SelectedPage && <SelectedPage {...page} />}
      </fieldset>

      {/* Shared Battery Alerts Section */}
      {activeCatalogItem.hasBattery && caps.supportsBatteryAlerts && (
        <SettingsSection
          title="Battery"
          footer="Applies to every battery-powered accessory. You're notified once per discharge cycle."
        >
          <LabeledRow title="Low battery notification">
            <MacToggle
              checked={prefs.lowBatteryAlertEnabled}
              onChange={(v) => setPref("lowBatteryAlertEnabled", v)}
            />
          </LabeledRow>
          <LabeledRow
            title="Notify at or below"
            disabled={!prefs.lowBatteryAlertEnabled}
          >
            <MacStepper
              value={prefs.lowBatteryThreshold}
              min={5}
              max={50}
              step={5}
              disabled={!prefs.lowBatteryAlertEnabled}
              format={(v) => `${v}%`}
              onChange={(v) => setPref("lowBatteryThreshold", v)}
            />
          </LabeledRow>
        </SettingsSection>
      )}
    </div>
  );
}
