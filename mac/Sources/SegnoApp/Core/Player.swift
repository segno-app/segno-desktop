import Observation
import SegnoClient
import SwiftUI

/// The song at the queue's place, whichever device plays it.
struct NowSong: Equatable {
  let entry: QueueEntry
  let title: String
  let artistName: String
  let albumID: String?
  let albumName: String
  let cover: Cover?
  let durationMs: UInt64
}

/// An album a DJ will not play again. Each one is its own, also for the undo manager.
final class Dislike: Equatable, Sendable {
  let stationID: String
  let stationName: String
  let albumID: String
  let albumName: String

  init(stationID: String, stationName: String, albumID: String, albumName: String) {
    (self.stationID, self.stationName, self.albumID, self.albumName) = (stationID, stationName, albumID, albumName)
  }

  static func == (one: Dislike, other: Dislike) -> Bool { one === other }
}

/// What the player shows beside the live queue, and what it waits for.
@MainActor @Observable
final class Player {
  /// By then the core has said what became of a press (REQ-CON-06).
  nonisolated static let longestAnswer: Duration = .seconds(11)

  /// The songs of the live queue.
  fileprivate(set) var songs: [String: Song] = [:]
  /// This Mac's own, from 0 to 1.
  fileprivate(set) var volume = 1.0
  fileprivate(set) var isMuted = false
  fileprivate(set) var stations = Read<[Station]>()
  /// The DJ that was chosen and does not play yet.
  var startsStation: String?
  /// Where an album was skipped or disliked, until Segno's queue is somewhere else.
  fileprivate(set) var skipsFrom: SkipPlace?
  /// The dislike that Segno has taken, as long as its message shows.
  fileprivate(set) var disliked: Dislike?

  /// The core's last word on the live queue, with the place in the song.
  @ObservationIgnored fileprivate var told: Live?
  /// The levels that were sent to the core and did not come back yet.
  @ObservationIgnored fileprivate var levels = 0
  /// Pressed, and Segno has not answered yet.
  @ObservationIgnored fileprivate var dislikes: Dislike?
  /// The running DJ whose name was asked for.
  @ObservationIgnored fileprivate var askedFor: String?
  @ObservationIgnored fileprivate var patience: Task<Void, Never>?
  @ObservationIgnored fileprivate var reading: Task<Void, Never>?

  init() {}
}

extension Live {
  /// Without the place in the song, which is `Position`'s. So nothing else is drawn again because of it.
  var withoutPlace: Live {
    var live = self
    live.place = nil
    live.here?.place = Place(positionMs: 0, at: 0, running: false, durationMs: 0)
    return live
  }
}

/// The album that a DJ's queue is at, or the song if it has none: such a song is skipped alone. Songs that somebody adds or
/// removes meanwhile leave it the same.
struct SkipPlace: Equatable {
  let queueID: String
  let album: String?
  let song: String?

  init?(_ queue: Queue) {
    let index = Int(queue.currentIndex)
    guard queue.items.indices.contains(index) else { return nil }
    queueID = queue.id
    album = queue.albumIds.indices.contains(index) ? queue.albumIds[index] : nil
    song = album == nil ? queue.items[index] : nil
  }
}

// MARK: What the core says

extension Music {
  func follow(_ live: Live) {
    let before = now
    player.told = live
    let shown = live.withoutPlace
    if shown != self.live { self.live = shown }
    if let id = player.startsStation, live.queue?.station == id { player.startsStation = nil }
    if let place = player.skipsFrom, live.queue.flatMap(SkipPlace.init) != place { player.skipsFrom = nil }
    if let dislike = player.disliked, let before, before.entry != now?.entry, before.albumID != dislike.albumID {
      // The next song ends its message, but not the skip that the dislike itself made.
      player.disliked = nil
    }
    followPlace()
    followQueue()
    learnStation()
  }

  func follow(_ songs: [Song], missing: [String]) {
    player.songs = Dictionary(songs.map { ($0.id, $0) }) { first, _ in first }
    followPlace()
    queue.follow(player.songs, gone: Set(missing))
    followQueue()
  }

  /// A queue that is over has no current song.
  private func followQueue() { queue.follow(live?.queue, at: isOver ? nil : now?.entry) }

  func follow(volume: Double, isMuted: Bool) {
    // While a level is dragged, the core still speaks of the ones before.
    player.levels = max(0, player.levels - 1)
    if player.levels == 0 { (player.volume, player.isMuted) = (volume, isMuted) }
  }

  /// A press did not work, so nothing is waited for any more.
  func giveUp() {
    player.patience?.cancel()
    if player.startsStation != nil { player.startsStation = nil }
    if player.skipsFrom != nil { player.skipsFrom = nil }
    if player.disliked != nil { player.disliked = nil }
    queue.giveUp()
  }

  private func followPlace() {
    guard let live = player.told else { return }
    let now = now
    var place = live.here?.place ?? live.place ?? Place(positionMs: 0, at: 0, running: false, durationMs: 0)
    if isOver { place.positionMs = 0 }
    // Segno's view has the song running already, but here its sound has yet to start. An offline device may not play.
    let isStarting = live.here == nil && live.queue?.holderId == account.deviceID
    if isOver || isStarting || output?.online == false { place.running = false }
    if place.durationMs == 0 || isOver { place.durationMs = now?.durationMs ?? 0 }
    position.take(place)
  }

  /// A press that never gets an answer must not wait for ever.
  private func waitForAnswer() {
    player.patience?.cancel()
    player.patience = Task { [weak self, wait] in
      do { try await wait(Player.longestAnswer) } catch { return }
      self?.player.startsStation = nil
      self?.player.skipsFrom = nil
    }
  }
}

// MARK: What is on

extension Music {
  /// It ran to its end, and nothing follows. Play starts it again.
  var isOver: Bool {
    guard let live, let queue = live.queue else { return false }
    return queue.finished && live.here == nil && live.nextStation == nil
  }

  /// Where the live queue is paused. Its Segno point is no help here: only whole albums have one. A queue that ran to
  /// its end is not paused at the end of its last song.
  var pausedAt: LeftAt? {
    guard let song = current, !plays, live?.queue?.finished == false, position.place.positionMs > 0 else { return nil }
    return LeftAt(songID: song.songID, positionMs: position.place.positionMs, durationMs: position.place.durationMs)
  }

  /// This Mac is ahead of Segno's view while it changes the song. A queue that is over stands at its first song that the
  /// library still has.
  var now: NowSong? {
    guard let live, let queue = live.queue else { return nil }
    if isOver { return queue.items.enumerated().lazy.compactMap { self.song($1, at: $0, in: queue) }.first }
    if let here = live.here, here.songId != queue.now?.songId,
      let song = song(here.songId, at: here.index.map { Int($0) }, in: queue)
    {
      return song
    }
    guard let now = queue.now else { return nil }
    let index: UInt32? = if let here = live.here, here.songId == now.songId { here.index } else { queue.currentIndex }
    return NowSong(
      entry: QueueEntry(queueID: queue.id, index: index.map { Int($0) }, songID: now.songId),
      title: now.title, artistName: now.artistName, albumID: now.albumId, albumName: now.albumName, cover: now.cover,
      durationMs: now.durationMs)
  }

  private func song(_ id: String, at index: Int?, in queue: Queue) -> NowSong? {
    guard let song = player.songs[id] else { return nil }
    return NowSong(
      entry: QueueEntry(queueID: queue.id, index: index, songID: id), title: song.title, artistName: song.artistName,
      albumID: song.albumId, albumName: song.albumName, cover: song.cover, durationMs: song.durationMs)
  }

  /// A device that is offline is not known to play. Play then plays where Segno decides.
  var showsPause: Bool { plays && output?.online != false }

  var canGoBack: Bool { live?.canGoBack == true }

  var canGoNext: Bool { live?.canGoNext == true }

  var canSeek: Bool { canGoBack && position.place.durationMs > 0 }

  /// Not again before Segno has skipped the one before: it would skip the next album too.
  var canSkipAlbum: Bool { live?.queue?.station != nil && now != nil && player.skipsFrom == nil }

  /// A DJ's queue has neither Shuffle nor Repeat (REQ-QUE-07).
  var hasModes: Bool { live?.queue.map { $0.station == nil } == true }

  var shuffles: Bool { hasModes && live?.queue?.shuffle == true }

  var repeats: Repeat { hasModes ? live?.queue?.repeat ?? .off : .off }

  /// The cover of the song that comes by itself, if it is another one than the current song's.
  var nextCover: Cover? {
    guard let now, let queue = live?.queue, !isOver, queue.repeat != .one else { return nil }
    let next = (now.entry.index ?? Int(queue.currentIndex)) + 1
    let index = next < queue.items.count ? next : queue.repeat == .all ? 0 : nil
    let cover = index.flatMap { player.songs[queue.items[$0]]?.cover }
    return cover?.id == now.cover?.id ? nil : cover
  }

  var canDislike: Bool { canSkipAlbum && now?.albumID != nil }

  /// This Mac's volume. While the music is on another device there is none (REQ-QUE-06).
  var hasVolume: Bool { elsewhere == nil }

  /// The other device that Segno lost while it played, until somebody plays again (REQ-CON-09).
  var lost: LastPlayer? { live?.here == nil ? live?.lost : nil }

  /// The other device that the player names: where the music plays or stands, or was lost.
  var elsewhere: Elsewhere? {
    if let output {
      let state: Elsewhere.State = !output.online ? .offline : plays ? .playing : .paused
      return Elsewhere(name: output.name, kind: output.kind, state: state)
    }
    return lost.map { Elsewhere(name: $0.deviceName, kind: $0.kind, state: $0.online ? .paused : .offline) }
  }

  /// Why the music does not play, in the place of the seek bar.
  var interruption: String? {
    if let lost { return Words.lost(lost, at: position.place.positionMs) }
    return output.flatMap { $0.online ? nil : "\(Words.name(ofDevice: $0.name)) is offline" }
  }

  /// The choices of Play On, in their order.
  var players: [Device] { playOn(devices: live?.devices ?? [], ownDevice: account.deviceID) }

  func isOwn(_ device: Device) -> Bool { device.id == account.deviceID }

  /// The DJ that plays, or is about to.
  var stationID: String? { player.startsStation ?? live?.queue?.station }

  private func station(_ id: String) -> Station? { player.stations.value?.first { $0.id == id } }

  /// Until the DJs are read, a DJ's queue has its name.
  func stationName(_ id: String) -> String? {
    let name = station(id)?.name ?? (live?.queue?.station == id ? live?.queue?.name : nil)
    return name.flatMap { $0.isEmpty ? nil : $0 }
  }
}

/// Another device, as the player shows it.
struct Elsewhere: Equatable {
  enum State { case playing, paused, offline }

  let name: String
  let kind: Kind
  let state: State

  var words: String {
    let name = Words.name(ofDevice: name)
    return switch state {
    case .playing: "Playing on \(name)"
    case .paused: "Paused on \(name)"
    case .offline: "\(name) is offline"
    }
  }
}

// MARK: Presses

extension Music {
  func playOrPause() {
    if showsPause { pause() } else { play() }
  }

  func next() { core.press(press: .next) }

  func previous() { core.press(press: .previous) }

  func toggleShuffle() { core.press(press: .shuffle(on: !shuffles)) }

  /// Off, the queue, the song, and off again.
  func nextRepeat() { setRepeat(repeats == .off ? .all : repeats == .all ? .one : .off) }

  func setRepeat(_ mode: Repeat) { core.press(press: .repeat(mode: mode)) }

  func seek(to positionMs: UInt64) {
    guard canSeek else { return }
    position.ask(positionMs)
    core.press(press: .seek(positionMs: positionMs))
  }

  /// One press for a whole drag, and none when another song has begun meanwhile.
  func seek(_ drag: SeekDrag) {
    guard drag.entry == now?.entry else { return }
    seek(to: drag.ms(of: position.place.durationMs))
  }

  /// A step for VoiceOver.
  func seek(_ direction: AccessibilityAdjustmentDirection) {
    let (duration, now) = (position.place.durationMs, position.ms)
    let step = max(5_000, duration / 20)
    seek(to: direction == .increment ? min(duration, now + step) : now - min(now, step))
  }

  /// The music goes on there at the same place (REQ-CON-08).
  func move(to device: Device) { core.press(press: .transfer(deviceId: device.id)) }

  /// A level that is set is heard.
  func setVolume(_ level: Double, isMuted: Bool = false) {
    let level = min(1, max(0, level))
    player.levels += 1
    (player.volume, player.isMuted) = (level, isMuted)
    core.volume(level: level, muted: isMuted)
  }

  func toggleMute() { setVolume(player.volume, isMuted: !player.isMuted) }
}

// MARK: The DJs

extension Music {
  func skipAlbum() {
    guard canSkipAlbum else { return }
    player.skipsFrom = live?.queue.flatMap(SkipPlace.init)
    waitForAnswer()
    core.press(press: .skipAlbum)
  }

  /// A DJ goes on where it was, or starts. The one that plays plays on, and with nothing queued it starts again.
  func choose(_ station: Station) {
    if live?.queue?.station == station.id, now != nil, !isOver {
      if !showsPause { play() }
      return
    }
    start(.load(what: .station(id: station.id), index: 0, positionMs: 0))
    player.startsStation = station.id
    waitForAnswer()
  }

  func readStations() async {
    do {
      let stations = try await core.stations()
      if stations != player.stations.value { player.stations = Read(value: stations) }
    } catch {
      if player.stations.value == nil { player.stations = Read(failure: Words.of(read: error)) }
    }
  }

  /// A DJ that another device started may have come after the DJs were read.
  private func learnStation() {
    guard let id = live?.queue?.station, id != player.askedFor, station(id) == nil else { return }
    player.askedFor = id
    Task { await readStations() }
  }

  /// The album that plays never comes on this DJ again, and the next one starts.
  func dislikeAlbum() {
    guard canDislike, let now, let albumID = now.albumID, let station = live?.queue?.station else { return }
    player.skipsFrom = live?.queue.flatMap(SkipPlace.init)
    player.dislikes = Dislike(
      stationID: station, stationName: stationName(station) ?? "this DJ", albumID: albumID, albumName: now.albumName)
    waitForAnswer()
    core.press(press: .dislike(albumId: albumID))
  }

  /// Segno took it. From now on it can be undone.
  func confirmDislike(of albumID: String) {
    guard let dislike = player.dislikes, dislike.albumID == albumID else { return }
    (player.dislikes, player.disliked) = (nil, dislike)
    player.reading?.cancel()
    player.reading = Task { [weak self, wait] in
      do { try await wait(Self.readingTime) } catch { return }
      self?.heard(dislike)
    }
  }

  func undo(_ dislike: Dislike) {
    heard(dislike)
    Task {
      do {
        try await core.undoDislike(station: dislike.stationID, albumId: dislike.albumID)
      } catch {
        say("The dislike could not be undone: \(Words.of(read: error))")
      }
    }
  }

  /// The user has had the time to read it.
  func heard(_ dislike: Dislike) {
    guard player.disliked == dislike else { return }
    player.disliked = nil
    player.reading?.cancel()
  }
}
