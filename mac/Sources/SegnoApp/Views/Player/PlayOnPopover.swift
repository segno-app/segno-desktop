import SegnoClient
import SwiftUI

/// Where the music can play (REQ-CON-08): this Mac, then the other devices. A click moves it there. No volume: that is this
/// Mac's only.
struct PlayOnPopover: View {
  @Environment(Music.self) private var music
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    let players = music.players
    VStack(alignment: .leading, spacing: 0) {
      PopoverTitle(title: "Play On")
      PopoverList(rows: players.count, rowHeight: 40) { id in
        players.first { $0.id == id }.map(choose)
      } content: {
        ForEach(players, id: \.id) { device in
          PlayOnRow(
            device: device, isOwn: music.isOwn(device), status: status(of: device),
            isMovingHere: music.live?.movingToId == device.id
          ) { choose(device) }
        }
      }
    }
    .frame(width: 300)
    // Not what the capsule sets for itself.
    .font(.body)
    .foregroundStyle(.primary)
  }

  private func choose(_ device: Device) {
    dismiss()
    if !device.isHolder { music.move(to: device) }
  }

  /// This Mac's row has only its check.
  private func status(of device: Device) -> String? {
    guard device.isHolder, !music.isOwn(device) else { return nil }
    guard music.plays else { return "Paused" }
    guard let album = music.now?.albumName, !album.isEmpty else { return "Playing" }
    return "Playing \(album)"
  }
}

private struct PlayOnRow: View {
  let device: Device
  let isOwn: Bool
  let status: String?
  let isMovingHere: Bool
  let action: () -> Void

  var body: some View {
    let name = isOwn ? "This Mac" : Words.name(ofDevice: device.name)
    PopoverRow(action: action) {
      HStack(spacing: 10) {
        // As the AirPlay menu marks the output that is chosen.
        Image(systemName: DeviceBadge.glyph(isOwn ? ThisMac.kind : device.kind))
          .font(.system(size: 12, weight: .medium))
          .foregroundStyle(device.isHolder ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
          .frame(width: 26, height: 26)
          .background(device.isHolder ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary), in: .circle)
        VStack(alignment: .leading, spacing: 1) {
          Text(name).lineLimit(1)
          if let status { Text(status).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
        }
        Spacer(minLength: 8)
        if isMovingHere {
          ProgressView().controlSize(.small)
        } else if device.isHolder {
          Image(systemName: "checkmark").fontWeight(.semibold)
        }
      }
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(name)
    .accessibilityValue(status ?? "")
    .accessibilityAddTraits(device.isHolder ? [.isButton, .isSelected] : .isButton)
  }
}
