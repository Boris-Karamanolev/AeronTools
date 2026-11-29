import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { DockPortsView } from "../src/components/DockPortsView";
import type { DockLayout } from "../src/types";
import { makeSnapshot } from "./fixtures";

const razerPorts = (patch: Partial<DockLayout> = {}): DockLayout => ({
  ...makeSnapshot().accessories.razerDock.ports,
  ...patch,
});

const ethernetJack = () => screen.getByRole("button", { name: /^—$|^enp7s0$/ });

describe("DockPortsView", () => {
  describe("Ethernet port", () => {
    it.each([
      ["false", false],
      ["missing", undefined],
      ["null", null],
    ])("is empty when ethernetLinkActive is %s", (_label, ethernetLinkActive) => {
      render(<DockPortsView layout={razerPorts({ ethernetLinkActive })} hasEthernet />);
      const jack = ethernetJack();
      expect(jack).toHaveAttribute("title", "Ethernet: no cable connected");
      expect(jack).toHaveTextContent("—");
      expect(screen.queryByText("Interface enp7s0")).not.toBeInTheDocument();
    });

    it("is occupied when ethernetLinkActive is true", () => {
      render(<DockPortsView layout={razerPorts({ ethernetLinkActive: true })} hasEthernet />);
      const jack = ethernetJack();
      expect(jack).toHaveAttribute("title", "Ethernet (enp7s0)");
      expect(jack).toHaveTextContent("enp7s0");
      expect(screen.getByText("Interface enp7s0")).toBeInTheDocument();
    });

    it("says no interface is detected when an empty jack is selected", () => {
      render(<DockPortsView layout={razerPorts({ ethernetLinkActive: false })} hasEthernet />);
      fireEvent.click(ethernetJack());
      expect(screen.getByText("No Ethernet interface detected.")).toBeInTheDocument();
    });

    it("is not drawn for a hub without an Ethernet adapter", () => {
      render(<DockPortsView layout={makeSnapshot().accessories.satechiHub.ports} />);
      expect(screen.queryByText("Ethernet")).not.toBeInTheDocument();
    });
  });

  it("lists the attached devices and filters by port", () => {
    render(<DockPortsView layout={razerPorts({ ethernetLinkActive: false })} hasEthernet />);
    expect(screen.getByText("LG UltraFine 5K")).toBeInTheDocument();
    expect(screen.getByText("Logi Bolt Receiver")).toBeInTheDocument();

    fireEvent.click(screen.getByTitle("Thunderbolt 2: empty"));
    expect(screen.getByText("Nothing is plugged into Thunderbolt 2.")).toBeInTheDocument();
    expect(screen.queryByText("LG UltraFine 5K")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Show all" }));
    expect(screen.getByText("LG UltraFine 5K")).toBeInTheDocument();
  });

  it("says nothing is plugged in when every port is empty", () => {
    render(<DockPortsView layout={makeSnapshot().accessories.satechiHub.ports} />);
    expect(screen.getByText("Nothing is plugged in.")).toBeInTheDocument();
  });
});
