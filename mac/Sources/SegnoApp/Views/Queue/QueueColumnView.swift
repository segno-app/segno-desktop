import SwiftUI

/// The queue beside every page (REQ-QUE-01 to 04).
struct QueueColumnView: View {
  /// The window is that much wider while it is shown.
  static let least: CGFloat = 255
  static let most: CGFloat = 330

  @Environment(Music.self) private var music
  @Environment(QueueColumn.self) private var column
  @State private var selection = QueueSelection()

  var body: some View {
    let queue = music.queue
    ScrollViewReader { proxy in
      ZStack {
        if queue.isEmpty {
          EmptyQueue()
        } else {
          QueueTable(selection: selection, rowIDs: { queue.rows.rows.map(\.id) }) { Rows(selection: selection) }
            .onAppear { showCurrent(proxy) }
        }
      }
      .onChange(of: queue.arrivals) {
        selection.songs = []
        showCurrent(proxy)
      }
      .onChange(of: column.currentRequests) { showCurrent(proxy, isAnimated: true) }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background { QueueSurface().ignoresSafeArea() }
  }

  private struct Rows: View {
    @Environment(Music.self) private var music
    let selection: QueueSelection

    var body: some View {
      let queue = music.queue
      QueueDropRows(rows: queue.rows.rows, target: queue.rows.target) { _, row in
        QueueColumnRow(row: row, selection: selection)
          .dragsRow(moves: true) { selection.drag(row, of: queue.rows) }
      }
    }
  }

  /// In the middle of the column.
  private func showCurrent(_ proxy: ScrollViewProxy, isAnimated: Bool = false) {
    guard let current = music.queue.current else { return }
    Task {
      // Rows that just came are laid out first.
      await Task.yield()
      withAnimation(isAnimated ? .default : nil) { proxy.scrollTo(QueueRowID.song(current), anchor: .center) }
    }
  }
}

private struct QueueColumnRow: View {
  let row: QueueRow
  let selection: QueueSelection

  var body: some View {
    let isSelected = selection.contains(row.songs)
    // One view, whichever it is. So the list does not have to draw the rows that cannot be seen to count them.
    ZStack {
      switch row.content {
      case .album(let block): QueueAlbumRow(block: block, isSelected: isSelected)
      case .disc(let disc):
        DiscHeading(disc: disc, isSmall: true, ink: Ink.row(Ink.secondary, isSelected: isSelected)).padding(.top, 4)
      case .song(let song):
        QueueSongRow(song: song, isSelected: isSelected).onHover { selection.pointer.moved($0, over: song.id) }
      case .single(let song):
        QueueSingleRow(song: song, isSelected: isSelected).onHover { selection.pointer.moved($0, over: song.id) }
      }
    }
  }
}

private struct EmptyQueue: View {
  @Environment(Music.self) private var music

  var body: some View {
    ContentUnavailableView {
      Label("Nothing Queued", systemImage: "music.note.list")
    } description: {
      Text("Drag albums, songs or artists here")
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .contentShape(.rect)
    .dropDestination(for: MusicDrag.self) { drags, _ in music.drop(drags, before: nil) }
  }
}

/// Over the backdrop: darker, with a trace of the album's colour.
private struct QueueSurface: View {
  @Environment(Theme.self) private var theme

  var body: some View {
    ZStack {
      Color.black.opacity(0.36)
      theme.fill.opacity(0.05)
    }
    .allowsHitTesting(false)
  }
}

/// Show or Hide Queue, never lit: the column itself shows the state.
struct QueueColumnButton: View {
  @Environment(QueueColumn.self) private var column

  var body: some View {
    let title = column.isVisible ? "Hide Queue" : "Show Queue"
    Button(action: column.toggle) {
      Label {
        Text(title)
      } icon: {
        Image(systemName: "sidebar.trailing").toolbarSymbol()
      }
    }
    .help("\(title) (⌥⌘I)")
  }
}
