import SegnoClient
import SwiftUI

/// The song that plays, large, beside its album or playlist (REQ-QUE-06). It is there only while it
/// is shown.
struct NowPlayingPage: View {
  @Environment(Music.self) private var music
  @Environment(NowPlaying.self) private var nowPlaying

  var body: some View {
    // What the user sees while it fades out is what was there.
    if let now = music.now {
      let song = music.player.songs[now.entry.songID]
      let album = now.albumID.flatMap { music.pages[album: $0].value?.album }
      let list = music.upNext(album: album)
      Parts(now: now, song: song, album: album, list: list)
        .reads(now.albumID.map { \.[album: $0] }) { core in try await core.album(id: now.albumID ?? "") }
        .environment(\.isInFront, nowPlaying.isShown)
        // Beside the list.
        .dropDestination(for: MusicDrag.self) { drags, _ in music.dropToPlayNext(drags) }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Now Playing")
    }
  }

  /// Laid out by its own size. So another size reads nothing again.
  private struct Parts: View {
    let now: NowSong
    let song: Song?
    let album: Album?
    let list: UpNext
    @State private var size = CGSize(width: 1_280, height: 808)

    var body: some View {
      let layout = NowPlayingLayout(size)
      HStack(alignment: .top, spacing: NowPlayingLayout.gap) {
        VStack(alignment: .leading, spacing: 0) {
          NowPlayingCover(
            cover: now.cover, words: now.albumName.isEmpty ? now.title : now.albumName, size: layout.cover)
          ZStack(alignment: .bottom) {
            NowPlayingLines(now: now, song: song, album: album, isAlbum: list.isAlbum, hasList: layout.hasList)
              .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            NowPlayingControls(now: now, cover: layout.cover)
          }
          .frame(width: layout.cover, height: NowPlayingLayout.underCover)
        }
        if layout.hasList, !list.rows.isEmpty {
          UpNextList(list: list, album: list.isAlbum ? album : nil, link: list.isAlbum ? song?.album : nil)
            .frame(width: layout.list, height: layout.cover + NowPlayingLayout.underCover)
        }
      }
      .padding(NowPlayingLayout.margin)
      // It reports no size of its own, which would feed back into the one it is laid out by.
      .frame(minWidth: 0, idealWidth: 0, maxWidth: .infinity, minHeight: 0, idealHeight: 0, maxHeight: .infinity)
      .contentShape(.rect)
      .onGeometryChange(for: CGSize.self) {
        CGSize(width: ($0.size.width / 8).rounded(.down) * 8, height: ($0.size.height / 8).rounded(.down) * 8)
      } action: {
        size = $0
      }
    }
  }
}

/// The large cover. A click on it goes back. The next album's fades in once it is decoded.
private struct NowPlayingCover: View {
  @Environment(NowPlaying.self) private var nowPlaying
  let cover: Cover?
  let words: String
  let size: CGFloat

  var body: some View {
    CoverView(cover: cover, size: size, width: .full, fades: true)
      .shadow(color: .black.opacity(0.4), radius: 22, y: 12)
      .contentShape(.rect)
      .onTapGesture { nowPlaying.close() }
      .help("Close Now Playing (Esc)")
      .accessibilityElement(children: .ignore)
      .accessibilityLabel(words)
      .accessibilityAddTraits(.isButton)
      .accessibilityHint("Goes back to the library")
      .accessibilityAction { nowPlaying.close() }
  }
}

/// The title, and under it who and what: one line each, cut and never wrapped, so nothing moves.
private struct NowPlayingLines: View {
  /// A shorter piece of the album's name says nothing.
  private static let leastAlbum: CGFloat = 80

  @Environment(Music.self) private var music
  @Environment(Theme.self) private var theme
  @Environment(LibraryNavigation.self) private var navigation
  let now: NowSong
  let song: Song?
  let album: Album?
  /// An album plays, not a playlist or a song alone.
  let isAlbum: Bool
  /// It names the album, with the stars.
  let hasList: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: NowPlayingLayout.lineGap) {
      Text(now.title)
        .font(.system(size: 26, weight: .bold))
        .foregroundStyle(Ink.primary)
        .help(now.title)
        .frame(height: NowPlayingLayout.title)
        .accessibilityAddTraits(.isHeader)
      credit
        .font(.system(size: 17))
        .frame(height: NowPlayingLayout.credit)
    }
    .lineLimit(1)
    .padding(.top, NowPlayingLayout.titleTop)
  }

  /// What does not fit goes in this order: the year, a part of the album, the album.
  @ViewBuilder
  private var credit: some View {
    if !hasList {
      ViewThatFits(in: .horizontal) {
        starred { artistAndAlbum(hasYear: true) }
        starred { artistAndAlbum() }
        starred { artistAndAlbum(cutTo: Self.leastAlbum) }
        starred { artist }
      }
    } else if isAlbum {
      artist
    } else {
      ViewThatFits(in: .horizontal) {
        artistAndAlbum()
        artistAndAlbum(cutTo: Self.leastAlbum)
        artist
      }
    }
  }

  /// The stars keep their place where they do not show. Beside a song alone they would seem to rate the song.
  private func starred(@ViewBuilder _ words: () -> some View) -> some View {
    let isRated = isAlbum && album != nil
    return HStack(alignment: .firstTextBaseline, spacing: 12) {
      words()
      Spacer(minLength: 0)
      RatingStars(rating: album.map(music.rating) ?? 0) { rating in album.map { music.rate($0, rating) } }
        .fixedSize()
        .opacity(isRated ? 1 : 0)
        .disabled(!isRated)
        .accessibilityHidden(!isRated)
    }
  }

  private func artistAndAlbum(hasYear: Bool = false, cutTo least: CGFloat? = nil) -> some View {
    let words = line(now.albumName, hasYear ? album.flatMap(AlbumFacts.year).map(String.init) : nil)
    return HStack(alignment: .firstTextBaseline, spacing: 0) {
      artist.layoutPriority(1)
      if !words.isEmpty {
        Group {
          Text(" · ")
          if let least {
            albumLink(words).frame(minWidth: 0, idealWidth: least, maxWidth: .infinity, alignment: .leading)
          } else {
            albumLink(words)
          }
        }
        .foregroundStyle(Ink.secondary)
      }
    }
  }

  private var artist: some View {
    ArtistCredit(credit: song?.credit ?? [], name: now.artistName) { navigation.open(.artist($0)) }
      .foregroundStyle(theme.text)
      .tint(theme.text)
      .fontWeight(.semibold)
  }

  @ViewBuilder
  private func albumLink(_ words: String) -> some View {
    if let stub = song?.album {
      Button(words) { navigation.open(.album(stub)) }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .help("Show \(now.albumName)")
        .accessibilityAddTraits(.isLink)
    } else {
      Text(words)
    }
  }
}

/// The seek bar as wide as the cover, the times under it, and the transport, with Play in the middle.
private struct NowPlayingControls: View {
  @Environment(Music.self) private var music
  let now: NowSong
  let cover: CGFloat
  @State private var drag: SeekDrag?

  var body: some View {
    ZStack(alignment: .top) {
      PlaceInSong(entry: now.entry, drag: $drag, look: .nowPlaying)
        .frame(height: SeekLook.nowPlaying.height)
        .padding(.top, NowPlayingControlsLayout.seek)
      if music.interruption == nil {
        NowPlayingTimes(entry: now.entry, drag: drag).padding(.top, NowPlayingControlsLayout.times)
      }
      Transport(now: now, look: NowPlayingControlsLayout.look(cover: cover))
        .fixedSize()
        .frame(height: NowPlayingControlsLayout.transportHeight)
        .padding(.top, NowPlayingControlsLayout.transport)
    }
    .frame(height: NowPlayingControlsLayout.height, alignment: .top)
  }
}

/// The only text of the page that is drawn again by the second.
private struct NowPlayingTimes: View {
  @Environment(Music.self) private var music
  let entry: QueueEntry
  let drag: SeekDrag?

  var body: some View {
    let position = music.position
    let duration = position.place.durationMs
    let dragged = drag.flatMap { $0.entry == entry ? $0.ms(of: duration) : nil }
    HStack {
      Text(clock(ms: dragged ?? position.seconds * 1_000)).foregroundStyle(.white.opacity(dragged == nil ? 0.62 : 0.94))
      Spacer()
      Text(songLength(ms: duration)).foregroundStyle(.white.opacity(0.42))
    }
    .font(.system(size: 12).monospacedDigit())
    .frame(height: 14)
    // The seek bar says it.
    .accessibilityHidden(true)
  }
}
