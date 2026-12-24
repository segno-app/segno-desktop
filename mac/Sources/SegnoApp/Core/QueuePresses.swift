import Foundation
import SegnoClient

// What a user does with the live queue and the earlier ones (REQ-QUE-03 to 05). Songs are given by `QueueSong.id`.

extension Music {
  func jump(to song: Int) { queue.jump(to: song).map(start) }

  func remove(queued songs: Set<Int>) { queue.remove(songs) }

  func move(queued songs: Set<Int>, before target: Int?) { queue.move(songs, before: target) }

  /// Right after the current song, which stays where it is.
  func playNext(queued songs: Set<Int>) {
    let songs = songs.subtracting(queue.current.map { [$0] } ?? [])
    guard queue.current != nil else { return }
    move(queued: songs, before: queue.next(without: songs))
  }

  /// A drop before a song of the queue, or at its end. False when there is nothing to do with it.
  @discardableResult
  func drop(_ drags: [MusicDrag], before target: Int?) -> Bool {
    let queued = MusicDrag.queueSongs(drags)
    if !queued.isEmpty {
      move(queued: queued, before: target)
      return true
    }
    guard let drag = MusicDrag.fromLibrary(drags) else { return false }
    insert(drag, queue.gap(before: target))
    return true
  }

  /// A drop on Now Playing.
  @discardableResult
  func dropToPlayNext(_ drags: [MusicDrag]) -> Bool {
    drop(drags, before: queue.next(without: MusicDrag.queueSongs(drags)))
  }

  /// Segno puts songs into a queue, not albums, so they are read first.
  private func insert(_ drag: MusicDrag, _ gap: LiveQueue.Gap) {
    if case .artist(let id) = drag {
      return queue.insert(.artist(id: id, order: .discography, shuffle: false), at: gap)
    }
    Task {
      do {
        queue.insert(.ids(ids: try await songIDs(of: drag)), at: gap)
      } catch {
        say(Words.of(read: error))
      }
    }
  }

  private func songIDs(of drag: MusicDrag) async throws -> [String] {
    switch drag {
    case .songs(let ids): ids
    case .album(let id): try await core.album(id: id).songs.map(\.id)
    case .disc(let id, let number):
      try await core.album(id: id).songs.filter { max(1, $0.disc ?? 1) == number }.map(\.id)
    case .playlist(let id): try await core.playlist(id: id).songs.map(\.id)
    case .queue, .artist: []
    }
  }

  // MARK: Queues

  /// An empty queue has no use for another one.
  var canStartQueue: Bool { live?.queue?.items.isEmpty == false }

  /// The one that was there stays among the earlier ones.
  func startQueue() { start(.new) }

  /// A new one with the songs from this one on.
  func startQueue(from song: Int) {
    let ids = queue.songIDs(from: song)
    if !ids.isEmpty { start(.load(what: .songs(ids: ids, name: nil), index: 0, positionMs: 0)) }
  }

  /// It goes on where it was. The live one plays on.
  func choose(_ earlier: EarlierQueue) {
    if earlier.id != live?.queue?.id {
      start(.switch(queueId: earlier.id))
    } else if !showsPause {
      play()
    }
  }

  func isPlaying(_ earlier: EarlierQueue) -> Bool { plays && earlier.id == live?.queue?.id }
}
