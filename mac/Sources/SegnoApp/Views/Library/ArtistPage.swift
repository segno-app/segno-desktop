import SegnoClient
import SwiftUI

/// The artist's picture and facts, the name with Play, then the releases in sections (REQ-BRW-05).
struct ArtistPageView: View {
  @Environment(Music.self) private var music
  let stub: ArtistStub
  /// Segno's order is oldest first; the only other one is newest first.
  @AppStorage("artist-page-newest-first") private var newestFirst = false
  @AppStorage(Discography.groupedKey) private var isGrouped = true

  var body: some View {
    let read = music.pages[artist: stub.id]
    let artist = read.value?.artist
    let name = artist?.name ?? stub.name
    DetailPage(title: name, kind: .artist) { layout in
      VStack(alignment: .leading, spacing: 24) {
        CoverView(
          cover: artist == nil ? stub.cover : artist?.cover, size: layout.cover, width: .large,
          placeholder: "person.fill"
        )
        .shadow(color: .black.opacity(0.45), radius: 18, y: 10)
        .dragsMusic(.artist(stub.id), title: name, cover: artist == nil ? stub.cover : artist?.cover)
        .contextMenu {
          if let artist {
            // Without an album of the artist's own there is nothing to play.
            ArtistPlayItems(id: artist.id, releaseCount: artist.releaseCount)
              .disabled(read.value?.albums.allSatisfy { $0.section == .appearsOn } == true)
          }
        }
        DetailsBox(facts: Discography.facts(artist, now: .currentMinute))
      }
    } header: { layout in
      ArtistHeader(id: stub.id, name: name, page: read.value, layout: layout)
    } content: { layout in
      if let page = read.value {
        ArtistAlbums(
          artistID: stub.id,
          shelves: Discography.shelves(of: page.albums, newestFirst: newestFirst, grouped: isGrouped),
          trailing: max(layout.margin - 16, 8), newestFirst: $newestFirst)
      } else if let failure = read.failure {
        FailureView(title: "Couldn’t Load Artist", message: failure)
      } else {
        LoadingView()
      }
    }
    .navigationTitle(name)
    .shows(artist.map { .own(cover: $0.cover, palette: $0.accent) } ?? stubColour(read))
    .reads(\.[artist: stub.id]) { core in try await core.artist(id: stub.id) }
  }

  private func stubColour(_ read: Read<ArtistPage>) -> Showing {
    read.failure == nil ? stub.colour ?? .loading : .playing
  }
}

private struct ArtistHeader: View {
  @Environment(Music.self) private var music
  let id: String
  let name: String
  let page: ArtistPage?
  let layout: DetailLayout

  var body: some View {
    let own = page?.albums.filter { $0.section != .appearsOn } ?? []
    let isCurrent = own.contains { $0.id == music.currentAlbumID }
    let play = AlbumPlay(isCurrent: isCurrent, plays: music.plays, resume: nil)
    VStack(alignment: .leading, spacing: 0) {
      DetailTitle(text: name.isEmpty ? " " : name, layout: layout)
      PlayRow {
        music.play(.shuffle, artist: id)
      } play: {
        PlayButton(title: play.title, glyph: play.glyph, help: help(play)) {
          music.press(play, artist: id)
        } items: {
          if play != .fromStart {
            Button("Play from Start", systemImage: "backward.end") { music.play(artist: id) }
          }
          ArtistPlayItems(id: id, releaseCount: page?.artist.releaseCount ?? 0, includesPlay: false)
        }
      }
      // Without an album of the artist's own there is nothing to play.
      .disabled(page != nil && own.isEmpty)
      .padding(.top, 16)
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  private func help(_ play: AlbumPlay) -> String {
    switch play {
    case .pause: "Pause the artist’s album"
    case .goOn: "Continue where it stopped"
    case .fromStart, .resume: "Play the artist’s albums"
    }
  }
}

/// The releases in one list: the headings are rows of their own.
private struct ArtistAlbums: View {
  let artistID: String
  let shelves: [Discography.Shelf]
  let trailing: CGFloat
  @Binding var newestFirst: Bool

  var body: some View {
    List {
      ForEach(shelves) { shelf in
        let isFirst = shelf.id == shelves.first?.id
        heading(shelf, isFirst: isFirst).padding(.top, isFirst ? 0 : 18)
        ForEach(shelf.albums, id: \.id) { album in
          ArtistAlbumRow(artistID: artistID, album: album, isGrouped: shelf.section != nil)
            // The row's height is its pitch: the list adds nothing above or below.
            .listRowInsets(.vertical, 0)
        }
      }
      Color.clear.frame(height: PageMetrics.bottom).selectionDisabled().accessibilityHidden(true)
    }
    .listStyle(.sidebar)
    .scrollContentBackground(.hidden)
    .contentMargins(.top, 0, for: .scrollContent)
    .padding(.trailing, trailing)
    .passesSpaceOn()
  }

  /// "ALBUMS 9 ↓": the arrow only on the first heading; it applies to the page.
  private func heading(_ shelf: Discography.Shelf, isFirst: Bool) -> some View {
    HStack(spacing: 6) {
      CountedHeading(title: shelf.title, total: shelf.albums.count)
      if isFirst {
        let order = newestFirst ? "Newest First" : "Oldest First"
        Button {
          newestFirst.toggle()
        } label: {
          Image(systemName: newestFirst ? "arrow.up" : "arrow.down")
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(Ink.secondary)
            .frame(width: 18, height: 18)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .help(order)
        .accessibilityLabel(order)
      }
      Spacer(minLength: 8)
    }
    .frame(height: 24)
    .selectionDisabled()
  }
}

/// The year, the cover, the title and the length. A click on the cover or the words opens the album, ▶ over the cover
/// plays it, from where it was left if it was.
private struct ArtistAlbumRow: View {
  private static let cover: CGFloat = 64

  @Environment(Music.self) private var music
  @Environment(Theme.self) private var theme
  @Environment(LibraryNavigation.self) private var navigation
  let artistID: String
  let album: Album
  let isGrouped: Bool

  var body: some View {
    let isCurrent = music.currentAlbumID == album.id
    HStack(spacing: 12) {
      Text(AlbumFacts.year(of: album).map(String.init) ?? "")
        .font(.system(size: 13, weight: .semibold).monospacedDigit())
        .foregroundStyle(theme.text)
        .frame(width: 34, alignment: .leading)
      HStack(spacing: 14) {
        AlbumCover(album: album, size: Self.cover)
        Button {
          navigation.open(.album(AlbumStub(album)))
        } label: {
          VStack(alignment: .leading, spacing: 2) {
            Text(album.name)
              .font(.system(size: 15))
              .foregroundStyle(isCurrent ? theme.text : Ink.primary)
            Text(Discography.rowLine(album, grouped: isGrouped))
              .font(.system(size: 12))
              .foregroundStyle(Ink.secondary)
              .accessibilityLabel(Discography.rowLine(album, grouped: isGrouped, spoken: true))
          }
          .lineLimit(1)
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
          .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
      }
    }
    // 8 between the covers.
    .frame(height: Self.cover + 8)
    .hoverPlate(isSelected: false)
    .readsPageCover(album.cover)
    .dragsMusic(.album(album.id))
    .contextMenu { AlbumMenu(album: album, pageArtistID: artistID) }
    .accessibilityElement(children: .contain)
  }
}
