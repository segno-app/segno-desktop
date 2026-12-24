import SegnoClient
import SwiftUI

/// Cover, facts, stars and songs of one album (REQ-BRW-04). What its stub knows is there at once.
struct AlbumPageView: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let stub: AlbumStub
  @State private var selection: Set<String> = []
  @AppStorage(Discography.groupedKey) private var isGrouped = true

  private var read: Read<AlbumPage> { music.pages[album: stub.id] }

  private var artist: Read<ArtistPage> {
    read.value?.album.artist.map { music.pages[artist: $0.id] } ?? Read()
  }

  var body: some View {
    let read = read
    let album = read.value?.album
    let isCurrent = music.currentAlbumID == stub.id
    let play = AlbumPlay(isCurrent: isCurrent, plays: music.plays, resume: album?.resume)
    DetailPage(title: album?.name ?? stub.name) { layout in
      VStack(alignment: .leading, spacing: 24) {
        CoverView(cover: album == nil ? stub.cover : album?.cover, size: layout.cover, width: .large)
          .shadow(color: .black.opacity(0.45), radius: 18, y: 10)
          .dragsMusic(
            .album(stub.id), title: album?.name ?? stub.name, cover: album == nil ? stub.cover : album?.cover
          )
          .contextMenu {
            // The stars are beside it.
            if let album { AlbumMenu(album: album, showsRating: false) }
          }
        DetailsBox(facts: AlbumFacts.facts(album, now: .currentMinute), left: play.point)
      }
    } header: { layout in
      AlbumHeader(stub: stub, page: read.value, play: play, layout: layout)
    } content: { layout in
      if let page = read.value {
        AlbumSongs(
          page: page, left: isCurrent ? music.pausedAt : page.album.resume.map { LeftAt($0) },
          currentSongID: isCurrent ? music.current?.songID : nil, trailing: max(layout.margin - 16, 8),
          selection: $selection)
      } else if let failure = read.failure {
        FailureView(title: "Couldn’t Load Album", message: failure)
      } else {
        LoadingView()
      }
    }
    .navigationTitle(album?.name ?? stub.name)
    .shows(colour)
    .reads(\.[album: stub.id]) { core in try await core.album(id: stub.id) }
    .reads(artistPlace) { core in try await core.artist(id: album?.artist?.id ?? "") }
    .task(id: [neighbour(-1)?.id, neighbour(1)?.id]) { await prepareNeighbours() }
    .focusedSceneValue(
      \.albumNeighbours,
      AlbumNeighbours(previous: neighbour(-1), next: neighbour(1), artist: read.value?.album.artist))
  }

  /// For the albums around this one.
  private var artistPlace: ReferenceWritableKeyPath<PageMemory, Read<ArtistPage>>? {
    guard let artist = read.value?.album.artist else { return nil }
    return \.[artist: artist.id]
  }

  /// The old colour stays until this page's own is known. Without an answer it will not be.
  private var colour: Showing {
    if let album = read.value?.album { return .own(cover: album.cover, palette: album.accent) }
    return read.failure == nil ? stub.colour ?? .loading : .playing
  }

  private func neighbour(_ direction: Int) -> Album? {
    read.value?.neighbour(direction, in: artist.value, grouped: isGrouped)
  }

  /// So that ⌃⌘← and ⌃⌘→ draw the next page from memory.
  private func prepareNeighbours() async {
    for album in [neighbour(-1), neighbour(1)].compactMap(\.self) {
      if music.pages[album: album.id].value == nil {
        await music.read(\.[album: album.id]) { try await $0.album(id: album.id) }
      }
      guard let cover = album.cover, !Task.isCancelled else { continue }
      _ = try? await music.covers.image(cover, .large)
      await music.theme.prepare(cover)
    }
  }
}

/// Where the Library menu leads from an album's page.
struct AlbumNeighbours: Equatable {
  let previous: Album?
  let next: Album?
  let artist: ArtistStub?
}

extension FocusedValues {
  @Entry var albumNeighbours: AlbumNeighbours?
}

private struct AlbumHeader: View {
  @Environment(Music.self) private var music
  @Environment(Theme.self) private var theme
  @Environment(LibraryNavigation.self) private var navigation
  let stub: AlbumStub
  let page: AlbumPage?
  let play: AlbumPlay
  let layout: DetailLayout

  var body: some View {
    let album = page?.album
    VStack(alignment: .leading, spacing: 0) {
      DetailTitle(text: album?.name ?? stub.name, layout: layout)
      ArtistCredit(credit: album?.credit ?? [], name: album?.artistName ?? stub.artistName) {
        navigation.open(.artist($0))
      }
      .font(.system(size: 20, weight: .semibold))
      .foregroundStyle(theme.text)
      .tint(theme.text)
      .lineLimit(1)
      .padding(.top, 2)
      Text(AlbumFacts.headerLine(album, stub: stub))
        .accessibilityLabel(AlbumFacts.headerLine(album, stub: stub, spoken: true))
        .font(.system(size: 13))
        .foregroundStyle(Ink.secondary)
        .lineLimit(1)
        .padding(.top, 6)
      // What gives way where they do not fit side by side (design guide §12).
      ViewThatFits(in: .horizontal) {
        controls()
        controls(starsAbove: true)
        controls(starsAbove: true, shuffleHasWords: false)
        controls(starsAbove: true, shuffleHasWords: false, playHasNumber: false)
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  private func controls(starsAbove: Bool = false, shuffleHasWords: Bool = true, playHasNumber: Bool = true) -> some View
  {
    func buttons(_ play: AlbumPlay) -> some View {
      HStack(spacing: 0) {
        playButton(play, hasNumber: playHasNumber)
        ShuffleButton(showsWords: shuffleHasWords) { music.shuffle(songIDs, name: page?.album.name ?? stub.name) }
          .disabled(songIDs.isEmpty)
          .padding(.leading, PageButton.gap)
        Spacer(minLength: 8)
        if !starsAbove { stars }
      }
    }
    return VStack(alignment: .leading, spacing: 0) {
      if starsAbove { stars.padding(.top, 8) }
      ZStack(alignment: .leading) {
        // The widest words that Play can have for this album. So nothing moves when the music starts or pauses.
        if let point = page?.album.resume { buttons(.resume(point)).hidden() }
        buttons(play)
      }
      .frame(minHeight: PageButton.height)
      .padding(.top, 16)
    }
  }

  /// They have their place before the album is read.
  private var stars: some View {
    let album = page?.album
    return RatingStars(rating: album.map(music.rating) ?? 0) { rating in album.map { music.rate($0, rating) } }
      .opacity(album == nil ? 0 : 1)
      .disabled(album == nil)
      .accessibilityHidden(album == nil)
  }

  private func playButton(_ play: AlbumPlay, hasNumber: Bool) -> some View {
    PlayButton(
      title: hasNumber ? play.title : play.shortTitle, spokenTitle: play.title, glyph: play.glyph, help: play.help
    ) {
      music.press(play, album: stub.id)
    } items: {
      if play != .fromStart {
        Button("Play from Start", systemImage: "backward.end") { music.play(album: stub.id) }
      }
      QueueItems(playNext: { music.playNext(songIDs) }, addToQueue: { music.addToQueue(songIDs) })
        .disabled(songIDs.isEmpty)
    }
  }

  private var songIDs: [String] { page?.songs.map(\.id) ?? [] }
}

/// The songs in the system's own list: it draws the selection, and the selection stays when the page is read again.
private struct AlbumSongs: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let page: AlbumPage
  /// Where the album was left, or the live queue is paused in it. Not while it plays.
  let left: LeftAt?
  let currentSongID: String?
  let trailing: CGFloat
  @Binding var selection: Set<String>
  @State private var pointer = RowPointer<String>()

  var body: some View {
    let discs = DiscSection.of(page)
    let glyph = music.playingGlyph
    List(selection: $selection) {
      ForEach(discs) { disc in
        if DiscSection.haveHeadings(discs) {
          DiscHeading(disc: disc)
            .padding(.top, disc.id == 0 ? 0 : 10)
            .listRowInsets(EdgeInsets())
            .dragsMusic(.disc(album: page.album.id, number: disc.number))
            .selectionDisabled()
        }
        ForEach(disc.songs, id: \.id) { song in
          AlbumSongRow(
            song: song, performer: page.album.performer(of: song), isSelected: selection.contains(song.id),
            playing: song.id == currentSongID ? glyph : nil,
            left: left
          )
          .onHover { pointer.moved($0, over: song.id) }
          .dragsMusic(.songs(selection.contains(song.id) ? inOrder(selection) : [song.id]))
          .tag(song.id)
          .listRowInsets(EdgeInsets())
        }
      }
      Color.clear.frame(height: PageMetrics.bottom).selectionDisabled().accessibilityHidden(true)
    }
    .listStyle(.sidebar)
    .scrollContentBackground(.hidden)
    .environment(\.defaultMinListRowHeight, AlbumSongRow.height)
    .contentMargins(.top, 0, for: .scrollContent)
    // The numbers begin under the header.
    .padding(.leading, -DetailList.sideInset)
    .padding(.trailing, trailing)
    .contextMenu(forSelectionType: String.self) { ids in
      let songs = inOrder(ids)
      if let first = songs.first {
        SongMenu(
          songIDs: songs, play: { play(first) },
          showArtist: page.album.artist.map { artist in { navigation.open(.artist(artist)) } })
      }
    } primaryAction: { ids in
      if let clicked = pointer.doubleClicked(in: ids) {
        selection = [clicked]
        play(clicked)
      } else if let first = inOrder(ids).first {
        play(first)
      }
    }
    .clearsOnEscape($selection)
    .passesSpaceOn()
  }

  private func inOrder(_ ids: Set<String>) -> [String] { page.songs.map(\.id).filter(ids.contains) }

  private func play(_ songID: String) { music.play(song: songID, of: page) }
}

/// The number or the playing mark, the title, on a compilation the performer, and the length. The song at
/// which the music stopped shows "0:58 of 3:22".
private struct AlbumSongRow: View {
  static let height: CGFloat = 32

  @Environment(Theme.self) private var theme
  let song: Song
  let performer: String?
  let isSelected: Bool
  let playing: PlayingGlyph?
  let left: LeftAt?

  var body: some View {
    HStack(spacing: 16) {
      Group {
        if let playing {
          Image(systemName: playing.name)
            .foregroundStyle(Ink.row(playing.isHere ? theme.text : Ink.secondary, isSelected: isSelected))
            .accessibilityLabel(playing.words)
        } else {
          Text(song.track.map(String.init) ?? "–").foregroundStyle(Ink.row(Ink.tertiary, isSelected: isSelected))
        }
      }
      .font(.system(size: 11).monospacedDigit())
      .frame(width: 22, alignment: .trailing)
      HStack(spacing: 12) {
        Text("\(Text(song.title))\(performed)")
          .foregroundStyle(Ink.row(playing == nil ? Ink.primary : theme.text, isSelected: isSelected))
          .lineLimit(1)
        Spacer(minLength: 0)
        Text(AlbumFacts.length(of: song, left: left))
          .font(.system(size: 12).monospacedDigit())
          .foregroundStyle(Ink.row(Ink.secondary, isSelected: isSelected))
      }
      .font(.system(size: 15))
    }
    .frame(height: Self.height)
    .contentShape(Rectangle())
    .hoverPlate(isSelected: isSelected)
  }

  private var performed: Text {
    guard let performer else { return Text(verbatim: "") }
    return Text(verbatim: "  \(performer)").font(.system(size: 13))
      .foregroundStyle(Ink.row(Ink.secondary, isSelected: isSelected))
  }
}
