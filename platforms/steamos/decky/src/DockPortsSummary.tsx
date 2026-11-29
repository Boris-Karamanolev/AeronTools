import { PanelSectionRow } from "@decky/ui";
import type { DockLayout } from "../../../../ui/src/types";

/** One line per dock port: what's attached, or empty. */
export function DockPortsSummary({ layout, hasEthernet }: { layout: DockLayout; hasEthernet?: boolean }) {
  const occupied = [...layout.thunderbolt, ...layout.usbA].filter((p) => p.devices.length > 0);
  const ethLabel = hasEthernet
    ? layout.ethernetInterface && layout.ethernetLinkActive
      ? `Ethernet: ${layout.ethernetInterface}`
      : "Ethernet: Disconnected"
    : null;

  return (
    <PanelSectionRow>
      <div style={{ fontSize: "12px", opacity: 0.85, lineHeight: 1.45 }}>
        {occupied.length === 0 ? (
          <div>No devices plugged into dock ports</div>
        ) : (
          occupied.map((port) => (
            <div key={port.id}>
              <strong>{port.title}:</strong> {port.devices.map((d) => d.name).join(", ")}
            </div>
          ))
        )}
        {ethLabel && <div style={{ opacity: 0.75 }}>{ethLabel}</div>}
      </div>
    </PanelSectionRow>
  );
}
