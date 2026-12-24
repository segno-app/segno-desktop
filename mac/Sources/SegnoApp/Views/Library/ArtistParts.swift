import SegnoClient
import SwiftUI

/// The same menu wherever an artist is (REQ-BRW-07).
struct ArtistMenu: View {
  let artist: Artist
  /// As a click on the artist does, with what the page does besides.
  let open: () -> Void

  var body: some View {
    ArtistPlayItems(id: artist.id, releaseCount: artist.releaseCount)
    Divider()
    Button("Show Artist", systemImage: "person", action: open)
  }
}

/// An artist's ways to play (design guide §8).
struct ArtistPlayItems: View {
  @Environment(Music.self) private var music
  let id: String
  let releaseCount: UInt32
  /// With Shuffle. Not where the buttons for both are beside the menu.
  var includesPlay = true

  var body: some View {
    if includesPlay { button(.play) }
    // Newest and best rated need more than one release.
    if releaseCount > 1 {
      button(.newest)
      button(.best)
    }
    if includesPlay { button(.shuffle) }
    Divider()
    QueueItems(playNext: { music.playNext(artist: id) }, addToQueue: { music.addToQueue(artist: id) })
  }

  private func button(_ way: ArtistWay) -> some View {
    Button(way.title, systemImage: way.symbol) { music.play(way, artist: id) }
  }
}

/// An artist's circle with the name under it. A click opens the artist.
struct ArtistCircle: View {
  @Environment(Music.self) private var music
  let artist: Artist
  let open: () -> Void

  var body: some View {
    let size = ArtistsLayout.recentCircle
    Button(action: open) {
      VStack(spacing: 8) {
        CoverView(cover: artist.cover, size: size, isCircle: true, placeholder: "person.fill")
        PlayingTitle(
          title: artist.name, playing: music.playingArtistID == artist.id ? music.playingGlyph : nil, size: 13,
          weight: .medium, isArtist: true
        )
        .frame(width: size + 16)
      }
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .dragsMusic(.artist(artist.id), title: artist.name, cover: artist.cover)
    .contextMenu { ArtistMenu(artist: artist, open: open) }
    .accessibilityLabel(artist.name)
  }
}
