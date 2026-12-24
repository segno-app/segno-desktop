import SegnoClient
import SwiftUI

/// The system's list with the rows of the queue: the queue column's, or those of the run that plays in Now
/// Playing. Selecting, playing, removing, moving and the menus are the same in both.
struct QueueTable<Rows: View>: View {
  @Environment(Music.self) private var music
  /// The headers that the list shows. Nil: all of them.
  var headers: Set<QueueRowID>?
  /// Its last row is only room.
  var hasEndRow = false
  let selection: QueueSelection
  /// Of its rows, in order. Read when they change.
  let rowIDs: @MainActor () -> [QueueRowID]
  /// A view of its own that does not read the selection: the list goes through all of them whenever it is drawn again.
  @ViewBuilder let rows: Rows
  /// What the list reported, for the one turn until the selection that was made whole is given back.
  @State private var reported: Set<QueueRowID>?

  private var queue: LiveQueue { music.queue }

  var body: some View {
    @Bindable var selection = selection
    List(selection: listSelection) { rows }
      .listStyle(.sidebar)
      .environment(\.sidebarRowSize, .small)
      .scrollContentBackground(.hidden)
      // Its place is given by what is around it, so it reports no size of its own.
      .frame(minWidth: 0, idealWidth: 0, maxWidth: .infinity, minHeight: 0, idealHeight: 0, maxHeight: .infinity)
      .contextMenu(forSelectionType: QueueRowID.self) { rows in
        QueueMenu(
          rows: rows, header: selection.pointer.isOnRow ? nil : queue.rows.header(standingFor: rows, drawn: headers))
      } primaryAction: { rows in
        open(rows)
      }
      .clearsOnEscape($selection.songs)
      .passesSpaceOn()
      .keepsPlace(of: rowIDs)
      .clearsOnEmptyClick(hasEndRow: hasEndRow) { (reported, selection.songs) = (nil, []) }
      .focusedValue(\.queueRemoval, selection.isEmpty ? nil : QueueRemoval { music.remove(queued: selection.songs) })
      // What another device removed is not selected any more. Everything else stays so.
      .onChange(of: queue.changes) {
        selection.keep(queue.rows.songs.lazy.map(\.id))
      }
  }

  /// A header is selected exactly while all its songs are, so what the list reports is made whole. Given back in the same
  /// turn, a second click on a selected header would leave the header selected alone: the list then gets the rows it had
  /// and does not draw them again.
  private var listSelection: Binding<Set<QueueRowID>> {
    Binding(
      get: { reported ?? queue.rows.selection(of: selection.songs, drawn: headers) },
      set: { rows in
        let before = reported ?? queue.rows.selection(of: selection.songs, drawn: headers)
        selection.songs = queue.rows.songs(selecting: rows, after: before, drawn: headers)
        guard queue.rows.selection(of: selection.songs, drawn: headers) != rows else {
          reported = nil
          return
        }
        reported = rows
        Task { if reported == rows { reported = nil } }
      })
  }

  /// Return plays the one selected song, a double click the song under the pointer. A header plays nothing.
  private func open(_ rows: Set<QueueRowID>) {
    let songs = queue.rows.songs(of: rows)
    if let clicked = selection.pointer.doubleClicked(in: Set(songs)) {
      selection.songs = [clicked]
      music.jump(to: clicked)
    } else if songs.count == 1, NSApp.currentEvent?.type == .keyDown || rows == [.song(songs[0])] {
      music.jump(to: songs[0])
    }
  }
}

/// The rows, and drops between them.
struct QueueDropRows<Content: View>: View {
  @Environment(Music.self) private var music
  let rows: [QueueRow]
  /// The song that a drop at a row goes before, without those that are dragged.
  let target: (Int, Set<Int>) -> Int?
  @ViewBuilder let content: (Int, QueueRow) -> Content

  var body: some View {
    ForEach(rows.enumerated(), id: \.element.id) { index, row in content(index, row).tag(row.id) }
      .dropDestination(for: MusicDrag.self) { drags, offset in
        music.drop(drags, before: target(offset, MusicDrag.queueSongs(drags)))
      }
  }
}

/// The selected songs of a list, by `QueueSong.id`. The rows read it by themselves, so a click draws only those again that can
/// be seen.
@MainActor @Observable
final class QueueSelection {
  var songs: Set<Int> = [] {
    didSet { if songs.isEmpty != isEmpty { isEmpty = songs.isEmpty } }
  }
  /// Apart, for those who need not hear of each song.
  private(set) var isEmpty = true
  @ObservationIgnored let pointer = RowPointer<Int>()

  func contains(_ row: [Int]) -> Bool { !row.isEmpty && row.allSatisfy(songs.contains) }

  /// What a row brings along when it is dragged. A selected one takes the whole selection.
  func drag(_ row: QueueRow, of rows: QueueRows) -> MusicDrag? {
    guard contains(row.songs) else { return .queue(row.songs) }
    if case .song(let id) = row.id {
      guard pointer.brings(id, of: songs) else { return nil }
    } else if songs.count > RowPointer<Int>.mostDragged {
      return nil
    }
    return .queue(rows.inOrder(songs))
  }

  /// What is not there any more is not selected.
  func keep(_ all: some Sequence<Int>) {
    if !songs.isEmpty { songs.formIntersection(all) }
  }
}

/// Edit > Remove from Queue, while a list of the queue has the keyboard and something is selected in it.
struct QueueRemoval {
  let perform: @MainActor () -> Void

  init(_ perform: @escaping @MainActor () -> Void) {
    self.perform = perform
  }
}

extension FocusedValues {
  @Entry var queueRemoval: QueueRemoval?
}

// MARK: Menus

/// The menu of an album, of a disc, or of songs.
private struct QueueMenu: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let rows: Set<QueueRowID>
  /// The header that was clicked.
  let header: QueueRowID?

  var body: some View {
    let songs = music.queue.rows.songs(of: rows)
    if let header, let block = music.queue.rows.block(of: header) {
      album(block)
    } else if case .disc = header {
      remove("Remove Disc from Queue", songs)
    } else if !songs.isEmpty {
      menu(of: songs)
    }
  }

  @ViewBuilder
  private func album(_ block: QueueBlock) -> some View {
    Button("Play Album Now", systemImage: "play") { music.jump(to: block.first.id) }
    links(album: block.first.song?.album, artist: artist(of: block))
    Divider()
    Button("New Queue from Here", systemImage: "plus") { music.startQueue(from: block.first.id) }
    remove("Remove Album from Queue", block.songs.map(\.id))
  }

  @ViewBuilder
  private func menu(of ids: [Int]) -> some View {
    let own = Set(ids)
    let songs = music.queue.rows.songs.filter { own.contains($0.id) }
    Button("Play Now", systemImage: "play") { music.jump(to: ids[0]) }
    Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") { music.playNext(queued: own) }
      .disabled(music.queue.current == nil || ids == [music.queue.current])
    // Where all of them come from.
    if let first = songs.first?.song, Set(songs.map(\.albumID)).count == 1, first.album != nil || first.artist != nil {
      Divider()
      links(album: first.album, artist: first.artist)
    }
    Divider()
    remove("Remove from Queue", ids).keyboardShortcut(.delete, modifiers: [])
  }

  @ViewBuilder
  private func links(album: AlbumStub?, artist: ArtistStub?) -> some View {
    if let album { Button("Show Album", systemImage: "square.stack") { navigation.open(.album(album)) } }
    if let artist { Button("Show Artist", systemImage: "person") { navigation.open(.artist(artist)) } }
  }

  private func remove(_ title: String, _ songs: [Int]) -> some View {
    Button(title, systemImage: "trash", role: .destructive) { music.remove(queued: Set(songs)) }
  }

  /// A song says who performs it. That is the album's artist unless the names differ.
  private func artist(of block: QueueBlock) -> ArtistStub? {
    guard let song = block.first.song else { return nil }
    return song.albumId.flatMap { music.pages[album: $0].value?.album.artist }
      ?? (song.artistName == song.albumArtistName ? song.artist : nil)
  }
}
