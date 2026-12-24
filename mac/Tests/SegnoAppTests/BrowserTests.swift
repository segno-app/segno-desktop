import Foundation
import SegnoClient
import Testing

@testable import SegnoApp

/// The Artists browser: letters, filter, type-select and the layout per width.
@Suite("Artists")
struct BrowserTests {
  private let artists = [
    ("Amaranthe", "A"), ("Amorphis", "A"), ("BABYMETAL", "B"), ("Ólafur Arnalds", "O"), ("Øresund", "O"),
    ("Æther Realm", "#"),
  ].map { Artist.sample($0.0, letter: $0.1) }

  @Test("artists sit under Segno's letters in Segno's order; the filter ignores case and accents")
  func groups() {
    let groups = ArtistGroup.of(artists, filter: "")
    #expect(groups.map(\.letter) == ["A", "B", "O", "#"])
    #expect(groups[0].artists.map(\.name) == ["Amaranthe", "Amorphis"])
    #expect(ArtistGroup.of(artists, filter: "olaf").flatMap(\.artists).map(\.name) == ["Ólafur Arnalds"])
    #expect(ArtistGroup.of(artists, filter: "ore").flatMap(\.artists).map(\.name) == ["Øresund"])
    #expect(ArtistGroup.of(artists, filter: "MORPH").map(\.letter) == ["A"])
    #expect(ArtistGroup.of(artists, filter: "zzz").isEmpty)
  }

  @Test("type-select finds the first name that starts with what was typed")
  func typeSelect() {
    let groups = ArtistGroup.of(artists, filter: "")
    #expect(ArtistGroup.match("amo", in: groups)?.name == "Amorphis")
    #expect(ArtistGroup.match("aether r", in: groups)?.name == "Æther Realm")
    #expect(ArtistGroup.match("", in: groups) == nil)
  }

  @Test("the filter and type-select read the sort name too")
  func sortNames() {
    let ocean = Artist.sample("The Ocean", letter: "O") { $0.sortName = "Ocean" }
    let groups = ArtistGroup.of([ocean], filter: "")
    #expect(ArtistGroup.match("oc", in: groups)?.name == "The Ocean")
    #expect(ArtistGroup.of([ocean], filter: "the oc").flatMap(\.artists) == [ocean])
    let beatles = Artist.sample("The Beatles", letter: "B") { $0.sortName = "Beatles, The" }
    #expect(ArtistGroup.of([beatles], filter: "beatles, the").flatMap(\.artists) == [beatles])
  }

  @Test("three columns of rows at 1280 with the queue, fewer when narrow; whole circles at every width")
  func layout() {
    #expect(ArtistsLayout(width: 984).columns == 3)
    #expect(ArtistsLayout(width: 640).columns == 2)
    #expect(ArtistsLayout(width: 504).columns == 1)
    #expect(ArtistsLayout(width: 984).recentColumns == 7)
    for width in stride(from: CGFloat(400), through: 1_800, by: 8) {
      let layout = ArtistsLayout(width: width)
      let item = ArtistsLayout.recentCircle + 16
      let used = CGFloat(layout.recentColumns) * item + CGFloat(layout.recentColumns - 1) * layout.recentGap
      #expect(used <= layout.contentWidth + 0.5, "width \(width)")
    }
  }

  @Test("two genres at most")
  func genreLine() {
    #expect(ArtistFacts.genreLine(["Symphonic Metal", "Metal", "Gothic"]) == "Symphonic Metal · Metal")
    #expect(ArtistFacts.genreLine([]) == "")
  }
}

/// The artist page's sections and words (REQ-BRW-05).
@Suite("Artist page")
struct DiscographyTests {
  private func album(_ id: String, _ section: SegnoClient.Section) -> Album {
    Album.sample(id) { $0.section = section }
  }

  @Test("a section for each type of release, only those with albums; newest first turns each around")
  func shelves() {
    let albums = [
      album("a", .albums), album("e", .eps), album("b", .albums), album("x", .appearsOn),
    ]
    let shelves = Discography.shelves(of: albums, newestFirst: false, grouped: true)
    #expect(shelves.map(\.title) == ["Albums", "EPs", "Appears On"])
    #expect(shelves[0].albums.map(\.id) == ["a", "b"])
    #expect(Discography.shelves(of: albums, newestFirst: true, grouped: true)[0].albums.map(\.id) == ["b", "a"])
    let kinds: [SegnoClient.Section] = [
      .appearsOn, .interviews, .bootlegs, .demos, .remixes, .soundtracks, .compilations, .live, .singles, .eps, .albums,
    ]
    #expect(
      Discography.shelves(of: kinds.map { album("\($0)", $0) }, newestFirst: false, grouped: true).map(\.title) == [
        "Albums", "EPs", "Singles", "Live", "Compilations", "Soundtracks", "Remixes", "Demos", "Bootlegs",
        "Interviews", "Appears On",
      ])
  }

  @Test("without groups it is one list by year, in which each row says what it is")
  func oneList() {
    func album(_ id: String, _ section: SegnoClient.Section, _ year: Int32?) -> Album {
      Album.sample(id) { ($0.section, $0.year, $0.durationMs, $0.artistName) = (section, year, 300_000, "Epica") }
    }
    // As Segno sends them: one section after the other.
    var albums = [
      album("a", .albums, 2003), album("b", .albums, 2009), album("n", .albums, nil), album("e", .eps, 2003),
      album("l", .live, 2006), album("x", .appearsOn, 2005),
    ]
    let ids = { (newestFirst: Bool) in
      Discography.shelves(of: albums, newestFirst: newestFirst, grouped: false).map { $0.albums.map(\.id).joined() }
    }
    #expect(ids(false) == ["naexlb"] && ids(true) == ["blxean"])
    // The year of the first release.
    albums[1].originalYear = 2004
    #expect(ids(false) == ["naebxl"])
    #expect(Discography.shelves(of: albums, newestFirst: false, grouped: false)[0].title == "Releases")
    #expect(Discography.shelves(of: [], newestFirst: false, grouped: false).isEmpty)

    let words = { (grouped: Bool) in albums.map { Discography.rowLine($0, grouped: grouped) } }
    #expect(words(false) == ["5m", "5m", "5m", "5m · EP", "5m · Live", "Epica · 5m · Appears On"])
    #expect(words(true) == ["5m", "5m", "5m", "5m", "5m", "Epica · 5m"])
  }

  @Test("songs, plays and the mean rating, each left out when unknown")
  func facts() {
    let now = Date(timeIntervalSince1970: 1_800_000_000)
    let artist = Artist.sample("a") {
      $0.genres = ["Metal"]
      $0.songCount = 186
      $0.playCount = 78
      $0.lastPlayedAt = UInt64(1_800_000_000_000)
      $0.meanRating = 4
    }
    let facts = Discography.facts(artist, now: now)
    #expect(facts.tags == ["Metal"])
    #expect(facts.rows.map(\.value) == ["186", "78 · last today", "★ 4.0"])
    #expect(Discography.facts(.sample("b"), now: now).rows.isEmpty)
  }

  @Test("the artist page's title is 44")
  @MainActor
  func titles() {
    let size = CGSize(width: 984, height: 760)
    #expect(DetailLayout(size: size, title: "Epica", kind: .artist).titleSize == 44)
  }
}

/// The playlist page's words.
@Suite("Playlist page")
struct PlaylistTests {
  private func playlist(_ change: (inout Playlist) -> Void = { _ in }) -> Playlist {
    var playlist = Playlist(
      id: "p", name: "Mix", comment: nil, songCount: 11, durationMs: 2_880_000, cover: nil, accent: nil, ownerId: nil,
      ownerName: nil, readOnly: false, version: 1, updatedAt: nil, mosaic: [])
    change(&playlist)
    return playlist
  }

  @Test("songs, length and, from several albums, how many")
  func headerLine() {
    var stub = PlaylistStub(id: "p")
    stub.songCount = 1
    #expect(PlaylistFacts.headerLine(nil, stub: stub) == "1 song")
    let songs = ["a", "b"].map { id in
      var song = Song.sample(id)
      song.albumId = id
      return song
    }
    let page = PlaylistPage(playlist: playlist(), songs: songs)
    #expect(PlaylistFacts.headerLine(page, stub: stub) == "11 songs · 48m · from 2 albums")
    let one = PlaylistPage(playlist: playlist(), songs: [songs[0]])
    #expect(PlaylistFacts.headerLine(one, stub: stub) == "11 songs · 48m")
    #expect(PlaylistFacts.rowLine(one.playlist) == "11 songs · 48m")
    #expect(PlaylistFacts.rowLine(playlist { ($0.songCount, $0.durationMs) = (0, 0) }) == "0 songs")
  }

  @Test("a long title wraps to three lines at 30, then gets smaller, down to 22")
  @MainActor
  func titleLayout() {
    let size = CGSize(width: 990, height: 790)
    let short = DetailLayout(size: size, title: "Liked", kind: .playlist)
    #expect(short.titleSize == 30 && short.titleLines == 1)
    let setlist = "[Setlist] THE PAPER LANTERNS - Riverside Concert Hall - 2026-11-15"
    let wrapped = DetailLayout(size: size, title: setlist, kind: .playlist)
    #expect(wrapped.titleSize == 30)
    #expect((2...3).contains(wrapped.titleLines))
    let long = String(repeating: "A very long setlist name ", count: 8)
    let shrunk = DetailLayout(size: size, title: long, kind: .playlist)
    #expect(shrunk.titleSize < 30 && shrunk.titleSize >= 22)
    #expect(shrunk.titleLines == 3)
    #expect(short.cover == 376)
  }

  @Test("who made it and when it was changed, as far as Segno says")
  func madeBy() {
    let now = Date(timeIntervalSince1970: 1_800_000_000)
    let week = UInt64(1_800_000_000_000 - 8 * 86_400_000)
    let both = playlist {
      $0.ownerName = "alice"
      $0.updatedAt = week
    }
    #expect(PlaylistFacts.madeBy(both, now: now) == "Made by alice · updated a week ago")
    #expect(PlaylistFacts.madeBy(playlist { $0.updatedAt = week }, now: now) == "Updated a week ago")
    #expect(PlaylistFacts.madeBy(playlist(), now: now) == nil)
    #expect(PlaylistFacts.madeBy(nil, now: now) == nil)
  }
}

/// Search (REQ-BRW-06).
@Suite("Search")
struct SearchTests {
  private func found(artists: [Artist] = [], albums: [Album] = [], songs: [Song] = []) -> Found {
    Found(
      artists: artists, albums: albums, songs: songs, artistsTotal: UInt32(artists.count),
      albumsTotal: UInt32(albums.count), songsTotal: UInt32(songs.count), best: nil)
  }

  @Test("Return opens the first of the kind that the core calls the best, and a song's album")
  func topResult() {
    var song = Song.sample("s")
    song.albumId = "x"
    var all = found(artists: [.sample("Epica"), .sample("Epica Choir")], albums: [.sample("Omega")], songs: [song])
    #expect(SearchFacts.topResult(all) == nil)
    all.best = .artists
    #expect(SearchFacts.topResult(all) == .artist(ArtistStub(all.artists[0])))
    all.best = .albums
    #expect(SearchFacts.topResult(all) == .album(AlbumStub(all.albums[0])))
    all.best = .songs
    #expect(SearchFacts.topResult(all) == .album(AlbumStub(id: "x")))
  }

  @Test("Show All adds what is new and stops where nothing is")
  func appending() {
    var first = found(artists: [.sample("a")])
    first.artistsTotal = 3
    var next = found(artists: [.sample("a"), .sample("b")])
    next.artistsTotal = 3
    let both = SearchFacts.appending(next, to: first, scope: .artists)
    #expect(both.artists.map(\.id) == ["a", "b"] && both.artistsTotal == 3)
    let ended = SearchFacts.appending(found(), to: both, scope: .artists)
    #expect(ended.artistsTotal == 2)
  }

  @Test("three columns at 1280 with the queue, one when narrow")
  func layout() {
    #expect(SearchLayout(width: 984).columns == 3)
    #expect(SearchLayout(width: 560).columns == 1)
  }
}
