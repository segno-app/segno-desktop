import SegnoClient
import SwiftUI

/// The album played last, then Recently Played, New in Library, Best New and the playlists (REQ-BRW-02).
struct HomePage: View {
  @Environment(Music.self) private var music
  @State private var width = PageWidth.last

  var body: some View {
    let layout = HomeLayout(width: width)
    let recent = music.pages.recentAlbums
    let added = music.pages.newAlbums
    let best = music.pages.bestAlbums
    let playlists = music.pages.playlists
    let played = HomePlayed(recent.value ?? [], isInPlayer: music.isInPlayer)
    ScrollView {
      VStack(alignment: .leading, spacing: 30) {
        if let failure = recent.failure, added.value == nil, added.failure != nil {
          FailureView(title: "Couldn’t Load Home", message: failure)
        } else if recent.value == nil, added.value == nil, recent.failure == nil, added.failure == nil {
          LoadingView()
        } else if recent.value?.isEmpty == true, added.value?.isEmpty == true, playlists.value?.isEmpty == true {
          ContentUnavailableView(
            "No Music Yet", systemImage: "music.note",
            description: Text("Add music to your Segno server and it appears here."))
        }
        if let hero = played.hero {
          HomeTop(hero: hero, wall: played.wall, layout: layout)
        }
        if let albums = added.value, !albums.isEmpty {
          PagedSection(title: "New in Library", count: albums.count, pageSize: layout.shelfColumns) { range in
            HStack(alignment: .top, spacing: layout.shelfSpacing) {
              ForEach(albums[range], id: \.id) { album in
                AlbumTile(album: album, size: layout.shelfCover, detail: album.artistName)
              }
            }
          }
        }
        if let albums = best.value, !albums.isEmpty {
          HomeBest(albums: albums, layout: layout)
        }
        if let lists = playlists.value, !lists.isEmpty {
          HomePlaylists(playlists: lists, layout: layout)
        }
      }
      // Not wider beside a scroll bar that is always there, so the arrows end over the last cover.
      .frame(width: layout.contentWidth, alignment: .leading)
      .pageContent(margin: layout.margin)
    }
    .measuresPageWidth($width)
    .navigationTitle("Home")
    .shows(.playing)
    .reads(\.recentAlbums) { try await $0.firstAlbums(order: .played, count: HomeFacts.recentCount) }
    .reads(\.newAlbums) { try await $0.firstAlbums(order: .added, count: HomeFacts.newCount) }
    .reads(\.bestAlbums) { try await $0.firstAlbums(order: .bestNew, count: HomeFacts.bestCount) }
    .reads(\.playlists) { try await $0.playlists() }
  }
}

/// The large cover of the album played last, and beside it Recently Played in two rows, if there is more than that
/// one. The cover under the pointer is named in the heading row.
private struct HomeTop: View {
  let hero: Album
  let wall: [Album]
  let layout: HomeLayout
  @State private var pointed: String?

  var body: some View {
    HStack(alignment: .top, spacing: HomeLayout.heroToWall) {
      HomeHero(album: hero, size: layout.heroSize, tooltip: wall.isEmpty ? hero.name : "") { point(hero, $0) }
      if !wall.isEmpty {
        let readout = ([hero] + wall).first { $0.id == pointed }.map { HomeFacts.readout($0, now: .currentMinute) }
        PagedSection(title: "Recently Played", readout: readout, count: wall.count, pageSize: layout.wallPage) {
          range in
          AlbumRows(
            albums: Array(wall[range]), rows: HomeLayout.wallRows, columns: layout.wallColumns, size: layout.wallTile,
            gap: layout.wallSpacing, rowGap: HomeLayout.wallGap
          ) { album in
            AlbumCover(
              album: album, size: layout.wallTile,
              pointed: { point(album, $0) }
            )
            .dragsMusic(.album(album.id), title: album.name, cover: album.cover)
            .contextMenu { AlbumMenu(album: album) }
          }
        }
        .frame(width: layout.wallWidth, alignment: .leading)
      }
    }
  }

  private func point(_ album: Album, _ isInside: Bool) {
    if isInside { pointed = album.id } else if pointed == album.id { pointed = nil }
  }
}

/// A large tile of the wall, with its own colours glowing under it.
private struct HomeHero: View {
  @Environment(Music.self) private var music
  @Environment(Theme.self) private var theme
  let album: Album
  let size: CGFloat
  /// The album's name, while there is no shelf beside it that says it.
  let tooltip: String
  let pointed: (Bool) -> Void
  @State private var glow: (cover: String, image: CGImage)?

  var body: some View {
    AlbumCover(album: album, size: size, pointed: pointed)
      // An image made once: nothing is filtered while the window resizes.
      .background {
        if let glow, glow.cover == album.cover?.id, !theme.isHighContrast {
          Image(decorative: glow.image, scale: 1)
            .resizable()
            .opacity(0.45)
            .frame(width: size * 1.1, height: size * 1.1)
            .offset(y: 12)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
      }
      .shadow(color: .black.opacity(0.55), radius: 14, y: 10)
      .dragsMusic(.album(album.id), title: album.name, cover: album.cover)
      .contextMenu { AlbumMenu(album: album) }
      .help(tooltip)
      .task(id: album.cover?.id) {
        guard let cover = album.cover, let image = await theme.glow(of: cover), !Task.isCancelled else { return }
        glow = (cover.id, image)
      }
  }
}

/// Covers without words in rows of equal columns. A page that is not full keeps the room of a full one.
private struct AlbumRows<Tile: View>: View {
  let albums: [Album]
  let rows: Int
  let columns: Int
  let size: CGFloat
  let gap: CGFloat
  let rowGap: CGFloat
  @ViewBuilder let tile: (Album) -> Tile

  var body: some View {
    Grid(horizontalSpacing: gap, verticalSpacing: rowGap) {
      ForEach(0..<rows, id: \.self) { row in
        GridRow {
          ForEach(0..<columns, id: \.self) { column in
            let index = row * columns + column
            if index < albums.count {
              tile(albums[index])
            } else {
              Color.clear.frame(width: size, height: size)
            }
          }
        }
      }
    }
  }
}

/// Two rows of small covers without words or stars, each with a glow of its own colour.
private struct HomeBest: View {
  @Environment(Theme.self) private var theme
  let albums: [Album]
  let layout: HomeLayout
  @State private var pointed: String?

  var body: some View {
    let readout = albums.first { $0.id == pointed }.map(HomeFacts.bestReadout)
    PagedSection(
      title: "Best New", readout: readout, count: albums.count, pageSize: layout.bestPage, bleed: 24
    ) { range in
      AlbumRows(
        // One row while every album fits in it.
        albums: Array(albums[range]), rows: albums.count > layout.bestColumns ? HomeLayout.bestRows : 1,
        columns: layout.bestColumns, size: layout.bestCover, gap: layout.bestSpacing,
        rowGap: HomeLayout.bestRowGap
      ) { album in
        let size = layout.bestCover
        let shape = RoundedRectangle(cornerRadius: PageMetrics.radius(cover: size, .standard), style: .continuous)
        AlbumCover(
          album: album, size: size, isBestNew: true,
          pointed: { isInside in
            if isInside { pointed = album.id } else if pointed == album.id { pointed = nil }
          }
        )
        // Shadows of plain shapes under the cover, so there is no offscreen pass for each one.
        .background {
          ZStack {
            shape.fill(.black).shadow(color: theme.shade(of: album.accent), radius: 14, y: 8)
            shape.fill(.black).shadow(color: .black.opacity(0.45), radius: 4, y: 3)
          }
          .allowsHitTesting(false)
          .accessibilityHidden(true)
        }
        .dragsMusic(.album(album.id), title: album.name, cover: album.cover)
        .contextMenu { AlbumMenu(album: album) }
      }
    }
  }
}

/// Rows with a small picture, two columns of three or one of four a page.
private struct HomePlaylists: View {
  @Environment(LibraryNavigation.self) private var navigation
  let playlists: [Playlist]
  let layout: HomeLayout

  var body: some View {
    PagedSection(title: "Playlists", count: playlists.count, pageSize: layout.playlistPage) { range in
      let page = Array(playlists[range])
      HStack(alignment: .top, spacing: HomeLayout.playlistColumnGap) {
        ForEach(0..<layout.playlistColumns, id: \.self) { column in
          let start = column * layout.playlistRows
          VStack(alignment: .leading, spacing: 4) {
            ForEach(page[min(start, page.count)..<min(start + layout.playlistRows, page.count)], id: \.id) { list in
              PlaylistRow(playlist: list) { navigation.open(.playlist(PlaylistStub(list))) }
            }
          }
          .frame(width: layout.playlistColumnWidth, alignment: .topLeading)
        }
      }
    }
  }
}

/// A click on the picture plays, elsewhere it opens.
private struct PlaylistRow: View {
  private static let picture: CGFloat = 50

  @Environment(Music.self) private var music
  let playlist: Playlist
  let open: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: open) {
      HStack(spacing: 12) {
        PlaylistPicture(cover: playlist.cover, mosaic: playlist.mosaic, size: Self.picture)
          .overlay {
            if isHovered {
              RowPlayOverlay(size: Self.picture, help: "Play \(playlist.name)") { music.play(playlist: playlist.id) }
            }
          }
        VStack(alignment: .leading, spacing: 2) {
          PlayingTitle(
            title: playlist.name, playing: music.playingPlaylistID == playlist.id ? music.playingGlyph : nil)
          Text(PlaylistFacts.rowLine(playlist))
            .accessibilityLabel(PlaylistFacts.rowLine(playlist, spoken: true))
            .font(.system(size: 12))
            .foregroundStyle(Ink.secondary)
        }
        .lineLimit(1)
        Spacer(minLength: 8)
      }
      .frame(height: 60)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .hoverPlate(isSelected: false)
    .readsPageCover(playlist.cover)
    .onHover { isHovered = $0 }
    .dragsMusic(.playlist(playlist.id), title: playlist.name, cover: playlist.cover, mosaic: playlist.mosaic)
    .contextMenu { PlaylistMenu(id: playlist.id, playlist: playlist) }
    .accessibilityAction(named: "Play") { music.play(playlist: playlist.id) }
  }
}
