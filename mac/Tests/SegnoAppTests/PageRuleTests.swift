import AppKit
import SegnoClient
import SwiftUI
import Testing

@testable import SegnoApp

/// The presses and reads of Home, the artist page, the playlist page and Search, on the pages themselves where a test
/// can reach them.
@Suite("Pages")
@MainActor
struct PageRuleTests {
  private let asked = Notes()
  private let core: FakeCore
  private let music: Music
  private let navigation = LibraryNavigation()
  private let search = LibrarySearch()
  private let hear: (Update) -> Void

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
    self.core = core
    let listener = try #require(heard)
    hear = { listener.update(update: $0) }
  }

  private func load(_ what: Load, _ index: UInt32 = 0, _ ms: UInt64 = 0) -> String {
    "\(Press.load(what: what, index: index, positionMs: ms))"
  }

  private var loads: [String] { asked.all.filter { $0.hasPrefix("load") } }

  private func page(_ view: some View, isInFront: Bool = true) -> some View {
    view.environment(\.isInFront, isInFront).environment(music).environment(music.theme).environment(navigation)
      .environment(search)
  }

  private func window(_ host: NSView) -> NSWindow {
    let window = NSWindow(
      contentRect: CGRect(x: 0, y: 0, width: 1_000, height: 900), styleMask: [], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    return window
  }

  /// REQ-BRW-08.
  @Test("the songs of an album can be dragged")
  func albumSongs() async throws {
    core.library.withLock {
      $0.pages["al"] = AlbumPage(album: .sample("al"), songs: ["a", "b", "c"].map { .sample($0) })
    }
    let host = NSHostingView(rootView: page(AlbumPageView(stub: AlbumStub(.sample("al")))))
    let window = window(host)
    defer { window.close() }
    func table(in view: NSView) -> NSTableView? { view as? NSTableView ?? view.subviews.lazy.compactMap(table).first }
    #expect(
      try await eventually {
        table(in: host).map { table in (0..<table.numberOfRows).filter(table.drags).count == 3 } == true
      })
  }

  private func found(_ artists: [String], of total: Int? = nil) -> Found {
    Found(
      artists: artists.map { Artist.sample($0) }, albums: [], songs: [],
      artistsTotal: UInt32(total ?? artists.count), albumsTotal: 0, songsTotal: 0,
      best: artists.isEmpty ? nil : .artists)
  }

  @Test("Home's lists each read their own order")
  func homeOrders() async throws {
    core.library.withLock {
      $0.first = [.played: [.sample("p")], .added: [.sample("a")], .bestNew: [.sample("b")]]
    }
    let host = NSHostingView(rootView: page(HomePage()))
    let window = window(host)
    defer { window.close() }
    #expect(
      try await eventually {
        music.pages.recentAlbums.value != nil && music.pages.newAlbums.value != nil
          && music.pages.bestAlbums.value != nil
      })
    #expect(music.pages.recentAlbums.value?.map(\.id) == ["p"])
    #expect(music.pages.newAlbums.value?.map(\.id) == ["a"])
    #expect(music.pages.bestAlbums.value?.map(\.id) == ["b"])
  }

  @Test("▶ on a cover resumes an unfinished album, and the one in the player only goes on (REQ-BRW-04)")
  func coverPresses() async throws {
    let left = Album.sample("al1") {
      $0.resume = ResumePoint(
        songId: "s4", index: 3, positionMs: 58_000, songDurationMs: 202_000, updatedAt: nil, updatedBy: nil)
      $0.songCount = 100
    }
    #expect(music.coverPlay(of: left).coverTitle == "Resume Song 4")
    // Too little for the mark, but ▶ resumes all the same.
    #expect(AlbumFacts.heard(left) == nil && music.playRing(of: left).map { $0 > 0.03 && $0 < 0.04 } == true)
    #expect(music.coverPlay(of: .sample("al2")) == .fromStart && music.playRing(of: .sample("al2")) == nil)
    music.press(cover: left)
    music.press(cover: .sample("al2"))
    for (state, title) in [(QueueState.paused, "Resume"), (.playing, "Play")] {
      var live = Live.sample(state: state)
      live.nowPlayingAlbumId = "al1"
      hear(.live(live: live))
      #expect(try await eventually { music.coverPlay(of: left).coverTitle == title })
      #expect(music.playRing(of: left) == nil)
      music.press(cover: left)
    }
    // While it plays, ▶ does nothing, and the first entry of the cover's menu pauses.
    let entry = music.coverPlay(of: left)
    #expect(entry.title == "Pause")
    music.press(entry, album: left.id)
    #expect(asked.all.last == "\(Press.pause)")
    let presses = asked.all.filter { $0.hasPrefix("load") || $0 == "\(Press.play)" }
    #expect(presses == [load(.album(id: "al1"), 3, 58_000), load(.album(id: "al2")), "\(Press.play)"])
  }

  @Test("the menu of the playlist that the live queue came from pauses and goes on (design guide §8)")
  func playlistMenu() async throws {
    #expect(music.playlistPlay(of: "pl") == .fromStart)
    for (state, title) in [(QueueState.paused, "Resume"), (.playing, "Pause")] {
      var live = Live.sample(state: state)
      live.queue?.playlistId = "pl"
      hear(.live(live: live))
      #expect(try await eventually { music.playlistPlay(of: "pl").title == title })
      #expect(music.playlistPlay(of: "other") == .fromStart)
      music.press(music.playlistPlay(of: "pl"), playlist: "pl")
    }
    music.press(.fromStart, playlist: "pl")
    #expect(asked.all.suffix(3) == ["\(Press.play)", "\(Press.pause)", load(.playlist(id: "pl"))])
  }

  /// SwiftUI makes the elements of a page only while something like VoiceOver asks for them.
  private func speaks(_ isOn: Bool) {
    NSApplication.shared.accessibilitySetValue(
      isOn, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
  }

  private func button(_ title: String, in element: Any) -> AnyObject? {
    // They have the methods without saying that they conform to the protocol.
    let element = element as AnyObject
    if element.accessibilityRole?() == .button, element.accessibilityLabel?() == title { return element }
    guard let children = element.accessibilityChildren?() else { return nil }
    return children.lazy.compactMap { button(title, in: $0) }.first
  }

  @Test("every cover from 64 on marks an unfinished album and says so (REQ-BRW-02)")
  func unfinished() async throws {
    defer { speaks(false) }
    speaks(true)
    func album(_ id: String, at index: UInt32) -> Album {
      .sample(id) {
        $0.songCount = 20
        $0.userRating = id == "al2" ? 4 : 0
        $0.resume = ResumePoint(
          songId: "s", index: index, positionMs: 0, songDurationMs: 200_000, updatedAt: nil, updatedBy: nil)
      }
    }
    let host = NSHostingView(
      rootView: page(
        HStack {
          AlbumTile(album: album("al1", at: 8), size: 150, detail: "")
          AlbumCover(album: album("al2", at: 8), size: 64, isBestNew: true)
          AlbumCover(album: album("al3", at: 1), size: 64)
        }))
    let window = window(host)
    defer { window.close() }
    for words in ["Album al1, Unfinished, 40 %", "Album al2, Unfinished, 40 %, Rated 4", "Album al3"] {
      #expect(try await eventually { button(words, in: host) != nil }, "\(words)")
    }
    // Playing before unfinished.
    hear(.live(live: .sample(state: .playing)))
    #expect(try await eventually { button("Album al2, \(music.playingGlyph.words), Rated 4", in: host) != nil })
  }

  @Test("the button of a playlist's page pauses it and goes on (design guide §8)")
  func playlistButton() async throws {
    defer { speaks(false) }
    speaks(true)
    let host = NSHostingView(rootView: page(PlaylistPageView(stub: PlaylistStub(id: "pl"))))
    let window = window(host)
    defer { window.close() }
    let presses = [
      (nil, "Play", load(.playlist(id: "pl"))), (QueueState.playing, "Pause", "\(Press.pause)"),
      (.paused, "Resume", "\(Press.play)"),
    ]
    for (state, title, press) in presses {
      if let state {
        var live = Live.sample(state: state)
        live.queue?.playlistId = "pl"
        hear(.live(live: live))
      }
      #expect(try await eventually { button(title, in: host) != nil }, "\(title)")
      _ = button(title, in: host)?.accessibilityPerformPress?()
      #expect(try await eventually { asked.all.last == press }, "\(title)")
    }
  }

  @Test("a playlist is deleted as the user saw it, and its page goes; a changed one stays (REQ-BRW-12)")
  func deletePlaylist() async throws {
    let navigation = LibraryNavigation()
    let playlist = Playlist(
      id: "pl", name: "Mix", comment: nil, songCount: 0, durationMs: 0, cover: nil, accent: nil, ownerId: nil,
      ownerName: nil, readOnly: false, version: 7, updatedAt: nil, mosaic: [])
    let route = LibraryRoute.playlist(PlaylistStub(playlist))
    navigation.open(route)
    let changes = music.changes

    core.library.withLock { $0.error = .NoAnswer }
    await music.delete(playlist, navigation)
    #expect(navigation.path == [route] && music.changes == changes + 1)
    #expect(music.said?.words.hasPrefix("The playlist could not be deleted: ") == true)

    core.library.withLock { ($0.error, $0.deletes) = (nil, false) }
    await music.delete(playlist, navigation)
    #expect(navigation.path == [route] && music.changes == changes + 2)
    #expect(music.said?.words == "The playlist has changed. Try again.")

    core.library.withLock { $0.deletes = true }
    await music.delete(playlist, navigation)
    #expect(navigation.path.isEmpty && music.changes == changes + 3)
    #expect(asked.all == Array(repeating: "delete pl 7", count: 3))
  }

  @Test("each of an artist's ways to play asks for its own order")
  func artistWays() {
    for way in ArtistWay.allCases { music.play(way, artist: "ar") }
    #expect(ArtistWay.allCases.map(\.title) == ["Play", "Play Newest", "Play Best Rated", "Shuffle"])
    #expect(
      loads == [
        load(.artist(id: "ar", order: .discography, shuffle: false)),
        load(.artist(id: "ar", order: .newest, shuffle: false)),
        load(.artist(id: "ar", order: .best, shuffle: false)),
        load(.artist(id: "ar", order: .discography, shuffle: true)),
      ])
  }

  @Test("a playlist's row plays its own place; a double click in a selection the row that was clicked")
  func playlistRows() {
    let list = PlaylistPage(
      playlist: Playlist(
        id: "pl", name: "Mix", comment: nil, songCount: 3, durationMs: 0, cover: nil, accent: nil, ownerId: nil,
        ownerName: nil, readOnly: false, version: 1, updatedAt: nil, mosaic: []),
      songs: [.sample("s1"), .sample("s2"), .sample("s1")])
    music.play(place: PlaylistFacts.rows(list)[1].place, of: list)
    #expect(loads == [load(.playlist(id: "pl"), 1)])
    #expect(PlaylistFacts.activated([0, 2], clicked: 2) == 2)
    #expect(PlaylistFacts.activated([2, 1], clicked: nil) == 1)
    #expect(PlaylistFacts.activated([], clicked: nil) == nil)
  }

  @Test("a searched song that waits for its album gives way to every later press")
  func laterPress() async throws {
    core.library.withLock {
      $0.pages["al1"] = AlbumPage(album: .sample("al1"), songs: [.sample("s1")])
      $0.pages["al2"] = AlbumPage(album: .sample("al2"), songs: [.sample("s2")])
      $0.takes = .milliseconds(30)
    }
    func song(_ id: String, _ album: String) -> Song {
      var song = Song.sample(id)
      song.albumId = album
      return song
    }
    music.play(song: song("s1", "al1"))
    music.play(song: song("s2", "al2"))
    #expect(try await eventually { !loads.isEmpty })
    try await Task.sleep(for: .milliseconds(150))
    #expect(loads == [load(.album(id: "al2"))])
    let later: [() -> Void] = [
      { music.play() }, { music.pause() }, { music.play(album: "x") }, { music.play(artist: "x") },
      { music.play(playlist: "x") },
    ]
    for press in later {
      music.play(song: song("s1", "al1"))
      press()
    }
    try await Task.sleep(for: .milliseconds(150))
    #expect(!loads.contains(load(.album(id: "al1"))))
  }

  @Test("Return before the results opens the top one when they are there")
  func earlyReturn() async throws {
    core.library.withLock {
      $0.found = found(["epica"])
      $0.takes = .milliseconds(300)
    }
    search.query = "epica"
    let host = NSHostingView(rootView: page(SearchPage(scope: .all)))
    let window = window(host)
    defer { window.close() }
    try await Task.sleep(for: .milliseconds(100))
    search.submit()
    #expect(try await eventually { !navigation.path.isEmpty })
    #expect(navigation.path == [.artist(ArtistStub(.sample("epica")))])
  }

  @Test("Return after a failed search opens nothing once Segno is back")
  func returnAfterFailure() async throws {
    core.library.withLock {
      $0.found = found(["epica"])
      $0.error = .NoAnswer
    }
    search.query = "epica"
    let host = NSHostingView(rootView: page(SearchPage(scope: .all)))
    let window = window(host)
    defer { window.close() }
    let key = SearchKey(query: "epica", scope: .all)
    #expect(try await eventually { music.pages[search: key].failure != nil })
    search.submit()
    try await Task.sleep(for: .milliseconds(100))
    core.library.withLock { $0.error = nil }
    music.refresh()
    #expect(try await eventually { music.pages[search: key].value != nil })
    try await Task.sleep(for: .milliseconds(100))
    #expect(navigation.path.isEmpty)
  }

  @Test("a waiting Return ends when the page is left")
  func returnLeft() async throws {
    core.library.withLock {
      $0.found = found(["epica"])
      $0.takes = .seconds(1)
    }
    search.query = "epica"
    let host = NSHostingView(rootView: page(SearchPage(scope: .all)))
    let window = window(host)
    defer { window.close() }
    try await Task.sleep(for: .milliseconds(100))
    search.submit()
    try await Task.sleep(for: .milliseconds(100))
    host.rootView = page(SearchPage(scope: .all), isInFront: false)
    // Two changes at once would be none.
    host.layoutSubtreeIfNeeded()
    try await Task.sleep(for: .milliseconds(100))
    host.rootView = page(SearchPage(scope: .all))
    #expect(try await eventually { music.pages[search: SearchKey(query: "epica", scope: .all)].value != nil })
    try await Task.sleep(for: .milliseconds(100))
    #expect(navigation.path.isEmpty)
  }

  @Test("Show All goes on after its last match, also when that came into view while the list was old")
  func showAll() async throws {
    core.library.withLock { $0.more = [0: found(["a", "b"], of: 4), 2: found(["c", "d"], of: 4)] }
    let key = SearchKey(query: "e", scope: .artists)
    music.pages[search: key] = Read(value: found(["a", "b"], of: 4), change: -1)
    search.query = "e"
    let host = NSHostingView(rootView: page(SearchPage(scope: .artists)))
    let window = window(host)
    defer { window.close() }
    #expect(try await eventually { music.pages[search: key].value?.artists.count == 4 })
    #expect(asked.all.filter { $0.hasPrefix("more") } == ["more e artists 0", "more e artists 2"])
    // Show All has its own list: the first results are not under it.
    #expect(music.pages[search: SearchKey(query: "e", scope: .all)].value == nil)
  }

  @Test("Show All has every song too: a search answers with 20 of them")
  func showAllSongs() async throws {
    func songs(_ ids: [String], of total: UInt32) -> Found {
      Found(
        artists: [], albums: [], songs: ids.map { .sample($0) }, artistsTotal: 0, albumsTotal: 0, songsTotal: total,
        best: nil)
    }
    core.library.withLock { $0.more = [0: songs(["a", "b"], of: 4), 2: songs(["b", "c", "d"], of: 4)] }
    search.query = "e"
    let host = NSHostingView(rootView: page(SearchPage(scope: .songs)))
    let window = window(host)
    defer { window.close() }
    let key = SearchKey(query: "e", scope: .songs)
    #expect(try await eventually { music.pages[search: key].value?.songs.map(\.id) == ["a", "b", "c", "d"] })
    #expect(asked.all.filter { $0.hasPrefix("more") } == ["more e songs 0", "more e songs 2"])
    // Nothing new ends the list, whatever total Segno still tells.
    let ended = SearchFacts.appending(songs([], of: 9), to: songs(["a"], of: 9), scope: .songs)
    #expect(SearchFacts.count(ended, scope: .songs) == (1, 1))
  }

  @Test("Show All goes on by itself after Segno was away, and does not ask over and over meanwhile")
  func showAllAfterNoAnswer() async throws {
    core.library.withLock {
      $0.more = [0: found(["a", "b"], of: 4), 2: found(["c", "d"], of: 4)]
      $0.error = .NoAnswer
    }
    let key = SearchKey(query: "e", scope: .artists)
    music.pages[search: key] = Read(value: found(["a", "b"], of: 4), change: music.changes)
    search.query = "e"
    let host = NSHostingView(rootView: page(SearchPage(scope: .artists)))
    let window = window(host)
    defer { window.close() }
    let more = { asked.all.filter { $0.hasPrefix("more") } }
    #expect(try await eventually { more() == ["more e artists 2"] })
    try await Task.sleep(for: .milliseconds(200))
    #expect(more().count == 1)
    core.library.withLock { $0.error = nil }
    music.refresh()
    #expect(try await eventually { music.pages[search: key].value?.artists.count == 4 })
    #expect(more() == ["more e artists 2", "more e artists 0", "more e artists 2"])
  }

  @Test("a shelf's pages follow each other without a gap")
  func paging() {
    #expect(Paging(page: 0, size: 4, count: 10).range == 0..<4)
    #expect(Paging(page: 1, size: 4, count: 10).range == 4..<8)
    #expect(Paging(page: 9, size: 4, count: 10) == Paging(page: 2, size: 4, count: 10))
    #expect(Paging(page: 2, size: 4, count: 10).range == 8..<10)
    #expect(Paging(page: 0, size: 0, count: 0).range == 0..<0)
  }

  @Test("an empty field leaves Search, also from Show All, but not from a page opened there")
  func searchEnds() {
    for opened in [[], [LibraryRoute.searchAll(.artists)], [.searchAll(.albums), .album(AlbumStub(id: "a"))]] {
      let navigation = LibraryNavigation()
      let search = LibrarySearch()
      navigation.select(.albums)
      search.query = "epica"
      search.queryChanged(navigation)
      for route in opened { navigation.open(route) }
      search.query = " "
      search.queryChanged(navigation)
      #expect(navigation.root == (opened.count < 2 ? .albums : .search), "\(opened)")
      #expect(navigation.path.count == (opened.count < 2 ? 0 : 2), "\(opened)")
    }
  }
}
