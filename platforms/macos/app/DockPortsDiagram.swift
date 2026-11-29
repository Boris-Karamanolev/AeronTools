import SwiftUI

struct CoreDockPortsDiagram: View {
    let layout: CoreDockLayout
    /// Razer always shows the Ethernet jack. Satechi shows it only when an interface is present.
    var showsEthernetSlot: Bool

    @State private var selectedID: String?

    private var showEthernet: Bool { showsEthernetSlot || layout.ethernetInterface != nil }
    /// The dock's adapter is always there; only a live link means a cable is plugged in.
    private var ethernetLinked: Bool { layout.ethernetInterface != nil && layout.ethernetLinkActive == true }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 18) {
                if !layout.thunderbolt.isEmpty {
                    VStack(spacing: 4) {
                        HStack(spacing: 4) {
                            portMark(occupied: layout.isPresent, selected: false, kind: .thunderbolt, caption: "Host")
                            ForEach(layout.thunderbolt, id: \.id) { port in
                                portButton(port)
                            }
                        }
                        Text("Thunderbolt 4").font(.caption2).foregroundStyle(.secondary)
                    }
                }
                if !layout.usbA.isEmpty {
                    VStack(spacing: 4) {
                        HStack(spacing: 4) {
                            ForEach(layout.usbA, id: \.id) { port in
                                portButton(port)
                            }
                        }
                        Text("USB-A").font(.caption2).foregroundStyle(.secondary)
                    }
                }
                if showEthernet {
                    VStack(spacing: 4) {
                        ethernetButton
                        Text("Ethernet").font(.caption2).foregroundStyle(.secondary)
                    }
                }
            }
            .frame(maxWidth: .infinity)
            deviceList
        }
    }

    private func portButton(_ port: CoreDockPort) -> some View {
        let occupied = !port.devices.isEmpty
        let selected = selectedID == port.id
        return Button {
            selectedID = selected ? nil : port.id
        } label: {
            portMark(occupied: occupied, selected: selected, kind: port.kind, caption: "\(port.number)")
        }
        .buttonStyle(.plain)
        .help(occupied ? "\(port.title): \(port.devices.map(\.name).joined(separator: ", "))" : "\(port.title): empty")
    }

    private var ethernetButton: some View {
        let occupied = ethernetLinked
        let selected = selectedID == "ethernet"
        return Button {
            selectedID = selected ? nil : "ethernet"
        } label: {
            portMark(occupied: occupied, selected: selected, kind: .usbA, caption: occupied ? (layout.ethernetInterface ?? "Link") : "—", ethernet: true)
        }
        .buttonStyle(.plain)
    }

    private func portMark(occupied: Bool, selected: Bool, kind: CoreDockPortKind, caption: String, ethernet: Bool = false) -> some View {
        VStack(spacing: 2) {
            Group {
                if ethernet {
                    RoundedRectangle(cornerRadius: 2)
                        .strokeBorder(occupied ? Color.green : Color.secondary.opacity(0.5), lineWidth: selected ? 2 : 1)
                        .background(RoundedRectangle(cornerRadius: 2).fill(occupied ? Color.green.opacity(selected ? 0.45 : 0.25) : Color.primary.opacity(0.04)))
                        .frame(width: 22, height: 16)
                } else if kind == .thunderbolt {
                    Capsule()
                        .strokeBorder(occupied || selected ? Color.accentColor : Color.secondary.opacity(0.5), lineWidth: selected ? 2 : 1)
                        .background(Capsule().fill(occupied ? Color.accentColor.opacity(selected ? 0.45 : 0.28) : Color.primary.opacity(0.04)))
                        .frame(width: 26, height: 14)
                } else {
                    RoundedRectangle(cornerRadius: 2)
                        .strokeBorder(occupied || selected ? Color.accentColor : Color.secondary.opacity(0.5), lineWidth: selected ? 2 : 1)
                        .background(RoundedRectangle(cornerRadius: 2).fill(occupied ? Color.accentColor.opacity(selected ? 0.45 : 0.28) : Color.primary.opacity(0.04)))
                        .frame(width: 28, height: 14)
                }
            }
            Text(caption).font(.system(size: 9)).foregroundStyle(.secondary)
        }
        .padding(2)
        .background(selected ? Color.accentColor.opacity(0.15) : Color.clear, in: RoundedRectangle(cornerRadius: 5))
    }

    @ViewBuilder
    private var deviceList: some View {
        let ports = (layout.thunderbolt + layout.usbA).filter { port in
            if let selectedID, selectedID != "ethernet" { return port.id == selectedID }
            return selectedID == nil && !port.devices.isEmpty
        }
        let showEthernetRow = ethernetLinked && (selectedID == nil || selectedID == "ethernet")
        if ports.allSatisfy(\.devices.isEmpty) && !showEthernetRow {
            Text(emptyCaption).font(.caption).foregroundStyle(.secondary)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(ports, id: \.id) { port in
                    ForEach(port.devices, id: \.id) { device in
                        HStack(spacing: 8) {
                            Image(systemName: dockSymbol(device.icon))
                                .frame(width: 16)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(device.name).font(.caption)
                                Text(device.detail.isEmpty ? port.title : "\(port.title) · \(device.detail)")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                if showEthernetRow, let interface = layout.ethernetInterface {
                    HStack(spacing: 8) {
                        Image(systemName: "network").foregroundStyle(.green).frame(width: 16)
                        VStack(alignment: .leading, spacing: 1) {
                            Text("Ethernet").font(.caption)
                            Text("Interface \(interface)").font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
    }

    private var emptyCaption: String {
        if selectedID == "ethernet" {
            return layout.ethernetInterface == nil ? "No Ethernet interface detected." : "Ethernet: no cable connected."
        }
        if let selectedID, let port = (layout.thunderbolt + layout.usbA).first(where: { $0.id == selectedID }) {
            return "Nothing is plugged into \(port.title)."
        }
        return "Nothing is plugged in."
    }
}

func dockSymbol(_ icon: String) -> String {
    switch icon {
    case "display": "display"
    case "wireless": "dot.radiowaves.left.and.right"
    case "keyboard": "keyboard"
    case "mouse": "computermouse"
    case "light": "lightbulb"
    case "storage": "externaldrive"
    case "audio": "speaker.wave.2"
    case "camera": "camera"
    case "gamepad": "gamecontroller"
    case "headphones": "headphones"
    case "mic": "mic"
    case "hub": "cable.connector"
    case "thunderbolt": "bolt.fill"
    case "ethernet": "network"
    default: "cable.connector"
    }
}
