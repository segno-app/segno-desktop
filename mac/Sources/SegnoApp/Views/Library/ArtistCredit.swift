import SegnoClient
import SwiftUI

/// Segno's credit: the pieces with an artist are links, the others plain text. Native text links keep wrapping, the
/// keyboard and VoiceOver for each of them.
struct ArtistCredit: View {
  let credit: [Credit]
  /// Without pieces.
  let name: String
  let open: (ArtistStub) -> Void

  var body: some View {
    Text(Self.linked(credit, name: name))
      .environment(
        \.openURL,
        OpenURLAction { url in
          guard let artist = Self.artist(of: url, in: credit) else { return .discarded }
          open(artist)
          return .handled
        })
  }

  static func linked(_ credit: [Credit], name: String) -> AttributedString {
    guard !credit.isEmpty else { return AttributedString(name) }
    return credit.reduce(into: AttributedString()) { text, piece in
      var part = AttributedString(piece.text)
      if let id = piece.artistId {
        part.link = URL(string: "segno-artist:")?.appending(queryItems: [URLQueryItem(name: "id", value: id)])
      } else {
        part.foregroundColor = .secondary
      }
      text.append(part)
    }
  }

  static func artist(of url: URL, in credit: [Credit]) -> ArtistStub? {
    guard url.scheme == "segno-artist" else { return nil }
    let id = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first?.value
    return credit.first { $0.artistId == id }.flatMap { piece in
      piece.artistId.map { ArtistStub(id: $0, name: piece.text) }
    }
  }
}
