import CoreTransferable
import SegnoClient
import SwiftUI
import UniformTypeIdentifiers

/// What is dragged to the queue (REQ-BRW-08), by its ids: the songs are read when it is dropped.
enum MusicDrag: Codable, Hashable {
  /// Songs of the live queue, by `QueueSong.id`.
  case queue([Int])
  case album(String)
  case disc(album: String, number: UInt32)
  case artist(String)
  case playlist(String)
  case songs([String])

  /// What it brings from the library. The core reads the songs of an album, a disc or a playlist.
  var songs: Songs? {
    switch self {
    case .queue: nil
    case .album(let id): .album(id: id)
    case .disc(let id, let number): .disc(albumId: id, number: number)
    case .artist(let id): .artist(id: id, order: .discography, shuffle: false)
    case .playlist(let id): .playlist(id: id)
    case .songs(let ids): .ids(ids: ids)
    }
  }
}

extension MusicDrag: Transferable {
  static var transferRepresentation: some TransferRepresentation {
    CodableRepresentation(contentType: .segnoMusic)
  }

  static func queueSongs(_ drags: [MusicDrag]) -> Set<Int> {
    drags.reduce(into: []) { if case .queue(let songs) = $1 { $0.formUnion(songs) } }
  }

  /// Each selected row brings the whole selection in its order, because the list gives the rows in another one.
  static func fromLibrary(_ drags: [MusicDrag]) -> MusicDrag? {
    drags.first { if case .queue = $0 { false } else { true } }
  }
}

extension UTType {
  /// Each app has its own, so nothing goes from one to the other (REQ-MAC-02). scripts/build-app declares it.
  static let segnoMusic = UTType(exportedAs: Names.this.dragType, conformingTo: .data)
}

extension View {
  /// Can be dragged to the queue, and nowhere outside the app, with a small picture. `drag` is made when a drag begins.
  func dragsMusic(
    _ drag: @autoclosure @escaping () -> MusicDrag, title: String, cover: Cover?, mosaic: [Cover] = []
  ) -> some View {
    modifier(DragsMusic(drag: drag, title: title, cover: cover, mosaic: mosaic))
  }

  /// The same for a row of a list, with the system's picture: a list places any other wrongly, and fans out one for each
  /// selected row.
  func dragsMusic(_ drag: @autoclosure @escaping () -> MusicDrag) -> some View {
    draggable(drag()).dragConfiguration(.withinApp(moves: false))
  }

  /// The same with a selection. The list asks all selected rows; nil: another one brings its songs.
  func dragsRow(moves: Bool = false, _ drag: @escaping () -> MusicDrag?) -> some View {
    itemProvider {
      drag().map { drag in
        let provider = NSItemProvider()
        provider.register(drag)
        return provider
      }
    }
    .dragConfiguration(.withinApp(moves: moves))
  }
}

private struct DragsMusic: ViewModifier {
  @Environment(Music.self) private var music
  /// Of the pointer. The system takes the picture as it was last drawn, not as it is when the drag begins.
  @State private var place = CGPoint.zero
  @State private var size = CGSize.zero
  let drag: () -> MusicDrag
  let title: String
  let cover: Cover?
  let mosaic: [Cover]

  func body(content: Content) -> some View {
    let room = DragPicture.room
    content
      .onGeometryChange(for: CGSize.self, of: \.size) { size = $0 }
      .onContinuousHover { if case .active(let place) = $0 { self.place = place } }
      .draggable(drag()) {
        // The system centres it over what is dragged. So it is clear, with room for the picture on every side.
        Color.clear
          .frame(width: size.width + 2 * room.width, height: size.height + 2 * room.height)
          .overlay(alignment: .topLeading) {
            DragPicture(drag: drag(), title: title, cover: cover, mosaic: mosaic)
              .offset(
                x: room.width + place.x + DragPicture.away.width,
                y: room.height + place.y + DragPicture.away.height)
          }
          // It is drawn outside the window, without the window's environment.
          .environment(music)
      }
      .dragConfiguration(.withinApp(moves: false))
  }
}

/// Beside the pointer, so small that the queue under it stays in sight (design guide §4).
private struct DragPicture: View {
  /// Its top left corner, seen from the pointer: the line that shows where the music lands stays in sight.
  static let away = CGSize(width: 14, height: 16)
  /// More than it ever takes, with that.
  static let room = CGSize(width: 380, height: 64)
  private static let side: CGFloat = 28
  private static let longest = 32
  private static let shape = RoundedRectangle(cornerRadius: 8, style: .continuous)

  let drag: MusicDrag
  let title: String
  let cover: Cover?
  let mosaic: [Cover]

  var body: some View {
    HStack(spacing: 10) {
      switch drag {
      case .artist: CoverView(cover: cover, size: Self.side, isCircle: true, placeholder: "person.fill")
      case .playlist: PlaylistPicture(cover: cover, mosaic: mosaic, size: Self.side)
      default: CoverView(cover: cover, size: Self.side)
      }
      Text(title.count > Self.longest ? title.prefix(Self.longest - 1) + "…" : title)
        .font(.system(size: 13, weight: .bold)).foregroundStyle(Ink.primary).lineLimit(1)
    }
    .padding(.init(top: 6, leading: 6, bottom: 6, trailing: 14))
    .background(Color.menu, in: Self.shape)
    .overlay { Self.shape.strokeBorder(.white.opacity(0.14)) }
    .opacity(0.9)
    // A wide title ends in dots.
    .frame(maxWidth: Self.room.width - Self.away.width, alignment: .leading)
  }
}

extension DragConfiguration {
  fileprivate static func withinApp(moves: Bool) -> Self {
    Self(operationsWithinApp: .init(allowCopy: true, allowMove: moves), operationsOutsideApp: .init(allowCopy: false))
  }
}
