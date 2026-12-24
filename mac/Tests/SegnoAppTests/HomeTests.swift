import Foundation
import SegnoClient
import Testing

@testable import SegnoApp

/// Home (REQ-BRW-02): the large cover and the wall, the readouts, the ring and the layout.
@Suite("Home")
struct HomeTests {
  private func album(_ id: String, _ change: (inout Album) -> Void = { _ in }) -> Album {
    Album.sample(id) {
      $0.songCount = 10
      change(&$0)
    }
  }

  private func point(index: UInt32 = 2, position: UInt64 = 30_000) -> ResumePoint {
    ResumePoint(
      songId: "s", index: index, positionMs: position, songDurationMs: 60_000, updatedAt: nil, updatedBy: nil)
  }

  @Test("the large cover is the newest album that is not in the player; it and that one leave the wall")
  func bigSlot() {
    let albums = ["p", "a", "b"].map { album($0) }
    var played = HomePlayed(albums) { $0.id == "p" }
    #expect(played.hero?.id == "a" && played.wall.map(\.id) == ["b"])
    // Further down too, in Segno's order.
    played = HomePlayed(albums) { $0.id == "a" }
    #expect(played.hero?.id == "p" && played.wall.map(\.id) == ["b"])
    played = HomePlayed([albums[0]]) { $0.id == "p" }
    #expect(played.hero == nil && played.wall.isEmpty)
  }

  @Test("the ring shows the part heard, from a tenth on (design guide §4)")
  func heard() {
    let part = AlbumFacts.heard(album("a") { $0.resume = point() })
    #expect(abs((part ?? 0) - 0.25) < 0.0001)
    #expect(AlbumFacts.heard(album("a")) == nil)
    #expect(AlbumFacts.heard(album("a") { $0.resume = point(index: 0, position: 30_000) }) == nil)
    #expect(AlbumFacts.heard(album("a") { $0.resume = point(index: 12) }) == 1)
    #expect(CoverMarks(cover: 76).ring == 12 && CoverMarks(cover: 214).ring == 14)
    #expect([0.01, 0.5, 1].map(PlayRing.drawn) == [0.05, 0.5, 0.95])
  }

  @Test("the readouts: when an album was started and the song it stopped at, and an album's year")
  func readouts() {
    let now = Date(timeIntervalSince1970: 1_800_000_000)
    func started(_ days: UInt64) -> UInt64 { 1_800_000_000_000 - days * 86_400_000 }
    #expect(HomeFacts.readout(album("a"), now: now) == "Album a")
    #expect(HomeFacts.readout(album("a") { $0.lastStartedAt = started(0) }, now: now) == "Album a · today")
    #expect(HomeFacts.readout(album("a") { $0.lastStartedAt = started(1) }, now: now) == "Album a · yesterday")
    let left = album("a") {
      $0.lastStartedAt = started(3)
      $0.resume = point()
    }
    #expect(HomeFacts.readout(left, now: now) == "Album a · 3 days ago · 3/10")
    let best = album("a") {
      $0.year = 2025
      $0.originalYear = 1999
    }
    #expect(HomeFacts.bestReadout(best) == "Album a · Epica · 1999")
  }

  @Test("fewer than four covers of a playlist repeat in order")
  func mosaic() {
    #expect(HomeFacts.mosaic([1]) == [1, 1, 1, 1])
    #expect(HomeFacts.mosaic([1, 2, 3]) == [1, 2, 3, 1])
    #expect(HomeFacts.mosaic([Int]()).isEmpty)
  }

  @Test("the layout at 1280 with the queue and in the narrowest page")
  func layout() {
    let wide = HomeLayout(width: 984)
    #expect(wide.heroSize == 214 && wide.wallTile == 83)
    #expect(wide.wallColumns == 7 && wide.wallPage == 14)
    #expect(wide.shelfColumns == 6 && wide.shelfCover == 134)
    #expect(wide.bestColumns == 8 && wide.bestCover == 99 && wide.bestPage == 16)
    #expect(wide.playlistColumns == 2 && wide.playlistRows == 3 && wide.playlistPage == 6)
    let narrow = HomeLayout(width: LibraryView.least.width)
    #expect(narrow.margin == 24 && narrow.wallColumns == 3 && narrow.wallTile == 89 && narrow.heroSize == 226)
    #expect(narrow.bestColumns == 5 && narrow.bestCover == 97)
    #expect(narrow.playlistColumns == 1 && narrow.playlistRows == 4)
  }

  @Test("at every width the top fills the page: tiles of 76 or more, from ten columns growing to 104")
  func wallGrowth() {
    var last = HomeLayout(width: LibraryView.least.width)
    for width in stride(from: LibraryView.least.width + 8, through: 2_400, by: 8) {
      let layout = HomeLayout(width: width)
      let rows = [
        (layout.wallWidth, layout.wallColumns, layout.wallTile, layout.wallSpacing, HomeLayout.wallGap),
        (layout.contentWidth, layout.shelfColumns, layout.shelfCover, layout.shelfSpacing, HomeLayout.shelfGap),
        (layout.contentWidth, layout.bestColumns, layout.bestCover, layout.bestSpacing, HomeLayout.bestColumnGap),
      ]
      for (row, columns, cover, spacing, gap) in rows {
        // The last cover ends at the right edge, and the gaps take only what whole points leave over.
        #expect(abs(CGFloat(columns) * cover + CGFloat(columns - 1) * spacing - row) < 0.01, "width \(width)")
        #expect(spacing >= gap && spacing < gap + 2.5, "width \(width), \(spacing)")
      }
      #expect(layout.wallColumns >= 3 && layout.wallTile >= HomeLayout.wallTile, "width \(width)")
      #expect(layout.wallTile <= HomeLayout.wallTileMax || layout.wallColumns < 10, "width \(width)")
      if layout.margin == last.margin { #expect(layout.wallColumns >= last.wallColumns, "width \(width)") }
      #expect(layout.bestCover <= HomeLayout.bestCoverMax && layout.bestColumns >= 4)
      #expect(layout.shelfCover <= HomeLayout.shelfCoverMax)
      last = layout
    }
    let grown = HomeLayout(width: 1_480)
    #expect(grown.wallColumns == 10 && grown.wallTile == 101 && grown.heroSize == 250)
    #expect(HomeLayout.wall(1_099) == (83, 9) && HomeLayout.wall(1_100) == (76, 10))
    #expect(HomeLayout.wall(1_447).columns == 10 && HomeLayout.wall(1_448) == (96, 11))
  }

  @MainActor
  @Test("the album that plays is the live view's, before that the one Segno marked")
  func nowPlaying() async throws {
    var heard: (any Listener)?
    let music = try Music(
      account: SignedIn(
        address: "http://localhost:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "mac"),
      start: { listener in
        heard = listener
        return FakeCore(Notes().note)
      }, signedOut: { _ in })
    let marked = album("x") { $0.progress = .playing }
    #expect(music.isNowPlaying(marked))
    var live = Live.sample(state: .playing)
    live.nowPlayingAlbumId = "y"
    heard?.update(update: .live(live: live))
    #expect(try await eventually { music.live != nil })
    #expect(!music.isNowPlaying(marked) && music.isNowPlaying(album("y")))
    // Paused for so long that Segno names it no more, it is still in the player.
    live.nowPlayingAlbumId = nil
    live.queue?.state = .paused
    live.here = nil
    heard?.update(update: .live(live: live))
    #expect(try await eventually { !music.isNowPlaying(album("y")) })
    let paused = album(try #require(music.currentAlbumID))
    #expect(!music.isNowPlaying(paused) && music.isInPlayer(paused) && !music.isInPlayer(album("y")))
  }
}
