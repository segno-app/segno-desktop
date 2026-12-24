import SegnoClient
import SwiftUI

/// Artists, albums and songs for what is in the toolbar's field, or every match of one kind (REQ-BRW-06).
/// Results come while typing, after 250 ms; Return opens the top one.
struct SearchPage: View {
  private static let typed: Duration = .milliseconds(250)

  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  @Environment(LibrarySearch.self) private var search
  @Environment(\.isInFront) private var isInFront
  let scope: SearchScope

  @State private var width = PageWidth.last
  @State private var place = ScrollPosition()
  /// The last query Segno answered: its results stay while the next one is asked.
  @State private var answered = ""
  /// Return was pressed before the results came.
  @State private var waiting: String?
  @State private var isLoadingMore = false
  /// The end of the list came into view while the list was older than the last change.
  @State private var wantsMore = false
  /// What the page showed when it was last in front. Coming there, it does not wait: its news are old.
  @State private var shownQuery: String?

  private var query: String { search.query.trimmingCharacters(in: .whitespacesAndNewlines) }

  private struct Reason: Equatable {
    let query: String
    let change: Int?
  }

  var body: some View {
    let layout = SearchLayout(width: width)
    let read = music.pages[search: key(query)]
    let shown = read.value != nil ? query : answered
    let found = read.failure != nil ? nil : music.pages[search: key(shown)].value
    ScrollView {
      VStack(alignment: .leading, spacing: 32) {
        if let failure = read.failure, !query.isEmpty {
          FailureView(title: "Search Failed", message: failure).frame(maxWidth: .infinity).padding(.top, 80)
        } else if let found {
          if found.artists.isEmpty, found.albums.isEmpty, found.songs.isEmpty {
            ContentUnavailableView.search(text: shown).frame(maxWidth: .infinity).padding(.top, 80)
          }
          if !found.artists.isEmpty, scope == .all || scope == .artists { artists(found, layout) }
          if !found.albums.isEmpty, scope == .all || scope == .albums { albums(found, layout) }
          if !found.songs.isEmpty, scope == .all || scope == .songs { songs(found) }
        } else if !query.isEmpty {
          LoadingView().id(query)
        }
      }
      .pageContent(margin: layout.margin)
    }
    // Other results begin at their top.
    .scrollPosition($place)
    .onChange(of: shown) { place.scrollTo(edge: .top) }
    .measuresPageWidth($width)
    .navigationTitle(title)
    .shows(.playing)
    .task(id: Reason(query: query, change: isInFront ? music.changes : nil)) { await load() }
    .onChange(of: search.submits) { submit() }
    // A Return for another query is over, and so is one for a page that the user has left.
    .onChange(of: query) {
      if waiting != query { waiting = nil }
      wantsMore = false
    }
    .onChange(of: isInFront) { if !isInFront { waiting = nil } }
  }

  private var title: String {
    switch scope {
    case .all: "Search"
    case .artists: "Artists: \(query)"
    case .albums: "Albums: \(query)"
    case .songs: "Songs: \(query)"
    }
  }

  private func key(_ query: String) -> SearchKey { SearchKey(query: query, scope: scope) }

  private func load() async {
    let query = query
    let arrives = shownQuery != query
    shownQuery = isInFront ? query : nil
    guard isInFront, !query.isEmpty else { return }
    let place: ReferenceWritableKeyPath<PageMemory, Read<Found>> = \.[search: key(query)]
    let has = music.pages[keyPath: place]
    if has.change != music.changes {
      // Not for every letter.
      let wait = has.value == nil ? Self.typed : settling(music, arrives: arrives)
      do { try await Task.sleep(for: wait) } catch { return }
      let scope = scope
      let shown = has.value.map { SearchFacts.count($0, scope: scope).have } ?? 0
      await music.read(place) { core in
        if scope == .all { return try await core.search(text: query) }
        return try await SearchFacts.list(core, query: query, scope: scope, atLeast: shown)
      }
    }
    guard !Task.isCancelled else { return }
    if music.pages[keyPath: place].value != nil { answered = query }
    if waiting == query {
      waiting = nil
      openTopResult()
    }
    if wantsMore {
      wantsMore = false
      loadMore()
    }
  }

  /// Return on the Search page itself, now or when this query's results are there.
  private func submit() {
    guard scope == .all, navigation.path.isEmpty, !query.isEmpty else { return }
    let read = music.pages[search: key(query)]
    if read.value != nil {
      openTopResult()
    } else if read.failure == nil {
      // Not after a failure: results that come minutes later open nothing by themselves.
      waiting = query
    }
  }

  private func openTopResult() {
    guard navigation.path.isEmpty, let found = music.pages[search: key(query)].value,
      let route = SearchFacts.topResult(found)
    else { return }
    navigation.open(route)
  }

  /// Show All: Segno's next matches of this kind, when the last ones scroll into view.
  private func loadMore() {
    let query = query
    let scope = scope
    let place: ReferenceWritableKeyPath<PageMemory, Read<Found>> = \.[search: key(query)]
    let has = music.pages[keyPath: place]
    guard scope != .all, !isLoadingMore, let found = has.value else { return }
    let (have, total) = SearchFacts.count(found, scope: scope)
    guard have < total else { return }
    // After a change the whole list is read again first: `load` goes on then.
    guard has.change == music.changes else {
      wantsMore = true
      return
    }
    isLoadingMore = true
    Task {
      await music.read(place) { core in try await SearchFacts.more(core, to: found, query: query, scope: scope) }
      isLoadingMore = false
      // Segno did not answer. The list is read again once it is back, and then goes on: no try after a try.
      let now = music.pages[keyPath: place]
      guard self.query == query, let value = now.value,
        case (have, let total) = SearchFacts.count(value, scope: scope), have < total
      else { return }
      // It may have been read again already.
      if now.change != has.change { loadMore() } else { wantsMore = true }
    }
  }

  private func artists(_ found: Found, _ layout: SearchLayout) -> some View {
    let isBest = found.best == .artists
    return tiles("Artists", found.artists, id: \.id, total: Int(found.artistsTotal), all: .artists, layout) {
      SearchArtistTile(artist: $0, isBest: isBest && $0.id == found.artists.first?.id, width: $1)
    }
  }

  private func albums(_ found: Found, _ layout: SearchLayout) -> some View {
    let isBest = found.best == .albums
    return tiles("Albums", found.albums, id: \.id, total: Int(found.albumsTotal), all: .albums, layout) {
      SearchAlbumTile(album: $0, isBest: isBest && $0.id == found.albums.first?.id, width: $1)
    }
  }

  /// Two rows of a kind, or on the page of `all` every one of it.
  private func tiles<Item, Tile: View>(
    _ title: String, _ items: [Item], id: KeyPath<Item, String>, total: Int, all: SearchScope, _ layout: SearchLayout,
    @ViewBuilder tile: @escaping (Item, Covers.Width) -> Tile
  ) -> some View {
    let shown = scope == all ? items : Array(items.prefix(layout.columns * SearchLayout.rows))
    return VStack(alignment: .leading, spacing: 12) {
      heading(title, total: total, shown: shown.count, all: all)
      let column = GridItem(.flexible(), spacing: 24, alignment: .leading)
      LazyVGrid(columns: Array(repeating: column, count: layout.columns), alignment: .leading, spacing: 4) {
        // The list keeps every row it has shown, and with it the picture: a thousand large ones are over 500 MB.
        let sharp = Set(shown.prefix(20).map { $0[keyPath: id] })
        ForEach(shown, id: id) { item in
          tile(item, sharp.contains(item[keyPath: id]) ? .standard : .small)
            .onAppear { if scope == all, item[keyPath: id] == shown.last?[keyPath: id] { loadMore() } }
        }
      }
    }
  }

  private func heading(_ title: String, total: Int, shown: Int, all: SearchScope) -> some View {
    HStack {
      CountedHeading(title: title, total: total)
      Spacer(minLength: 8)
      if scope == .all, total > shown { ShowAllButton { navigation.open(.searchAll(all)) } }
    }
    .frame(height: 24)
  }

  private func songs(_ found: Found) -> some View {
    let songs = found.songs
    let isBest = found.best == .songs
    return VStack(alignment: .leading, spacing: 12) {
      heading("Songs", total: Int(found.songsTotal), shown: songs.count, all: .songs)
      LazyVStack(alignment: .leading, spacing: 0) {
        ForEach(songs, id: \.id) { song in
          SearchSongRow(song: song, isBest: isBest && song.id == songs.first?.id)
            .onAppear { if scope == .songs, song.id == songs.last?.id { loadMore() } }
        }
      }
    }
  }
}

/// A picture of 52 with two lines beside it. A click opens it. The best result has a box and the Return sign.
private struct SearchTile<Picture: View>: View {
  let title: String
  let playing: PlayingGlyph?
  var isArtist = false
  let line: String
  let isBest: Bool
  let open: () -> Void
  @ViewBuilder let picture: Picture

  var body: some View {
    Button(action: open) {
      HStack(spacing: 12) {
        picture
        VStack(alignment: .leading, spacing: 2) {
          PlayingTitle(title: title, playing: playing, isArtist: isArtist)
          Text(line).font(.system(size: 12)).foregroundStyle(Ink.secondary).lineLimit(1)
        }
        Spacer(minLength: 0)
        // 12 from the box's end, which is 6 outside.
        if isBest { ReturnSign().padding(.trailing, 6) }
      }
      .frame(height: 60)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .hoverPlate(isSelected: false, isBoxed: isBest)
  }
}

private struct ReturnSign: View {
  static let words = "opens with Return"

  var body: some View {
    Image(systemName: "return").font(.system(size: 13)).foregroundStyle(Ink.secondary)
  }
}

/// "2 albums" under the name.
private struct SearchArtistTile: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let artist: Artist
  let isBest: Bool
  let width: Covers.Width

  var body: some View {
    let playing = music.playingArtistID == artist.id ? music.playingGlyph : nil
    let albums = counted(artist.albumCount, "album")
    SearchTile(title: artist.name, playing: playing, isArtist: true, line: albums, isBest: isBest, open: open) {
      CoverView(
        cover: artist.cover, size: SearchLayout.picture, width: width, isCircle: true, placeholder: "person.fill")
    }
    .dragsMusic(.artist(artist.id), title: artist.name, cover: artist.cover)
    .contextMenu { ArtistMenu(artist: artist, open: open) }
    .accessibilityLabel([artist.name, playing?.words, isBest ? ReturnSign.words : nil, albums].spoken)
  }

  private func open() { navigation.open(.artist(ArtistStub(artist))) }
}

/// "artist · year" under the name, and ▶ over the cover plays.
private struct SearchAlbumTile: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let album: Album
  let isBest: Bool
  let width: Covers.Width
  @State private var isHovered = false

  var body: some View {
    let play = music.coverPlay(of: album).coverTitle
    let facts = AlbumFacts.tileLine(album)
    SearchTile(
      title: album.name, playing: music.currentAlbumID == album.id ? music.playingGlyph : nil, line: facts,
      isBest: isBest
    ) {
      navigation.open(.album(AlbumStub(album)))
    } picture: {
      CoverView(cover: album.cover, size: SearchLayout.picture, width: width)
        .overlay {
          if isHovered {
            RowPlayOverlay(size: SearchLayout.picture, help: play, ring: music.playRing(of: album)) {
              music.press(cover: album)
            }
          }
        }
    }
    .onHover { isHovered = $0 }
    .readsPageCover(album.cover)
    .dragsMusic(.album(album.id), title: album.name, cover: album.cover)
    .contextMenu { AlbumMenu(album: album) }
    .accessibilityLabel([music.words(for: album), isBest ? ReturnSign.words : nil, facts].spoken)
    .accessibilityAction(named: play) { music.press(cover: album) }
  }
}

extension [String?] {
  fileprivate var spoken: String { compactMap(\.self).filter { !$0.isEmpty }.joined(separator: ", ") }
}

/// A 30 pt cover (▶ over it plays), the title, "artist · album", the length. A double click plays: a single one never
/// starts the music except on a ▶.
private struct SearchSongRow: View {
  private static let cover: CGFloat = 30

  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let song: Song
  let isBest: Bool
  @State private var isHovered = false

  var body: some View {
    let detail = line(song.artistName, song.albumName)
    HStack(spacing: 12) {
      CoverView(cover: song.cover, size: Self.cover, width: .small)
        .overlay {
          if isHovered { RowPlayOverlay(size: Self.cover, help: "Play \(song.title)") { music.play(song: song) } }
        }
      VStack(alignment: .leading, spacing: 1) {
        PlayingTitle(
          title: song.title, playing: music.current?.songID == song.id ? music.playingGlyph : nil, size: 14)
        Text(detail).font(.system(size: 12)).foregroundStyle(Ink.secondary).lineLimit(1)
      }
      Spacer(minLength: 8)
      if isBest { ReturnSign() }
      Text(AlbumFacts.length(of: song, left: music.pausedAt))
        .font(.system(size: 12).monospacedDigit())
        .foregroundStyle(Ink.secondary)
    }
    .frame(height: 40)
    .contentShape(Rectangle())
    .hoverPlate(isSelected: false, isBoxed: isBest)
    .onHover { isHovered = $0 }
    .onTapGesture(count: 2) { music.play(song: song) }
    .dragsMusic(.songs([song.id]), title: song.title, cover: song.cover)
    .contextMenu {
      SongMenu(songIDs: [song.id], play: { music.play(song: song) }, showArtist: showArtist, showAlbum: showAlbum)
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(
      [
        song.title, isBest ? ReturnSign.words : nil, detail,
        music.current?.songID == song.id ? music.playingGlyph.words : nil,
      ].spoken
    )
    .accessibilityAction(named: "Play") { music.play(song: song) }
  }

  private var showArtist: (() -> Void)? {
    song.artist.map { artist in { navigation.open(.artist(artist)) } }
  }

  private var showAlbum: (() -> Void)? {
    song.album.map { album in { navigation.open(.album(album)) } }
  }
}
