import SegnoClient
import SwiftUI

// What a cover, a tile or a row of an album has on every page.

/// View > Show Album Rating Badges.
let ratingBadgesKey = "shows-album-rating-labels"

/// An album's cover with the name and a line below it.
struct AlbumTile: View {
  @Environment(LibraryNavigation.self) private var navigation
  let album: Album
  let size: CGFloat
  /// The artist, on Albums with the year.
  let detail: String

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      AlbumCover(album: album, size: size)
      VStack(alignment: .leading, spacing: 2) {
        Text(album.name).font(.system(size: 13, weight: .medium)).foregroundStyle(Ink.primary)
        Text(detail.isEmpty ? " " : detail).font(.system(size: 12)).foregroundStyle(Ink.secondary)
      }
      .lineLimit(1)
      .frame(width: size, alignment: .leading)
      // The name opens the album too. VoiceOver has the button.
      .contentShape(Rectangle())
      .onTapGesture { navigation.open(.album(AlbumStub(album))) }
      .accessibilityHidden(true)
    }
    .dragsMusic(.album(album.id), title: album.name, cover: album.cover)
    .contextMenu { AlbumMenu(album: album) }
  }
}

/// The same menu wherever an album is (REQ-BRW-07).
struct AlbumMenu: View {
  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  let album: Album
  /// Not on the album page's own cover, which has the stars beside it.
  var showsRating = true
  /// On an artist's page: Show Artist would lead to the page itself.
  var pageArtistID: String?

  var body: some View {
    // Unlike ▶ on the cover, it can pause.
    PlayItems(play: music.coverPlay(of: album)) { music.press($0, album: album.id) }
    QueueItems(playNext: { music.playNext(album: album.id) }, addToQueue: { music.addToQueue(album: album.id) })
    Divider()
    if showsRating {
      Menu("Rating") {
        ForEach((1...5).reversed(), id: \.self) { stars in rating(String(repeating: "★", count: stars), UInt8(stars)) }
        rating("None", 0)
      }
      Divider()
    }
    if let artist = album.artist, artist.id != pageArtistID {
      Button("Show Artist", systemImage: "person") { navigation.open(.artist(artist)) }
    }
  }

  private func rating(_ title: String, _ stars: UInt8) -> some View {
    Toggle(title, isOn: Binding(get: { music.rating(of: album) == stars }, set: { _ in music.rate(album, stars) }))
  }
}

/// The first entries of the menu of an album or a playlist (design guide §8).
struct PlayItems: View {
  let play: AlbumPlay
  let press: (AlbumPlay) -> Void

  var body: some View {
    Button(play.title, systemImage: play == .pause ? "pause" : "play") { press(play) }
    if play != .fromStart {
      Button("Play from Start", systemImage: "backward.end") { press(.fromStart) }
    }
  }
}

struct QueueItems: View {
  let playNext: () -> Void
  let addToQueue: () -> Void

  var body: some View {
    Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward", action: playNext)
    Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward", action: addToQueue)
  }
}

/// The menu of songs outside the queue. It leads to an artist only when there is one to show.
struct SongMenu: View {
  @Environment(Music.self) private var music
  let songIDs: [String]
  let play: () -> Void
  var showArtist: (() -> Void)?
  /// Where the song's album is not the page itself.
  var showAlbum: (() -> Void)?

  var body: some View {
    Button("Play", systemImage: "play", action: play)
    QueueItems(playNext: { music.playNext(songIDs) }, addToQueue: { music.addToQueue(songIDs) })
    if showArtist != nil || showAlbum != nil {
      Divider()
      if let showAlbum {
        Button("Show Album", systemImage: "square.stack", action: showAlbum)
      }
      if let showArtist {
        Button("Show Artist", systemImage: "person", action: showArtist)
      }
    }
  }
}
