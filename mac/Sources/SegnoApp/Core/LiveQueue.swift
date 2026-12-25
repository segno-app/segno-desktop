import Observation
import SegnoClient

/// The songs of the live queue as the lists show them (REQ-QUE-01 to 04). A DJ's queue is changed like any other.
///
/// Segno names only songs, so the entries get their identity here: with it a selection, the scrolled place and a drag stay
/// on the same rows when the queue changes. What is moved or removed here shows at once. Segno's own list is back when a
/// press was refused.
///
/// A move or removal names places in the list as Segno has it. The core finds them again when somebody else was first, but
/// it knows only songs: of two that are alike it cannot tell which one was meant. So one edit is on its way at a time, and
/// the next one waits until Segno shows it, or the songs that were added before it. Additions need not wait for each
/// other: the core keeps their order, also when it has to read an album first (REQ-CON-13). While it reads one, an edit
/// goes out before it, unless the place of the album depends on that.
@MainActor @Observable
final class LiveQueue {
  /// By then the core has said what became of a press (REQ-CON-06).
  nonisolated static let longestAnswer: Duration = .seconds(11)
  /// So long the core tries to read the songs of an album or a playlist.
  nonisolated static let longestSongs: Duration = .seconds(10)
  /// Songs that just came are read by then, if they can be.
  nonisolated static let longestRead: Duration = .seconds(1)

  /// What names places in the list, here by `QueueSong.id`, and what is added.
  private enum Edit {
    case remove(Set<Int>)
    case move(Set<Int>, before: Int?)
    case insert(Songs, Gap)
    case append(Songs)
    case playNext(Songs)

    var songs: Songs? {
      switch self {
      case .remove, .move: nil
      case .insert(let songs, _), .append(let songs), .playNext(let songs): songs
      }
    }
  }

  /// On their way to Segno.
  private struct Addition {
    /// Where it was dropped. Nil for Play Next, whose place Segno finds.
    let gap: Gap?
    /// Nil when only the core or Segno knows them.
    let songs: Set<String>?
    /// The core reads them first.
    let isRead: Bool

    init(_ edit: Edit, _ songs: Songs) {
      gap =
        switch edit {
        case .insert(_, let gap): gap
        case .append: Gap(queueID: nil, after: nil, before: nil)
        case .remove, .move, .playNext: nil
        }
      switch songs {
      case .ids(let ids): (self.songs, isRead) = (Set(ids), false)
      case .artist: (self.songs, isRead) = (nil, false)
      case .album, .disc, .playlist: (self.songs, isRead) = (nil, true)
      }
    }
  }

  /// Where something was dropped, between two songs. Without a queue it fits any: the core makes one for the first songs.
  struct Gap {
    fileprivate let queueID: String?
    /// Nil for the start of the queue.
    fileprivate let after: Int?
    /// Nil for the end of the queue.
    fileprivate let before: Int?
  }

  private(set) var rows = QueueRows() { didSet { changes += 1 } }
  /// Grows with every change of `rows`, which are long to compare.
  private(set) var changes = 0
  /// The song at the queue's place.
  private(set) var current: Int?
  /// Grows when another queue is shown.
  private(set) var arrivals = 0
  /// An edit that waited here was not made (REQ-CON-10). What became of a sent one the core says.
  @ObservationIgnored var lost: @MainActor () -> Void = {}
  var isEmpty: Bool { rows.songs.isEmpty }

  @ObservationIgnored private var queueID: String?
  /// As Segno has it.
  @ObservationIgnored private var told: [QueueSong] = []
  /// On its way to Segno.
  @ObservationIgnored private var sentEdit: Edit?
  @ObservationIgnored private var adds: [Addition] = []
  /// Shown already, and sent one after the other when nothing else is on its way.
  @ObservationIgnored private var held: [Edit] = []
  @ObservationIgnored private var songs: [String: Song] = [:]
  /// No longer in the library.
  @ObservationIgnored private var gone: Set<String> = []
  @ObservationIgnored private var shownQueueID: String?
  @ObservationIgnored private var lastID = 0
  /// Where Segno says that the queue stands.
  @ObservationIgnored private var place: QueueEntry?
  @ObservationIgnored private var patience: Task<Void, Never>?
  @ObservationIgnored private var reading: Task<Void, Never>?

  @ObservationIgnored private let wait: Wait
  @ObservationIgnored private let press: @MainActor (Press) -> Void

  init(wait: @escaping Wait = realWait, press: @escaping @MainActor (Press) -> Void) {
    (self.wait, self.press) = (wait, press)
  }

  // MARK: What the core says

  /// `place` is where the queue stands.
  func follow(_ queue: Queue?, at place: QueueEntry?) {
    self.place = place
    let (items, albumIDs) = (queue?.items ?? [], queue?.albumIds ?? [])
    if queue?.id != queueID, queueID != nil {
      let isLost = !held.isEmpty
      queueID = queue?.id
      (sentEdit, adds, held) = (nil, [], [])
      take(entries(items, albumIDs, among: []))
      if isLost { lost() }
    } else if items != told.map(\.songID) || queue?.id != queueID {
      // A first queue is made for the songs that are on their way, and what waits for them is still right.
      queueID = queue?.id
      let sent = sent
      if sentEdit != nil, items == sent.map(\.songID) {
        sentEdit = nil
        take(named(sent, albumIDs))
      } else {
        // Somebody else was first, and the core sends the edit again. Or both changes came together.
        if sentEdit != nil, common(items, sent) > common(items, told) {
          (sentEdit, told) = (nil, sent)
        }
        let known = Set(told.map(\.id))
        let list = entries(items, albumIDs, among: told)
        let new = Set(list.lazy.filter { !known.contains($0.id) }.map(\.songID))
        if !new.isEmpty, let add = adds.firstIndex(where: { $0.songs?.isDisjoint(with: new) != true }) {
          adds.remove(at: add)
        }
        if let edit = sentEdit, after(edit, list) == list { sentEdit = nil }
        take(list)
      }
      sendHeld()
    } else if albumIDs != told.map(\.albumID) {
      // The library was read again.
      take(named(told, albumIDs))
    }
    followPlace()
  }

  private func followPlace() {
    let current = place.flatMap(entry)
    if current != self.current { self.current = current }
  }

  /// When a DJ takes the album that was heard out of the queue, the core may still count the place with it, for a moment.
  /// So it is the nearest one with this song. While the list has no such song yet, the place stays.
  private func entry(at place: QueueEntry) -> Int? {
    told.nearest(to: place.index) { $0.songID == place.songID }.map { told[$0].id }
      ?? current.flatMap { current in told.contains { $0.id == current } ? current : nil }
  }

  private func take(_ list: [QueueSong]) {
    told = list
    show()
  }

  /// A song that is in neither has not been read yet.
  func follow(_ songs: [String: Song], gone: Set<String>) {
    (self.songs, self.gone) = (songs, gone)
    show()
  }

  /// A press did not work: back to Segno's list. What waited for it goes now.
  func giveUp() {
    guard sentEdit != nil || !adds.isEmpty else { return }
    (sentEdit, adds) = (nil, [])
    show()
    sendHeld()
  }

  /// The core could not read the songs of the first one that it had to read. The others go on.
  func notAdded() {
    guard let add = adds.firstIndex(where: \.isRead) else { return }
    adds.remove(at: add)
    show()
    sendHeld()
  }

  /// The core lets go of what it still reads, and says nothing of it. No edit has to wait for that.
  func letGo() {
    guard !adds.isEmpty else { return }
    adds = []
    show()
    sendHeld()
  }

  /// The same songs with the albums as Segno has them now.
  private func named(_ list: [QueueSong], _ albumIDs: [String?]) -> [QueueSong] {
    list.enumerated().map { index, song in
      QueueSong(id: song.id, songID: song.songID, albumID: albumIDs.indices.contains(index) ? albumIDs[index] : nil)
    }
  }

  /// How many songs they have in common at the start and at the end.
  private func common(_ items: [String], _ list: [QueueSong]) -> Int {
    let start = zip(items, list).prefix { $0 == $1.songID }.count
    let rest = zip(items.dropFirst(start).reversed(), list.dropFirst(start).reversed())
    return start + rest.prefix { $0 == $1.songID }.count
  }

  /// Entries that are still there keep their identity: those before and after a change by their place, the others by their
  /// song. So the right one of two that are alike stays selected.
  private func entries(_ items: [String], _ albumIDs: [String?], among old: [QueueSong]) -> [QueueSong] {
    var ids = [Int?](repeating: nil, count: items.count)
    let common = min(items.count, old.count)
    let before = (0..<common).first { items[$0] != old[$0].songID } ?? common
    let after =
      (0..<common - before).first { items[items.count - 1 - $0] != old[old.count - 1 - $0].songID } ?? common - before
    for index in 0..<before { ids[index] = old[index].id }
    for index in 0..<after { ids[items.count - 1 - index] = old[old.count - 1 - index].id }
    // The last one is taken first.
    var rest = Dictionary(grouping: old[before..<old.count - after].reversed(), by: \.songID)
    for index in before..<items.count - after { ids[index] = rest[items[index]]?.popLast()?.id }
    return zip(items, ids).enumerated().map { index, item in
      if item.1 == nil { lastID += 1 }
      return QueueSong(
        id: item.1 ?? lastID, songID: item.0, albumID: albumIDs.indices.contains(index) ? albumIDs[index] : nil)
    }
  }

  /// Songs that just came show together with their names, but the list does not wait for these for long.
  private func show(_ isLate: Bool = false) {
    reading?.cancel()
    let list = list
    if sentEdit == nil, adds.isEmpty { patience?.cancel() }
    if !isLate, list.contains(where: { songs[$0.songID] == nil && !gone.contains($0.songID) }) {
      reading = Task { [weak self, wait] in
        do { try await wait(Self.longestRead) } catch { return }
        self?.show(true)
      }
      return
    }
    let entries = list.map { entry in
      var entry = entry
      (entry.song, entry.isGone) = (songs[entry.songID], gone.contains(entry.songID))
      return entry
    }
    let isOther = queueID != shownQueueID
    shownQueueID = queueID
    if entries != rows.songs { rows = QueueRows(entries) }
    if isOther { arrivals += 1 }
  }

  // MARK: Edits

  /// As it will be at Segno when it reads the next press, but for songs on their way there.
  private var sent: [QueueSong] { sentEdit.map { after($0, told) } ?? told }

  /// As the user sees it.
  private var list: [QueueSong] { held.reduce(sent) { list, edit in after(edit, list) } }

  private func after(_ edit: Edit, _ list: [QueueSong]) -> [QueueSong] {
    switch edit {
    // Which rows these will be only Segno knows.
    case .insert, .append, .playNext: return list
    case .remove(let ids): return list.filter { !ids.contains($0.id) }
    case .move(let ids, let target):
      guard let move = BlockMove(ids, before: target, in: list.map(\.id)) else { return list }
      let entries = Dictionary(uniqueKeysWithValues: list.map { ($0.id, $0) })
      return move.order.compactMap { entries[$0] }
    }
  }

  func remove(_ ids: Set<Int>) {
    let ids = ids.intersection(list.map(\.id))
    if !ids.isEmpty { make(.remove(ids)) }
  }

  func move(_ ids: Set<Int>, before target: Int?) {
    if BlockMove(ids, before: target, in: list.map(\.id)) != nil { make(.move(ids, before: target)) }
  }

  private func make(_ edit: Edit) {
    held.append(edit)
    show()
    sendHeld()
  }

  /// The songs are found again by their identity: their places may be others now.
  private func sendHeld() {
    var isLost = false
    while sentEdit == nil, let edit = held.first, !waits(edit) {
      held.removeFirst()
      guard let made = press(for: edit) else {
        if !hasPlace(edit) { isLost = true }
        continue
      }
      if let songs = edit.songs {
        adds.append(Addition(edit, songs))
        waitForAnswer()
        press(made)
        continue
      }
      let list = after(edit, told)
      if list.map(\.songID) == told.map(\.songID) {
        // Past one that is alike: Segno's list stays the same, and no news of it would ever come.
        told = list
        followPlace()
        continue
      }
      sentEdit = edit
      waitForAnswer()
      press(made)
    }
    show()
    if isLost { lost() }
  }

  /// For songs that will be there with Segno's next answer, or for those whose place would be another one after this edit.
  private func waits(_ edit: Edit) -> Bool {
    guard edit.songs == nil, let first = adds.first else { return false }
    // Whatever was added after one that is read waits for it in the core.
    guard first.isRead else { return true }
    let list = after(edit, told).map(\.id)
    return adds.contains { $0.gap.map { !stays($0, after: edit, list) } ?? false }
  }

  /// The core, which knows only the songs beside it, still finds this gap when the edit has made this list.
  private func stays(_ gap: Gap, after edit: Edit, _ list: [Int]) -> Bool {
    let now = told.map(\.id)
    switch edit {
    case .insert, .append, .playNext: return true
    case .remove(let ids):
      // One song beside it is not enough: the same two may follow each other somewhere else too.
      return gap.before == nil || ![gap.before, gap.after].contains { $0.map(ids.contains) ?? false }
    case .move(_, before: gap.before):
      // Also when one of them is beside the gap already.
      return false
    case .move(let ids, _):
      // The end stays the end, but what is moved there comes after the songs that were added before.
      guard let before = gap.before else { return list.last == now.last || list.last.map(ids.contains) != true }
      let isSame = { (beside: ([Int]) -> Int?) in beside(list) == beside(now) }
      return isSame { list in list.firstIndex(of: before).flatMap { $0 > 0 ? list[$0 - 1] : nil } }
        && isSame { list in
          guard let after = gap.after else { return list.first }
          return list.firstIndex(of: after).flatMap { $0 + 1 < list.count ? list[$0 + 1] : nil }
        }
    }
  }

  /// What has none can not be done any more. A removal has nothing left to do then.
  private func hasPlace(_ edit: Edit) -> Bool {
    switch edit {
    case .remove, .move(_, before: nil): true
    case .move(_, before: let target): told.contains { $0.id == target }
    case .insert, .append, .playNext: press(for: edit) != nil
    }
  }

  /// Nil when nothing is left to do, or no place for it.
  private func press(for edit: Edit) -> Press? {
    switch edit {
    case .append(let songs): return .append(songs: songs)
    case .playNext(let songs): return .playNext(songs: songs)
    case .remove(let ids):
      let indices = told.indices.filter { ids.contains(told[$0].id) }
      guard !indices.isEmpty else { return nil }
      return .remove(indices: indices.map(UInt32.init), songIds: indices.map { told[$0].songID })
    case .move(let ids, let target):
      guard let move = BlockMove(ids, before: target, in: told.map(\.id)) else { return nil }
      return .move(
        indices: move.indices.map(UInt32.init), songIds: move.indices.map { told[$0].songID }, to: UInt32(move.to))
    case .insert(let songs, let gap):
      let place = { (id: Int?) in id.flatMap { id in self.told.firstIndex { $0.id == id } } }
      // A neighbour may be gone by now.
      let start = gap.after == nil ? 0 : nil
      guard let at = gap.before == nil ? told.count : place(gap.before) ?? place(gap.after).map({ $0 + 1 }) ?? start
      else { return nil }
      return .insert(
        songs: songs, at: UInt32(at), before: at > 0 ? told[at - 1].songID : nil,
        after: at < told.count ? told[at].songID : nil)
    }
  }

  /// To the end.
  func append(_ songs: Songs) { add(.append(songs), songs) }

  /// Right after the current song, which Segno knows best.
  func playNext(_ songs: Songs) { add(.playNext(songs), songs) }

  /// Behind every edit that waits: a song may be on its way to the end.
  private func add(_ edit: Edit, _ songs: Songs) {
    if case .ids(let ids) = songs, ids.isEmpty { return }
    if !held.isEmpty { return make(edit) }
    adds.append(Addition(edit, songs))
    waitForAnswer()
    if let press = press(for: edit) { self.press(press) }
  }

  private func waitForAnswer() {
    let longest = Self.longestAnswer + Self.longestSongs * adds.count(where: \.isRead)
    patience?.cancel()
    patience = Task { [weak self, wait] in
      do { try await wait(longest) } catch { return }
      self?.giveUp()
    }
  }

  func jump(to id: Int) -> Press? {
    let list = sent
    guard let index = list.firstIndex(where: { $0.id == id }) else { return nil }
    return .jump(index: UInt32(index), songId: list[index].songID)
  }

  /// The gap before this song, or at the end, as the user sees it now.
  func gap(before target: Int?) -> Gap {
    let list = list
    let at = target.flatMap { id in list.firstIndex { $0.id == id } } ?? list.count
    return Gap(
      queueID: queueID, after: at > 0 ? list[at - 1].id : nil, before: at < list.count ? list[at].id : nil)
  }

  func insert(_ songs: Songs, at gap: Gap) {
    if case .ids(let ids) = songs, ids.isEmpty { return }
    guard gap.queueID == nil || gap.queueID == queueID else { return lost() }
    make(.insert(songs, gap))
  }

  /// The song that Play Next puts these before: the first one after the current song that is not among them.
  func next(without ids: Set<Int> = []) -> Int? {
    let list = list
    guard let place = list.firstIndex(where: { $0.id == current }) else { return list.first?.id }
    return list[(place + 1)...].first { !ids.contains($0.id) }?.id
  }

  func songIDs(from id: Int) -> [String] { list.drop { $0.id != id }.map(\.songID) }
}

extension Array {
  /// The place of the element that fits and is the nearest to `place`.
  func nearest(to place: Int, where fits: (Element) -> Bool) -> Int? {
    if indices.contains(place), fits(self[place]) { return place }
    return indices.filter { fits(self[$0]) }.min { abs($0 - place) < abs($1 - place) }
  }
}
