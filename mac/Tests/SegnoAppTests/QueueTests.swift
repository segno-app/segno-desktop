import AppKit
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

/// The queue as rows, and which songs a selection, a drop and a drag mean (REQ-QUE-02, 03).
@Suite("Queue rows")
struct QueueRowsTests {
  /// Album A (three songs, two discs), a single song, album B (three songs).
  private let rows = QueueRows([
    .sample(0, "A", disc: 1), .sample(1, "A", disc: 2), .sample(2, "A", disc: 2), .sample(3, "X"), .sample(4, "B"),
    .sample(5, "B"), .sample(6, "B"),
  ])
  private let albumA: Set = [0, 1, 2]
  private let albumB: Set = [4, 5, 6]

  @Test("headers are rows of their own, tagged apart from their first song")
  func headers() {
    #expect(
      rows.rows.map(\.id) == [
        .album(0), .disc(0), .song(0), .disc(1), .song(1), .song(2), .song(3), .album(4), .song(4), .song(5), .song(6),
      ])
    #expect(rows.headers == [.album(0): [0, 1, 2], .disc(0): [0], .disc(1): [1, 2], .album(4): [4, 5, 6]])
    guard case .single = rows.rows[6].content else {
      Issue.record("a song that stands alone has its own cover")
      return
    }
  }

  @Test("a header is selected exactly while all its songs are")
  func headerSelection() {
    #expect(rows.selection(of: albumA) == [.album(0), .disc(0), .disc(1), .song(0), .song(1), .song(2)])
    #expect(rows.selection(of: [1, 4]) == [.song(1), .song(4)])
    func select(_ selection: Set<QueueRowID>, after songs: Set<Int>) -> Set<Int> {
      rows.songs(selecting: selection, after: rows.selection(of: songs))
    }
    // A click on a header, also on one that was selected already.
    #expect(select([.album(0)], after: [5]) == albumA)
    #expect(select([.album(0)], after: albumA) == albumA)
    #expect(select([.disc(1)], after: albumA) == [1, 2])
    #expect(select([.song(1)], after: albumA) == [1])
    // ⌘-click: in, out, and on one whose songs are selected in part.
    let both = select(rows.selection(of: albumA).union([.album(4)]), after: albumA)
    #expect(both == albumA.union(albumB))
    #expect(select(rows.selection(of: both).subtracting([.album(0)]), after: both) == albumB)
    #expect(select([.song(4), .album(4)], after: [4]) == albumB)
    #expect(select(rows.selection(of: albumB).subtracting([.song(5)]), after: albumB) == [4, 6])
    // ⇧ to the header, and past it.
    #expect(select([.song(1), .song(2), .song(3), .album(4)], after: [1]) == Set(1...6))
    #expect(select([.song(1), .song(2), .song(3), .album(4), .song(4), .song(5)], after: [1]) == Set(1...5))
    #expect(rows.songs(of: [.album(4), .song(3)]) == [3, 4, 5, 6])
  }

  @Test("headers that a list does not show do not count")
  func drawnHeaders() {
    let shown = rows.selection(of: albumB, drawn: [])
    #expect(shown == [.song(4), .song(5), .song(6)])
    #expect(rows.songs(selecting: shown, after: shown, drawn: []) == albumB)
    #expect(rows.selection(of: [0], drawn: [.disc(0), .disc(1)]) == [.song(0), .disc(0)])
  }

  @Test("the menu of a header is the album's before the disc's")
  func menuHeader() {
    #expect(rows.header(standingFor: rows.selection(of: albumA)) == .album(0))
    #expect(rows.header(standingFor: [.disc(1), .song(1), .song(2)]) == .disc(1))
    #expect(rows.header(standingFor: [.song(3)]) == nil)
    #expect(rows.header(standingFor: rows.selection(of: albumA.union([3]))) == nil)
    #expect(rows.block(of: .album(4))?.songs.map(\.id) == [4, 5, 6] && rows.block(of: .disc(1)) == nil)
  }

  @Test("a drop goes before the next song that is not dragged")
  func drops() {
    #expect([0, 3, 7, 9, 11].map { rows.target(row: $0) } == [0, 1, 4, 5, nil])
    // On a line inside the dragged songs nothing changes.
    for dragged in [albumA, albumB, [1, 2], [3]] {
      let own = rows.rows.indices.filter { dragged.isSuperset(of: rows.rows[$0].songs) }
      for offset in own.first!...(own.last! + 1) {
        let target = rows.target(row: offset, dragging: dragged)
        #expect(BlockMove(dragged, before: target, in: rows.ids) == nil)
      }
    }
    #expect(MusicDrag.queueSongs([.queue([5, 0]), .queue([5]), .queue([3]), .album("al")]) == [0, 3, 5])
    #expect(MusicDrag.fromLibrary([.songs(["b", "a"]), .songs(["b", "a"])]) == .songs(["b", "a"]))
    #expect(MusicDrag.fromLibrary([.queue([1]), .album("al")]) == .album("al"))
  }

  @Test("a selected row brings all that is selected; of many, only the one under the pointer does")
  @MainActor func draggedRows() {
    let many = QueueRows(
      (0..<200).map { QueueSong(id: $0, songID: "s\($0)", albumID: nil, song: nil) })
    let selection = QueueSelection()
    func brought() -> [MusicDrag] { many.rows.compactMap { selection.drag($0, of: many) } }
    selection.songs = [3, 1]
    #expect(brought() == many.ids.map { .queue([1, 3].contains($0) ? [1, 3] : [$0]) })
    let half = Array(0..<150)
    selection.songs = Set(half)
    for pointer in [nil, 7, 180] {
      if let pointer { selection.pointer.moved(true, over: pointer) }
      let all = many.rows.filter { selection.drag($0, of: many) == .queue(half) }
      #expect(all.count == 1 && brought().count == 51)
      if pointer == 7 { #expect(all.first?.id == .song(7)) }
    }
  }

  @Test("songs move as one block, in the queue's order")
  func blockMove() throws {
    func move(_ songs: Set<Int>, _ target: Int?) -> [[Int]]? {
      BlockMove(songs, before: target, in: [0, 1, 2, 3, 4]).map { [$0.indices, [$0.to], $0.order] }
    }
    #expect(move([1, 0], 3) == [[0, 1], [1], [2, 0, 1, 3, 4]])
    #expect(move([1, 2], nil) == [[1, 2], [3], [0, 3, 4, 1, 2]])
    #expect(move([3, 1], 0) == [[1, 3], [0], [1, 3, 0, 2, 4]])
    // Dropped on one of its own.
    #expect(move([1, 3], 3) == [[1, 3], [2], [0, 2, 1, 3, 4]])
    #expect(move([1, 2], 3) == nil && move([9], 3) == nil && move([1], 9) == nil)
  }

  @Test("a header's line has the album's year only when it is known")
  func headerLine() throws {
    let block = try #require(rows.block(of: .album(4)))
    #expect(block.line(year: nil) == "Epica · 10m")
    #expect(block.line(year: 2004) == "Epica · 2004 · 10m")
    // The same disc again, as with Shuffle: no headings at all.
    let twice = QueueRows([1, 1, 2, 2, 1].enumerated().map { .sample($0, "A", disc: $1) })
    #expect(Array(twice.headers.keys) == [.album(0)])
    #expect(QueueRows().rows.isEmpty && QueueSong(id: 1, songID: "s", albumID: nil).title == "")
  }

  @Test("a click below the rows clears the selection, one on a row or with a modifier does not")
  func emptyClick() {
    func clears(_ row: Int, _ modifiers: NSEvent.ModifierFlags = [], end: Bool = false) -> Bool {
      EmptyClick.clears(row: row, of: 8, hasEndRow: end, modifiers: modifiers)
    }
    #expect(clears(-1) && clears(-1, [.capsLock, .function, .option]) && !clears(0) && !clears(7))
    #expect(!clears(-1, .command) && !clears(-1, .shift) && !clears(-1, .control))
    #expect(clears(7, end: true) && !clears(6, end: true))
  }
}

/// The live queue between a press and Segno's answer, and while others change it (REQ-QUE-03, REQ-CON-06).
@Suite("Live queue")
@MainActor
struct LiveQueueTests {
  private let asked = Notes()
  private let lost = Notes()
  private let waits = TestWaits()
  private let queue: LiveQueue

  private func follow(
    _ items: String, at place: Int? = nil, id: String = "q", station: String? = nil, albums: [String]? = nil
  ) {
    let items = items.map(String.init)
    queue.follow(
      .sample(items, albums: albums, id: id, station: station),
      at: place.map { QueueEntry(queueID: id, index: $0, songID: items[$0]) })
  }

  private func names(_ songs: String, gone: String = "") {
    queue.follow(
      Dictionary(uniqueKeysWithValues: Set(songs).map { (String($0), Song.sample(String($0))) }),
      gone: Set(gone.map(String.init)))
  }

  private var shown: String { queue.rows.songs.map(\.songID).joined() }
  private var ids: [Int] { queue.rows.ids }

  private func press(_ press: Press?) -> String { press.map { "\($0)" } ?? "" }

  init() {
    queue = LiveQueue(wait: waits.wait) { [asked] in
      asked.note("\($0)")
      return PressID(asked.all.count)
    }
    queue.lost = { [lost] in lost.note("") }
    names("abcdefgh")
    follow("abcabc", at: 1)
  }

  /// The core has said what became of every press until now.
  private func endAll() {
    for id in 0..<asked.all.count { queue.ended(PressID(id + 1)) }
  }

  @Test("a change elsewhere leaves every other song the one it was")
  func identity() {
    let before = ids
    #expect(Set(before).count == 6 && queue.current == before[1])
    follow("dabcabc", at: 2)
    #expect(Array(ids.dropFirst()) == before && queue.current == before[1])
    // The second b is gone, not the first.
    follow("dabcac", at: 2)
    #expect(Array(ids.dropFirst()) == [0, 1, 2, 3, 5].map { before[$0] })
    // Moved: the songs before and after keep theirs, and so do those in between.
    let now = ids
    follow("dcabac")
    #expect(Set(ids) == Set(now) && ids[0] == now[0] && ids[5] == now[5] && queue.current == nil)
  }

  @Test("another queue has other songs, even with the same ones in it")
  func anotherQueue() {
    let (before, arrivals) = (Set(ids), queue.arrivals)
    follow("abcabc", id: "r")
    #expect(before.isDisjoint(with: ids) && queue.arrivals == arrivals + 1)
    follow("abcab", id: "r")
    #expect(queue.arrivals == arrivals + 1)
    queue.follow(nil, at: nil)
    #expect(queue.isEmpty && queue.arrivals == arrivals + 2)
  }

  @Test("an edit shows at once, and an answer to an earlier one takes nothing back")
  func edits() {
    let before = ids
    queue.remove([before[0]])
    #expect(asked.all == [press(.remove(indices: [0], songIds: ["a"]))] && shown == "bcabc")
    // It is sent for the list that the first one leaves.
    queue.move([before[1]], before: nil)
    #expect(asked.all.count == 1 && shown == "cabcb")
    let changes = queue.changes
    follow("abcabc", at: 1)
    #expect(asked.all.count == 1)
    // Segno's list has it, and the next one waits for the core's word on it all the same.
    follow("bcabc", at: 0)
    #expect(asked.all.count == 1 && shown == "cabcb")
    endAll()
    #expect(asked.all.dropFirst() == [press(.move(indices: [0], songIds: ["b"], to: 4))])
    follow("cabcb", at: 4)
    #expect(queue.changes == changes && ids == [2, 3, 4, 5, 1].map { before[$0] } && queue.current == before[1])
    endAll()
    #expect(shown == "cabcb")
  }

  @Test("a refused edit is back as it was, with its songs")
  func refused() {
    let before = ids
    queue.remove([before[3], before[4]])
    #expect(shown == "abcc")
    endAll()
    #expect(ids == before)
    #expect(asked.all.count == 1)
  }

  @Test("when another device was first an edit stays, until Segno has it or says no")
  func anotherWasFirst() {
    let before = ids
    queue.remove([before[0]])
    queue.move([before[5]], before: before[1])
    follow("abcabcd", at: 1)
    #expect(shown == "cbcabd" && asked.all.count == 1)
    // Together with another change of theirs.
    follow("bcabcde", at: 0)
    endAll()
    #expect(shown == "cbcabde")
    #expect(asked.all.dropFirst() == [press(.move(indices: [4], songIds: ["c"], to: 0))])
    follow("bcabcdef", at: 0)
    #expect(shown == "cbcabdef" && asked.all.count == 2)
    endAll()
    #expect(shown == "bcabcdef" && Array(ids.prefix(5)) == Array(before.dropFirst()))
  }

  @Test("a held edit with nothing left to do is passed over")
  func nothingLeft() {
    let before = ids
    queue.remove([before[0]])
    queue.remove([before[5]])
    queue.remove([before[1]])
    follow("bcab", at: 0)
    endAll()
    #expect(shown == "cab" && asked.all.dropFirst() == [press(.remove(indices: [0], songIds: ["b"]))])
    // Nothing is left of the list it was for.
    follow("de", at: 0)
    endAll()
    queue.remove([ids[1]])
    #expect(asked.all.last == press(.remove(indices: [1], songIds: ["e"])))
    follow("de", id: "r")
    queue.remove([ids[0]])
    queue.remove([ids[0]])
    #expect(shown.isEmpty && asked.all.count == 4)
    follow("e", id: "r")
    endAll()
    #expect(shown.isEmpty && asked.all.last == press(.remove(indices: [0], songIds: ["e"])))
  }

  @Test("a press names the places as they will be when Segno reads it")
  func places() {
    queue.remove([ids[0]])
    #expect(press(queue.jump(to: ids[1])) == press(.jump(index: 1, songId: "c")))
    // Songs that are dropped wait for the edit before them.
    let gap = queue.gap(before: ids[2])
    queue.insert(.ids(ids: ["d"]), at: gap)
    queue.insert(.ids(ids: []), at: gap)
    #expect(asked.all.count == 1)
    // The current song is the first b.
    #expect(queue.next() == ids[1] && queue.next(without: [ids[1], ids[2]]) == ids[3])
    #expect(queue.songIDs(from: ids[3]) == ["b", "c"])
  }

  @Test("songs are inserted where they were dropped, also when the list is another one by then")
  func inserts() {
    let at = { (index: UInt32, before: String?, after: String?) in
      self.press(.insert(songs: .ids(ids: ["d"]), at: index, before: before, after: after))
    }
    let before = ids
    func drop(_ gap: LiveQueue.Gap) { queue.insert(.ids(ids: ["d"]), at: gap) }
    drop(queue.gap(before: before[2]))
    #expect(asked.all == [at(2, "b", "c")])
    let (middle, end) = (queue.gap(before: before[3]), queue.gap(before: nil))
    follow("abdcabc", at: 1)
    endAll()
    // Behind an edit, before a song that goes with it: then after the one that was before the gap.
    queue.remove([before[4]])
    queue.remove([before[3]])
    drop(middle)
    #expect(asked.all.dropFirst() == [press(.remove(indices: [5], songIds: ["b"]))])
    follow("abdcac", at: 1)
    endAll()
    follow("abdcc", at: 1)
    endAll()
    #expect(asked.all.dropFirst(3) == [at(4, "c", "c")])
    follow("abdcdc", at: 1)
    endAll()
    drop(end)
    #expect(asked.all.last == at(6, "c", nil))
    follow("abdcdcd", at: 1)
    endAll()
    #expect(asked.all.count == 5)
    follow("abc", id: "r")
    drop(end)
    #expect(asked.all.count == 5 && lost.all.count == 1)
    // Nothing is left on either side.
    let gaps = [ids[0], ids[1]].map(queue.gap)
    follow("ef", id: "r")
    drop(gaps[1])
    #expect(asked.all.count == 5 && lost.all.count == 2)
    // The start stays the start.
    drop(gaps[0])
    #expect(asked.all.last == at(0, nil, "e") && lost.all.count == 2)
  }

  @Test("edits that waited are lost with their queue, and that is said once")
  func lostEdits() {
    func edits() {
      queue.remove([ids[0]])
      #expect(lost.all.isEmpty)
      queue.remove([ids[0]])
      queue.insert(.ids(ids: ["d"]), at: queue.gap(before: nil))
    }
    edits()
    follow("abc", id: "r")
    #expect(lost.all.count == 1 && asked.all.count == 1 && shown == "abc")
    // The first one was sent, so the core speaks of it.
    queue.remove([ids[0]])
    follow("abc", id: "s")
    #expect(lost.all.count == 1)
    // The song that it was to stand before is gone.
    follow("abc", id: "t")
    queue.remove([ids[0]])
    queue.move([ids[1]], before: ids[0])
    follow("c", id: "t")
    endAll()
    #expect(lost.all.count == 2 && asked.all.count == 3 && shown == "c")
    // A removal of what is gone is done.
    follow("abc", id: "u")
    queue.remove([ids[0]])
    queue.remove([ids[0]])
    follow("c", id: "u")
    endAll()
    #expect(lost.all.count == 2 && shown == "c")
  }

  @Test("without a queue, songs that are dropped one after the other are for the one that is made")
  func dropsWithoutQueue() {
    queue.follow(nil, at: nil)
    let gap = queue.gap(before: nil)
    let arrivals = queue.arrivals
    func insert(_ song: String, _ index: UInt32, _ before: String?) -> String {
      press(.insert(songs: .ids(ids: [song]), at: index, before: before, after: nil))
    }
    // All are for the end, and the core finds it.
    for song in ["a", "b"] { queue.insert(.ids(ids: [song]), at: gap) }
    #expect(asked.all == [insert("a", 0, nil), insert("b", 0, nil)])
    follow("", id: "n")
    #expect(asked.all.count == 2 && queue.arrivals == arrivals + 1)
    follow("a", id: "n")
    queue.insert(.ids(ids: ["c"]), at: gap)
    #expect(asked.all.last == insert("c", 1, "a") && lost.all.isEmpty)
    // What comes after them waits for all.
    queue.remove([ids[0]])
    queue.ended(1)
    queue.ended(3)
    follow("abc", id: "n")
    #expect(asked.all.count == 3)
    queue.ended(2)
    #expect(asked.all.last == press(.remove(indices: [0], songIds: ["a"])) && lost.all.isEmpty)
  }

  @Test("a move past a song that is alike shows, and nothing waits for it")
  func pastAnEqualOne() {
    follow("bbc", at: 0, id: "r")
    let before = ids
    queue.move([before[0]], before: before[2])
    // Segno's list is the same, and so is its place in it.
    #expect(ids == [1, 0, 2].map { before[$0] } && asked.all.isEmpty && queue.current == before[1])
    queue.remove([before[0]])
    #expect(asked.all == [press(.remove(indices: [1], songIds: ["b"]))])
    follow("bc", at: 0, id: "r")
    #expect(ids == [before[1], before[2]])
  }

  @Test("a DJ's queue takes edits, and the album that the DJ adds comes with the answer")
  func ofADJ() {
    follow("abc", at: 0, station: "calm")
    let before = ids
    queue.remove([before[1], before[2]])
    #expect(shown == "a" && asked.all == [press(.remove(indices: [1, 2], songIds: ["b", "c"]))])
    follow("ade", at: 0, station: "calm")
    endAll()
    #expect(shown == "ade" && ids[0] == before[0])
    // The next one is not held up.
    queue.move([ids[2]], before: ids[1])
    #expect(shown == "aed" && asked.all.last == press(.move(indices: [2], songIds: ["e"], to: 1)))
    // Segno refuses it.
    endAll()
    #expect(shown == "ade")
  }

  @Test("a move to the end that Segno has made is not made again behind what came after it")
  func movedToTheEnd() {
    follow("abc", at: 0, station: "calm")
    let before = ids
    queue.move([before[0]], before: nil)
    follow("bcade", at: 2, station: "calm")
    #expect(shown == "bcade" && Array(ids.prefix(3)) == [1, 2, 0].map { before[$0] })
    endAll()
    #expect(shown == "bcade" && asked.all.count == 1)
  }

  @Test("the mark stays with its song in a new list, and where it is while the song is in none")
  func placeInANewList() {
    // A DJ's album is over and out of the queue.
    follow("abcdefg", at: 2, station: "liked")
    let playing = ids[3]
    let place = QueueEntry(queueID: "q", index: 0, songID: "d")
    queue.follow(.sample(["d", "e", "f", "g", "h"], station: "liked"), at: place)
    #expect(queue.current == playing && ids[0] == playing)
    queue.follow(.sample(["d", "e", "f", "g", "h"]), at: QueueEntry(queueID: "q", index: nil, songID: "x"))
    #expect(queue.current == playing)
  }

  @Test("new songs come with their names; one that is gone does not hold up the others")
  func namesFirst() async throws {
    follow("abcabcx", at: 1)
    #expect(shown == "abcabc")
    names("abcx")
    #expect(shown == "abcabcx" && queue.rows.songs.allSatisfy { $0.song != nil })
    follow("abcabcxy", at: 1)
    #expect(shown == "abcabcx")
    names("abcx", gone: "y")
    #expect(shown == "abcabcxy" && queue.rows.songs.last?.title == "Unknown Song")
    #expect(QueueBlock([queue.rows.songs[7]]).title == "Unknown Album")
    // One that is not read yet has no name, and nobody says that it is gone.
    follow("abcabcxyz", at: 1)
    names("abcx", gone: "y")
    #expect(shown == "abcabcxy")
    #expect(try await eventually { waits.all == [LiveQueue.longestRead] })
    waits.pass(LiveQueue.longestRead)
    #expect(try await eventually { shown == "abcabcxyz" } && queue.rows.songs.last?.title == "")
    #expect(QueueBlock([queue.rows.songs[8]]).title == "")
    names("abcxz", gone: "y")
    #expect(queue.rows.songs.last?.title == "Song z")
  }

  @Test("the albums follow the library while the songs stay")
  func albums() {
    follow("abcabc", at: 1, albums: ["A", "A", "A", "B", "B", "B"])
    let before = ids
    queue.remove([before[5]])
    follow("abcabc", at: 1, albums: ["C", "C", "C", "C", "C", "C"])
    #expect(ids == before.dropLast() && queue.rows.songs.allSatisfy { $0.albumID == "C" })
    follow("abcab", at: 1, albums: ["D", "D", "D", "D", "D"])
    #expect(ids == before.dropLast() && queue.rows.songs.allSatisfy { $0.albumID == "D" })
    #expect(queue.rows.rows.count == 6)
  }

  @Test("of two that are alike the first one stays when the last one goes")
  func alike() {
    follow("xabay", id: "r")
    names("abcdefghxy")
    let before = ids
    // Something else changed on both sides too, so only their order tells which is which.
    follow("cabd", id: "r")
    #expect(shown == "cabd" && ids[1] == before[1] && ids[2] == before[2])
  }

  // MARK: Edits after songs were added

  private func insert() { queue.insert(.ids(ids: ["d", "e"]), at: queue.gap(before: ids[3])) }

  @Test("what is edited while songs are on their way shows at once, and is sent with its place among them")
  func editsWaitForAddedSongs() {
    let before = ids
    insert()
    queue.remove([before[4]])
    queue.move([before[5]], before: before[0])
    #expect(asked.all.count == 1 && ids == [5, 0, 1, 2, 3].map { before[$0] })
    // Something else came first.
    follow("fabcabc", at: 2)
    #expect(asked.all.count == 1 && shown == "fcabca")
    follow("fabcdeabc", at: 2)
    endAll()
    #expect(shown == "fcabcdea" && queue.current == before[1])
    #expect(asked.all.dropFirst() == [press(.remove(indices: [7], songIds: ["b"]))])
    let after = ids
    follow("fabcdeac", at: 2)
    endAll()
    #expect(asked.all.dropFirst(2) == [press(.move(indices: [7], songIds: ["c"], to: 1))])
    follow("fcabcdea", at: 3)
    #expect(ids == after)
  }

  @Test("while an album is read, only an edit that its place depends on waits for it")
  func editsWhileAnAlbumIsRead() {
    let before = ids
    let album = Songs.album(id: "al")
    let (middle, start, end) = (queue.gap(before: before[2]), queue.gap(before: before[0]), queue.gap(before: nil))
    // "abcabc", dropped before the first c.
    let cases: [(String, () -> Void, () -> Void, Bool)] = [
      ("a removal", { self.queue.append(album) }, { self.queue.remove([before[5]]) }, false),
      (
        "with a song behind the album",
        {
          self.queue.append(album)
          self.queue.append(.ids(ids: ["d"]))
        },
        { self.queue.remove([before[0]]) }, false
      ),
      (
        "not beside it", { self.queue.insert(album, at: middle) }, { self.queue.remove([before[0], before[3]]) }, false
      ),
      // Another b and c follow each other further on.
      ("the one before it", { self.queue.insert(album, at: middle) }, { self.queue.remove([before[1]]) }, true),
      ("the one after it", { self.queue.insert(album, at: middle) }, { self.queue.remove([before[2]]) }, true),
      ("the last one", { self.queue.insert(album, at: end) }, { self.queue.remove([before[5]]) }, false),
      ("the first one goes", { self.queue.insert(album, at: start) }, { self.queue.remove([before[0]]) }, true),
      (
        "elsewhere", { self.queue.insert(album, at: middle) }, { self.queue.move([before[5]], before: before[4]) },
        false
      ),
      (
        "to the gap", { self.queue.insert(album, at: middle) }, { self.queue.move([before[5]], before: before[2]) },
        true
      ),
      (
        "a neighbour", { self.queue.insert(album, at: middle) }, { self.queue.move([before[2]], before: before[5]) },
        true
      ),
      (
        "to the start", { self.queue.insert(album, at: start) }, { self.queue.move([before[5]], before: before[0]) },
        true
      ),
      ("to the end", { self.queue.append(album) }, { self.queue.move([before[0]], before: nil) }, true),
      // The group has the song beside the gap in it.
      (
        "a group to the end", { self.queue.append(album) }, { self.queue.move([before[0], before[5]], before: nil) },
        true
      ),
      (
        "a group to the gap", { self.queue.insert(album, at: middle) },
        { self.queue.move([before[1], before[4]], before: before[2]) }, true
      ),
      (
        "from the end", { self.queue.insert(album, at: end) }, { self.queue.move([before[5]], before: before[0]) },
        false
      ),
      ("Play Next", { self.queue.playNext(album) }, { self.queue.move([before[5]], before: before[2]) }, false),
    ]
    for (name, add, edit, waits) in cases {
      add()
      let count = asked.all.count
      edit()
      #expect(asked.all.count == count + (waits ? 0 : 1), "\(name)")
      // The Mac goes to sleep: the core gives the album up.
      queue.letGo()
      #expect(asked.all.count == count + 1, "\(name)")
      endAll()
      #expect(ids == before, "\(name)")
    }
  }

  @Test("a song that is added after a move to the end comes after it, also while that one waits")
  func addedAfterAMove() {
    let before = ids
    queue.append(.album(id: "al"))
    queue.move([before[0]], before: nil)
    queue.append(.ids(ids: ["f"]))
    #expect(asked.all.count == 1)
    follow("abcabcde", at: 1)
    endAll()
    #expect(asked.all.dropFirst() == [press(.move(indices: [0], songIds: ["a"], to: 7))])
    follow("bcabcdea", at: 0)
    endAll()
    #expect(asked.all.dropFirst(2) == [press(.append(songs: .ids(ids: ["f"])))])
  }

  @Test("a removal and the album that is read may arrive in either order")
  func eitherFirst() {
    for lists in [["bcabc", "bcabcde"], ["abcabcde", "bcabcde"], ["bcabcde"]] {
      follow("abcabc", id: lists[0] + "\(lists.count)")
      let id = lists[0] + "\(lists.count)"
      let before = ids
      queue.append(.album(id: "al"))
      queue.remove([before[0]])
      for list in lists { follow(list, id: id) }
      #expect(shown == "bcabcde" && Array(ids.prefix(5)) == Array(before.dropFirst()), "\(lists)")
      endAll()
      // Nothing is waited for any more.
      let count = asked.all.count
      queue.remove([ids[0]])
      #expect(asked.all.count == count + 1, "\(lists)")
    }
    #expect(lost.all.isEmpty)
  }

  @Test("they are sent as well when the songs were refused")
  func editsAfterRefusedSongs() {
    let before = ids
    let remove = press(.remove(indices: [0], songIds: ["a"]))
    queue.append(.artist(id: "ar", order: .discography, shuffle: false))
    queue.remove([before[0]])
    #expect(asked.all.count == 1 && shown == "bcabc")
    endAll()
    #expect(asked.all.last == remove && asked.all.count == 2 && shown == "bcabc")
    // Now this one is refused.
    endAll()
    #expect(ids == before)
  }

  @Test("only its own result ends a press")
  func ownResult() {
    let before = ids
    queue.append(.album(id: "al"))
    queue.append(.ids(ids: ["d"]))
    queue.remove([before[0]])
    #expect(asked.all.count == 3 && shown == "bcabc")
    // Next, for example, failed.
    queue.ended(9)
    queue.ended(1)
    #expect(shown == "bcabc")
    queue.ended(3)
    #expect(shown == "abcabc")
    // The song is still on its way.
    queue.move([before[0]], before: nil)
    #expect(asked.all.count == 3)
    queue.ended(2)
    #expect(asked.all.count == 4)
  }

  @Test("in another queue nothing is left of them")
  func editsOfAnotherQueue() {
    insert()
    queue.remove([ids[0]])
    follow("abc", id: "r")
    #expect(shown == "abc" && asked.all.count == 1)
    queue.remove([ids[0]])
    #expect(asked.all.last == press(.remove(indices: [0], songIds: ["a"])))
  }

  @Test("no songs are nothing to wait for")
  func nothingAdded() {
    queue.append(.ids(ids: []))
    #expect(asked.all.isEmpty)
    queue.remove([ids[0]])
    #expect(asked.all.count == 1)
  }
}

extension QueueSong {
  static func sample(_ id: Int, _ album: String, disc: UInt32? = nil) -> QueueSong {
    var song = Song.sample("s\(id)", disc: disc)
    (song.albumId, song.albumName) = (album, "Album \(album)")
    return QueueSong(id: id, songID: song.id, albumID: album, song: song)
  }
}

extension Queue {
  static func sample(
    _ items: [String], albums: [String?]? = nil, id: String = "q", station: String? = nil, at index: UInt32 = 0
  ) -> Queue {
    Queue(
      id: id, name: "", items: items, albumIds: albums ?? items.map { _ in "al" }, currentIndex: index, state: .paused,
      finished: false, shuffle: false, repeat: .off, station: station, playlistId: nil, now: nil, holderId: nil)
  }
}
