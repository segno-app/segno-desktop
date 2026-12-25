import AppKit
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

/// The queue column itself: its rows, what stays when the queue changes, and what its presses ask for.
@Suite("Queue column")
@MainActor
final class QueueColumnTests {
  private let asked = Notes()
  private let music: Music
  private let hear: (Update) -> Void
  private let column: QueueColumn
  private let nowPlaying: NowPlaying
  private let folder = TestFolder()
  private var window: NSWindow?

  init() throws {
    let core = FakeCore(asked.note)
    var heard: (any Listener)?
    music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      start: { listener in
        heard = listener
        return core
      }, signedOut: { _ in })
    let listener = try #require(heard)
    hear = { listener.update(update: $0) }
    nowPlaying = NowPlaying(settings: try folder.settings())
    column = QueueColumn(settings: try folder.settings(), nowPlaying: nowPlaying)
  }

  isolated deinit { window?.close() }

  /// `count` songs, twelve to an album.
  private func say(_ items: [String], at index: UInt32 = 0, id: String = "q", station: String? = nil) async throws {
    var live = Live.sample(state: .paused)
    live.queue = .sample(items, albums: items.map(Self.album), id: id, station: station, at: index)
    live.queue?.now = Now(
      songId: items[Int(index)], title: "", artistName: "", artistId: nil, albumId: nil, albumName: "", year: nil,
      cover: nil, durationMs: 0, albumRating: 0)
    let songs = Set(items).map { id in
      var song = Song.sample(id)
      (song.albumId, song.albumName) = (Self.album(id), Self.album(id))
      return song
    }
    let before = music.changes
    hear(.live(live: live))
    hear(.songs(songs: songs, missing: []))
    hear(.readPageAgain)
    try #require(try await eventually { music.changes > before })
  }

  nonisolated private static func album(_ song: String) -> String { "al\((Int(song.dropFirst()) ?? 0) / 12)" }

  private func show(height: CGFloat = 600) async throws -> NSTableView {
    let host = NSHostingView(
      rootView: QueueColumnView().environment(music).environment(music.theme).environment(column)
        .environment(LibraryNavigation()))
    let window = NSWindow(
      contentRect: CGRect(x: 0, y: 0, width: 255, height: height), styleMask: [], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    self.window = window
    func table(in view: NSView) -> NSTableView? {
      view as? NSTableView ?? view.subviews.lazy.compactMap(table).first
    }
    try #require(try await eventually { table(in: host).map { $0.numberOfRows > 0 } == true })
    return try #require(table(in: host))
  }

  private func settle() async throws {
    window?.contentView?.layoutSubtreeIfNeeded()
    try await Task.sleep(for: .milliseconds(100))
    window?.contentView?.layoutSubtreeIfNeeded()
  }

  private func songs(_ range: Range<Int>) -> [String] { range.map { "s\($0)" } }

  @Test("an edit elsewhere keeps the selection and what is in view")
  func editElsewhere() async throws {
    try await say(songs(0..<240), at: 120)
    let table = try await show()
    try await settle()
    #expect(table.numberOfRows == 240 + 20)
    // The current song is in the middle.
    let current = 120 + 11
    #expect(try await eventually { abs(table.rect(ofRow: current).midY - table.visibleRect.midY) < 40 })

    table.selectRowIndexes([current + 2], byExtendingSelection: false)
    try await settle()
    let place = table.rect(ofRow: current).minY - table.visibleRect.minY
    // An album is gone at the start, and one song came at the end.
    try await say(songs(12..<241), at: 108)
    #expect(try await eventually { table.numberOfRows == 229 + 19 })
    try await settle()
    #expect(table.selectedRowIndexes == [current + 2 - 13])
    #expect(abs(table.rect(ofRow: current - 13).minY - table.visibleRect.minY - place) < 2)
    #expect(asked.all.isEmpty)
  }

  @Test("what is pressed in a list shows at once, and is back when Segno refuses it")
  func refusedEdit() async throws {
    try await say(songs(0..<48), at: 14)
    let table = try await show()
    table.selectRowIndexes([3, 4], byExtendingSelection: false)
    try await settle()
    let ids = music.queue.rows.ids
    music.remove(queued: [ids[2], ids[3]])
    #expect(try await eventually { table.numberOfRows == 50 })
    #expect(table.selectedRowIndexes.isEmpty)
    #expect(asked.all == ["\(Press.remove(indices: [2, 3], songIds: ["s2", "s3"]))"])
    hear(.notice(notice: .queueChanged))
    hear(.pressed(id: 1, outcome: .failed))
    #expect(try await eventually { table.numberOfRows == 52 && music.said != nil })
    #expect(music.queue.rows.ids == ids)
    // What had gone comes back like any other song.
    try await settle()
    #expect(table.selectedRowIndexes.isEmpty)
  }

  @Test("its rows can be dragged and take music, also a DJ's")
  func dragging() async throws {
    try await say(songs(0..<24), at: 14)
    let table = try await show()
    // The header of an album, and a song.
    #expect(table.drags(row: 0) && table.drags(row: 2) && table.takesMusic)
    try await say(songs(0..<24), at: 14, station: "calm")
    try await settle()
    #expect(table.drags(row: 0) && table.drags(row: 2) && table.takesMusic)
  }

  @Test("of many selected rows one brings all the songs, so that the drop does not stand still")
  func draggingMany() async throws {
    let few = RowPointer<Int>.mostDragged
    try await say(songs(0..<few + 20))
    let table = try await show()
    func dragged() -> Int { table.selectedRowIndexes.count(where: table.drags) }
    // An album whole, with its header.
    table.selectRowIndexes(IndexSet(integersIn: 0..<5), byExtendingSelection: false)
    #expect(try await eventually { dragged() == 5 })
    table.selectAll(nil)
    try await settle()
    #expect(table.selectedRowIndexes.count > few && dragged() == 1)
  }

  @Test("another queue shows its current song, with nothing selected")
  func anotherQueue() async throws {
    try await say(songs(0..<240), at: 0)
    let table = try await show()
    table.selectRowIndexes([0], byExtendingSelection: false)
    try await settle()
    #expect(table.selectedRowIndexes == IndexSet(0...12))
    try await say(songs(0..<240), at: 120, id: "r")
    #expect(try await eventually { abs(table.rect(ofRow: 131).midY - table.visibleRect.midY) < 40 })
    #expect(table.selectedRowIndexes.isEmpty)
  }

  @Test("the least shift keeps a row at its place")
  func shifts() {
    let rows: [String: CGFloat] = ["a": 100, "b": 130, "c": 160]
    #expect(ListPlace.shift(from: rows, to: ["b": 70, "c": 100]) == -60)
    // Only a went to the end.
    #expect(ListPlace.shift(from: rows, to: ["a": 900, "b": 100, "c": 130]) == -30)
    #expect(ListPlace.shift(from: rows, to: ["a": 900, "c": 160]) == 0)
    #expect(ListPlace.shift(from: rows, to: ["d": 1]) == 0)
  }

  @Test("the column stays as the user left it")
  func remembered() throws {
    #expect(column.isShown)
    column.toggle()
    #expect(!QueueColumn(settings: try folder.settings(), nowPlaying: nowPlaying).isShown)
    column.goToCurrentSong()
    #expect(column.isShown && column.currentRequests == 1)
  }

  @Test("it steps aside for Now Playing, which is not the user's choice; Show Queue leads out of Now Playing")
  func stepsAside() throws {
    nowPlaying.follow(hasSong: true)
    nowPlaying.open()
    #expect(column.isShown && !column.isVisible)
    column.toggle()
    #expect(!nowPlaying.isShown && column.isVisible)
    column.toggle()
    nowPlaying.open()
    column.toggle()
    #expect(!nowPlaying.isShown && column.isVisible)
    // ⌘L stays in Now Playing while its list is there.
    nowPlaying.open()
    nowPlaying.showsList = true
    column.goToCurrentSong()
    #expect(nowPlaying.isShown && column.currentRequests == 1)
    nowPlaying.showsList = false
    column.goToCurrentSong()
    #expect(!nowPlaying.isShown && column.currentRequests == 2)
  }
}
