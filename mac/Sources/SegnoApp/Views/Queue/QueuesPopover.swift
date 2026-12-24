import SegnoClient
import SwiftUI

/// Queues in the toolbar (REQ-QUE-05).
struct QueuesButton: View {
  @State private var showsQueues = false

  var body: some View {
    Button {
      showsQueues.toggle()
    } label: {
      Label {
        Text("Queues")
      } icon: {
        Image(systemName: "square.3.layers.3d").toolbarSymbol()
      }
    }
    .help("Queues")
    .popover(isPresented: $showsQueues, arrowEdge: .bottom) { QueuesPopover() }
  }
}

/// The earlier queues, each to go on where it was, over New Queue and Save Queue as Playlist.
private struct QueuesPopover: View {
  private enum Item: String {
    case new, save
  }

  @Environment(Music.self) private var music
  @Environment(QueueColumn.self) private var column
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    let queues = music.queues ?? []
    let own = music.account.deviceID
    // This Mac from the press on, also before Segno has agreed.
    let holder = music.live?.queue?.holderId.flatMap { id in music.live?.devices.first { $0.id == id } }
    let player =
      music.live?.here != nil
      ? Writer(deviceId: own, deviceName: "", kind: nil)
      : holder.map { Writer(deviceId: $0.id, deviceName: $0.name, kind: $0.kind) }
    VStack(alignment: .leading, spacing: 0) {
      PopoverTitle(title: "Queues")
      if !queues.isEmpty {
        PopoverList(rows: queues.count, rowHeight: EarlierQueueRow.height, mostRows: 7) { id in
          queues.first { $0.id == id }.map(choose)
        } content: {
          ForEach(queues, id: \.id) { queue in
            let isLive = queue.id == music.live?.queue?.id
            EarlierQueueRow(
              queue: queue, isLive: isLive, isPlaying: music.isPlaying(queue),
              device: ((isLive ? player : nil) ?? queue.playedBy).map { DeviceBadge($0, thisDevice: own) },
              now: .currentMinute
            ) { choose(queue) }
          }
        }
        Divider().padding(.horizontal, 16)
      }
      PopoverList(rows: 2, rowHeight: 26, takesFocus: queues.isEmpty) { id in
        Item(rawValue: id).map(choose)
      } content: {
        MenuRow(title: "New Queue", symbol: "plus", keys: "⌘⌫") { choose(.new) }
          .disabled(!music.canStartQueue)
          .tag(Item.new.rawValue)
        MenuRow(title: "Save Queue as Playlist…", symbol: "list.bullet", keys: "⌘S") { choose(.save) }
          .disabled(music.queue.isEmpty)
          .tag(Item.save.rawValue)
      }
    }
    .frame(width: 380)
  }

  private func choose(_ queue: EarlierQueue) {
    dismiss()
    music.choose(queue)
  }

  private func choose(_ item: Item) {
    switch item {
    case .new:
      guard music.canStartQueue else { return }
      dismiss()
      music.startQueue()
    case .save:
      guard let queue = SaveQueue(music) else { return }
      dismiss()
      column.saves = queue
    }
  }
}

/// As a menu's item: symbol, title, and its keys at the end.
private struct MenuRow: View {
  let title: String
  let symbol: String
  let keys: String
  let action: () -> Void

  var body: some View {
    PopoverRow(action: action) {
      HStack(spacing: 8) {
        Label(title, systemImage: symbol)
        Spacer(minLength: 8)
        Text(keys).foregroundStyle(.secondary)
      }
    }
  }
}

/// Name over device and time in a column of its own, then the covers up to the popover's edge. The state is drawn, not
/// written.
private struct EarlierQueueRow: View {
  static let height: CGFloat = 52

  @Environment(Theme.self) private var theme
  let queue: EarlierQueue
  let isLive: Bool
  let isPlaying: Bool
  let device: DeviceBadge?
  let now: Date
  let action: () -> Void

  var body: some View {
    let title = queue.title.isEmpty ? "Queue" : queue.title
    let time = isPlaying ? "now" : QueueFacts.time(queue.playedAt, now: now)
    PopoverRow(action: action) {
      HStack(spacing: 10) {
        VStack(alignment: .leading, spacing: 2) {
          HStack(spacing: 5) {
            if isPlaying {
              Image(systemName: device.flatMap { $0.isThis ? nil : $0.glyph } ?? "speaker.fill").font(.caption)
            }
            Text(title).fontWeight(.medium).lineLimit(1)
          }
          .foregroundStyle(isPlaying ? AnyShapeStyle(theme.text) : AnyShapeStyle(.primary))
          HStack(spacing: 5) {
            // The mark of a queue that plays shows it already.
            if let device, !isPlaying { Image(systemName: device.glyph).frame(minWidth: 17) }
            Text(time ?? "").lineLimit(1)
          }
          .font(.callout)
          .foregroundStyle(.secondary)
          .contentShape(.rect)
          .help(device?.name ?? "")
        }
        .frame(width: 150, alignment: .leading)
        QueueCovers(queue: queue).padding(.trailing, -6)
      }
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(title)
    .accessibilityValue(QueueFacts.spoken(queue, isPlaying: isPlaying, device: device?.name, time: time))
    .accessibilityAddTraits(isLive ? [.isButton, .isSelected] : .isButton)
    .accessibilityAction(.default, action)
  }
}

/// A queue's albums: played ones dimmed, a ring around the one it goes on in and a bar under it,
/// fading out where more follow. Which ones there is room for is the core's to say.
private struct QueueCovers: View {
  private static let side: CGFloat = 30
  /// How far the ring stands around its cover, and the bar's end below it.
  private static let ring: CGFloat = 1.5
  private static let bar: CGFloat = 6

  let queue: EarlierQueue

  var body: some View {
    let isAlone = queue.albums.count == 1
    HStack(spacing: 4) {
      ForEach(Array(queue.albums.enumerated()), id: \.offset) { index, album in
        CoverView(cover: album.cover, size: Self.side, width: .small)
          .opacity(album.played ? 0.38 : 1)
          .overlay {
            if album.resume != nil, !isAlone {
              RoundedRectangle(cornerRadius: 5.5, style: .continuous)
                .strokeBorder(.white.opacity(0.85), lineWidth: Self.ring)
                .padding(-Self.ring)
            }
          }
          .overlay(alignment: .bottom) {
            // Under a single song it would always be empty.
            if let part = album.resume, album.songCount > 1 { ResumeBar(part: part).offset(y: Self.bar) }
          }
          .contentShape(.rect)
          .help(QueueFacts.cover(index, of: queue))
      }
    }
    .fixedSize()
    .frame(minWidth: 0, maxWidth: .infinity, minHeight: Self.side, maxHeight: Self.side, alignment: .leading)
    .mask {
      HStack(spacing: 0) {
        if queue.cutBefore {
          LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(width: 20)
        }
        Color.black
        if queue.cutAfter {
          LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: Self.side)
        }
      }
      // Room for the ring, also at an end that is whole, and for the bar.
      .padding(.top, -Self.ring)
      .padding(.bottom, -Self.bar)
      .padding(.leading, queue.cutBefore ? 0 : -Self.ring)
      .padding(.trailing, queue.cutAfter ? 0 : -Self.ring)
    }
    .help(QueueFacts.cut(queue) ?? "")
  }
}

/// How much of the album's songs were played.
private struct ResumeBar: View {
  let part: Double

  var body: some View {
    Capsule().fill(.white.opacity(0.16))
      .overlay(alignment: .leading) {
        Capsule().fill(.white.opacity(0.82)).scaleEffect(x: min(max(part, 0), 1), anchor: .leading)
      }
      .frame(height: 2)
  }
}
