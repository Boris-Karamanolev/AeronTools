import { PanelSection } from "@decky/ui";
import { DockPortsSummary } from "../DockPortsSummary";
import type { SectionProps } from "./SectionProps";

/** Satechi hub: ports. */
export function SatechiHubSection({ state }: SectionProps) {
  const acc = state.accessories;

  return (
    <PanelSection title={acc.satechiHub.name}>
      <DockPortsSummary layout={acc.satechiHub.ports} />
    </PanelSection>
  );
}
