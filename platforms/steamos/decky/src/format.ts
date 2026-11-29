// One copy for the desktop app and this panel, so the labels can't drift apart.
export {
  DEFAULT_RAZER_LIGHTING,
  RAZER_MODE_LABELS,
  RGB_EFFECT_LABELS,
  formatRateHz,
} from "../../../../ui/src/accessoryFormat";

// Labels, defaults and formatters shared by the panel sections.

export function formatBatterySubtitle(
  batteryPercent: number | null,
  isCharging: boolean,
  connection: string | null
): string {
  const parts: string[] = [];
  if (batteryPercent !== null) {
    parts.push(isCharging ? `${batteryPercent}% (Charging)` : `${batteryPercent}%`);
  }
  if (connection) {
    parts.push(connection);
  }
  return parts.join(" · ");
}
