import SegnoClient
import SwiftUI

/// The DJ in the toolbar. While one plays, or is about to, the button has its name.
struct DJButton: View {
  static let symbol = "dot.radiowaves.left.and.right"

  @Environment(Music.self) private var music
  /// Else it is in the tooltip.
  var showsName = true
  @State private var showsStations = false

  var body: some View {
    let name = music.stationID.flatMap(music.stationName)
    Button {
      showsStations.toggle()
    } label: {
      let icon = Group {
        if music.player.startsStation != nil {
          ProgressView().controlSize(.mini)
        } else {
          Image(systemName: Self.symbol).toolbarSymbol()
        }
      }
      if let name, showsName {
        // The tooltip has all of a long one.
        Label {
          Text(name).lineLimit(1).frame(maxWidth: 150)
        } icon: {
          icon
        }.labelStyle(.titleAndIcon)
      } else {
        Label {
          Text("DJ")
        } icon: {
          icon
        }
      }
    }
    .help(name.map { "DJ: \($0)" } ?? "DJ")
    .accessibilityLabel(Self.words(station: name))
    .popover(isPresented: $showsStations, arrowEdge: .bottom) { DJPopover() }
  }

  /// "DJ, Liked".
  static func words(station name: String?) -> String { name.map { "DJ, \($0)" } ?? "DJ" }
}

/// The DJs. A click goes on with one where it was, or starts it.
private struct DJPopover: View {
  private static let none = "Nothing to play from the DJ right now"

  @Environment(Music.self) private var music
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    let stations = music.player.stations.value ?? []
    VStack(alignment: .leading, spacing: 0) {
      PopoverTitle(title: "DJ", line: "Let Segno's DJ pick your music, one album at a time.")
      if stations.isEmpty {
        Group {
          if let words = music.player.stations.failure ?? music.player.stations.value.map({ _ in Self.none }) {
            Text(words).foregroundStyle(.secondary)
          } else {
            ProgressView().controlSize(.small)
          }
        }
        .frame(maxWidth: .infinity, minHeight: 64)
      } else {
        PopoverList(rows: stations.count, rowHeight: 48) { id in
          stations.first { $0.id == id }.map(choose)
        } content: {
          ForEach(stations, id: \.id) { station in
            StationRow(
              station: station, starts: music.player.startsStation == station.id,
              isRunning: music.live?.queue?.station == station.id
            ) { choose(station) }
          }
        }
      }
    }
    .frame(width: 350)
    .task { await music.readStations() }
  }

  private func choose(_ station: Station) {
    guard station.albumCount > 0, music.player.startsStation != station.id else { return }
    dismiss()
    music.choose(station)
  }
}

private struct StationRow: View {
  @Environment(Theme.self) private var theme
  let station: Station
  let starts: Bool
  let isRunning: Bool
  let action: () -> Void

  var body: some View {
    PopoverRow(action: action) {
      HStack(spacing: 10) {
        Image(systemName: Self.symbol(station.icon))
          .font(.system(size: 13, weight: .medium))
          .foregroundStyle(isRunning ? AnyShapeStyle(theme.fill) : AnyShapeStyle(.secondary))
          .frame(width: 28, height: 28)
          .background(.quaternary, in: .rect(cornerRadius: 6))
        VStack(alignment: .leading, spacing: 1) {
          Text(station.name)
            .fontWeight(.medium)
            .foregroundStyle(isRunning ? AnyShapeStyle(theme.text) : AnyShapeStyle(.primary))
          if !station.summary.isEmpty {
            Text(station.summary).font(.caption).foregroundStyle(.secondary).lineLimit(1)
          }
        }
        Spacer(minLength: 8)
        Group {
          if starts {
            ProgressView().controlSize(.small)
          } else if isRunning {
            Image(systemName: "checkmark").fontWeight(.semibold)
          }
        }
        .frame(width: 20, alignment: .trailing)
      }
    }
    .help(station.description)
    // It has nothing to play (§10.1).
    .disabled(station.albumCount == 0 || starts)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(station.name)
    .accessibilityAddTraits(isRunning ? [.isButton, .isSelected] : .isButton)
  }

  /// Segno's word for a DJ's icon (§10.1).
  static func symbol(_ icon: String) -> String {
    switch icon {
    case "sparkle": "sparkles"
    case "heart", "leaf", "bolt": icon
    default: DJButton.symbol
    }
  }
}
