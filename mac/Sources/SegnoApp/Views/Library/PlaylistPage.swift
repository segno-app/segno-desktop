import SegnoClient
import SwiftUI

/// The playlist's picture and owner, its name with Play, then its songs.
struct PlaylistPageView: View {
  @Environment(Music.self) private var music
  let stub: PlaylistStub
  /// Places in the list: a playlist may hold a song twice.
  @State private var selection: Set<Int> = []

  var body: some View {
    let read = music.pages[playlist: stub.id]
    let playlist = read.value?.playlist
    let name = playlist?.name ?? stub.name
    DetailPage(title: name, kind: .playlist) { layout in
      VStack(alignment: .leading, spacing: 12) {
        picture(playlist, size: layout.cover)
        if let madeBy = PlaylistFacts.madeBy(playlist, now: .currentMinute) {
          Text(madeBy).font(.system(size: 12)).foregroundStyle(Ink.secondary).lineLimit(2)
        }
      }
    } header: { layout in
      PlaylistHeader(stub: stub, name: name, page: read.value, layout: layout)
    } content: { layout in
      if let page = read.value, page.songs.isEmpty {
        // The app cannot add songs to a playlist, so it promises nothing (design guide §7).
        Text("This playlist has no songs yet.")
          .font(.system(size: 13))
          .foregroundStyle(Ink.secondary)
          .padding(.top, 8)
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      } else if let page = read.value {
        PlaylistSongs(page: page, trailing: max(layout.margin - 16, 8), selection: $selection)
      } else if let failure = read.failure {
        FailureView(title: "Couldn’t Load Playlist", message: failure)
      } else {
        LoadingView()
      }
    }
    .navigationTitle(name)
    .shows(colour(read))
    .reads(\.[playlist: stub.id]) { core in try await core.playlist(id: stub.id) }
    // Places the list no longer has are not selected.
    .onChange(of: read.value?.songs.count) { _, count in selection = selection.filter { $0 < count ?? 0 } }
  }

  private func colour(_ read: Read<PlaylistPage>) -> Showing {
    if let playlist = read.value?.playlist { return .own(cover: playlist.cover, palette: playlist.accent) }
    return read.failure == nil ? stub.colour ?? .loading : .playing
  }

  @ViewBuilder
  private func picture(_ playlist: Playlist?, size: CGFloat) -> some View {
    let cover = playlist == nil ? stub.cover : playlist?.cover
    PlaylistPicture(cover: cover, mosaic: playlist?.mosaic ?? stub.mosaic, size: size, width: .large)
      // Segno's generated picture brings its own shadows.
      .shadow(color: .black.opacity(cover?.generated == true ? 0 : 0.45), radius: 18, y: 10)
      .dragsMusic(
        .playlist(stub.id), title: playlist?.name ?? stub.name, cover: cover, mosaic: playlist?.mosaic ?? stub.mosaic
      )
      .contextMenu { PlaylistMenu(id: stub.id, playlist: playlist) }
      .accessibilityLabel(playlist?.name ?? stub.name)
  }
}

private struct PlaylistHeader: View {
  @Environment(Music.self) private var music
  @Environment(Theme.self) private var theme
  let stub: PlaylistStub
  let name: String
  let page: PlaylistPage?
  let layout: DetailLayout

  var body: some View {
    let header = PlaylistFacts.headerLine(page, stub: stub)
    let songIDs = page?.songs.map(\.id) ?? []
    let play = music.playlistPlay(of: stub.id)
    VStack(alignment: .leading, spacing: 0) {
      CapsHeading("Playlist").foregroundStyle(theme.text)
      DetailTitle(text: name.isEmpty ? " " : name, layout: layout).padding(.top, 4)
      // Always one line high, so nothing moves when the songs arrive.
      Text(header.isEmpty ? " " : header)
        .accessibilityLabel(PlaylistFacts.headerLine(page, stub: stub, spoken: true))
        .font(.system(size: 13))
        .foregroundStyle(Ink.secondary)
        .lineLimit(1)
        .padding(.top, 6)
      HStack(spacing: PageButton.gap) {
        PlayRow {
          music.shuffle(songIDs, name: name)
        } play: {
          PlayButton(title: play.title, glyph: play.glyph, help: help(play)) {
            music.press(play, playlist: stub.id)
          } items: {
            if play != .fromStart {
              Button("Play from Start", systemImage: "backward.end") { music.play(playlist: stub.id) }
            }
            QueueItems(playNext: { music.playNext(songIDs) }, addToQueue: { music.addToQueue(songIDs) })
              .disabled(songIDs.isEmpty)
          }
        }
        .disabled(page?.songs.isEmpty == true)
        // An empty one can be deleted too.
        if let playlist = page?.playlist, !playlist.readOnly {
          MoreButton { PlaylistMenu(id: stub.id, playlist: playlist) }
        }
      }
      .padding(.top, 16)
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  private func help(_ play: AlbumPlay) -> String {
    switch play {
    case .pause: "Pause the playlist"
    case .goOn: "Continue where it stopped"
    case .fromStart, .resume: "Play the playlist"
    }
  }
}

private struct PlaylistSongs: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let page: PlaylistPage
  let trailing: CGFloat
  @Binding var selection: Set<Int>
  @State private var pointer = RowPointer<Int>()

  var body: some View {
    // Segno's queue names no place in a playlist: the first one that holds the song.
    let playing = music.current.flatMap { current in page.songs.firstIndex { $0.id == current.songID } }
    let glyph = music.playingGlyph
    List(selection: $selection) {
      ForEach(PlaylistFacts.rows(page)) { row in
        let (index, song) = (row.place, row.song)
        PlaylistSongRow(
          song: song, isSelected: selection.contains(index), playing: index == playing ? glyph : nil,
          left: index == playing ? music.pausedAt : nil,
          play: {
            selection = [index]
            play(index)
          }
        )
        .onHover { pointer.moved($0, over: index) }
        .dragsRow {
          guard selection.contains(index) else { return .songs([song.id]) }
          return pointer.brings(index, of: selection) ? .songs(songs(at: selection).map(\.id)) : nil
        }
        .tag(index)
        .listRowInsets(.vertical, 0)
      }
      Color.clear.frame(height: PageMetrics.bottom).selectionDisabled().accessibilityHidden(true)
    }
    .listStyle(.sidebar)
    .scrollContentBackground(.hidden)
    .environment(\.defaultMinListRowHeight, PlaylistSongRow.height)
    .contentMargins(.top, 0, for: .scrollContent)
    .padding(.trailing, trailing)
    .contextMenu(forSelectionType: Int.self) { places in
      menu(places)
    } primaryAction: { places in
      let places = places.filter(page.songs.indices.contains)
      let clicked = pointer.doubleClicked(in: places)
      if let clicked { selection = [clicked] }
      if let place = PlaylistFacts.activated(places, clicked: clicked) { play(place) }
    }
    .clearsOnEscape($selection)
    .passesSpaceOn()
  }

  @ViewBuilder
  private func menu(_ places: Set<Int>) -> some View {
    let songs = songs(at: places)
    if let first = places.filter(page.songs.indices.contains).min() {
      // Show Album and Show Artist when the songs come from one album.
      let one = Set(songs.map(\.albumId)).count == 1 ? songs.first : nil
      SongMenu(
        songIDs: songs.map(\.id), play: { play(first) }, showArtist: one.flatMap(showArtist),
        showAlbum: one.flatMap(showAlbum))
    }
  }

  private func songs(at places: Set<Int>) -> [Song] {
    places.sorted().filter(page.songs.indices.contains).map { page.songs[$0] }
  }

  private func showArtist(_ song: Song) -> (() -> Void)? {
    song.artist.map { artist in { navigation.open(.artist(artist)) } }
  }

  private func showAlbum(_ song: Song) -> (() -> Void)? {
    song.album.map { album in { navigation.open(.album(album)) } }
  }

  private func play(_ place: Int) { music.play(place: place, of: page) }
}

/// The cover (▶ over it plays from this song), the title, "artist · album" and the length, or the place where it is paused.
private struct PlaylistSongRow: View {
  static let height: CGFloat = 48
  private static let cover: CGFloat = 40

  @Environment(Theme.self) private var theme
  let song: Song
  let isSelected: Bool
  let playing: PlayingGlyph?
  let left: LeftAt?
  let play: () -> Void
  @State private var isHovered = false

  var body: some View {
    HStack(spacing: 12) {
      CoverView(cover: song.cover, size: Self.cover, width: .small)
        .overlay {
          if isHovered { RowPlayOverlay(size: Self.cover, help: "Play from \(song.title)", action: play) }
        }
      VStack(alignment: .leading, spacing: 2) {
        HStack(spacing: 5) {
          if let playing {
            Image(systemName: playing.name)
              .font(.system(size: 11))
              .foregroundStyle(Ink.row(playing.isHere ? theme.text : Ink.secondary, isSelected: isSelected))
              .accessibilityLabel(playing.words)
          }
          Text(song.title)
            .font(.system(size: 15))
            .foregroundStyle(Ink.row(playing == nil ? Ink.primary : theme.text, isSelected: isSelected))
        }
        Text(line(song.artistName, song.albumName))
          .font(.system(size: 12))
          .foregroundStyle(Ink.row(Ink.secondary, isSelected: isSelected))
      }
      .lineLimit(1)
      Spacer(minLength: 8)
      Text(AlbumFacts.length(of: song, left: left))
        .font(.system(size: 12).monospacedDigit())
        .foregroundStyle(Ink.row(Ink.secondary, isSelected: isSelected))
    }
    .frame(height: Self.height)
    .contentShape(Rectangle())
    .hoverPlate(isSelected: isSelected)
    .onHover { isHovered = $0 }
  }
}
