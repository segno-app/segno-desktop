import SegnoClient
import SwiftUI

/// The sizes of a song's row: in the queue column, and in Now Playing, where there is more room.
struct QueueRowLook {
  static let column = QueueRowLook(
    title: 13, detail: 11, length: 11, number: 11, cover: 30, coverGap: 8, lineGap: 0, padding: 2,
    numberInk: Ink.tertiary, detailInk: Ink.secondary, lengthInk: Ink.tertiary, playingWeight: .regular)
  static let nowPlaying = QueueRowLook(
    title: 15, detail: 13, length: 13, number: 12, cover: 32, coverGap: 10, lineGap: 1, padding: 0,
    numberInk: .white.opacity(0.36), detailInk: .white.opacity(0.55), lengthInk: .white.opacity(0.5),
    playingWeight: .medium)

  let title, detail, length, number, cover, coverGap, lineGap, padding: CGFloat
  let numberInk, detailInk, lengthInk: Color
  let playingWeight: Font.Weight
}

/// A song under its album's header: the number or the playing mark, the title, who performs it when that is not the
/// album's artist, and the length. It reads by itself whether it plays, so another song draws only two rows again.
struct QueueSongRow: View {
  @Environment(Music.self) private var music
  @Environment(Theme.self) private var theme
  let song: QueueSong
  let isSelected: Bool
  var look = QueueRowLook.column
  /// Now Playing's column is as wide as its numbers. The mark may hang out of it, so the titles never move.
  var numberWidth: CGFloat?

  var body: some View {
    let playing = music.queue.current == song.id ? music.playingGlyph : nil
    HStack(spacing: numberWidth == nil ? 8 : UpNextMetrics.numberGap) {
      Color.clear
        .frame(width: numberWidth ?? 20, height: 1)
        .overlay(alignment: .trailing) { number(playing).fixedSize() }
      VStack(alignment: .leading, spacing: 0) {
        Text(song.title)
          .fontWeight(playing == nil ? nil : look.playingWeight)
          .foregroundStyle(Ink.row(playing == nil ? Ink.primary : theme.text, isSelected: isSelected))
        if let performer {
          Text(performer)
            .font(.system(size: look.detail))
            .foregroundStyle(Ink.row(Ink.secondary, isSelected: isSelected))
        }
      }
      .lineLimit(1)
      Spacer(minLength: 4)
      QueueSongLength(song: song, isSelected: isSelected, look: look)
    }
    .font(.system(size: look.title))
  }

  @ViewBuilder
  private func number(_ playing: PlayingGlyph?) -> some View {
    if let playing {
      PlayingMark(glyph: playing, isSelected: isSelected, height: numberWidth == nil ? nil : UpNextMetrics.markHeight)
        .font(.system(size: look.number))
    } else {
      Text(song.song?.track.map(String.init) ?? "–")
        .font(.system(size: look.number).monospacedDigit())
        .foregroundStyle(Ink.row(look.numberInk, isSelected: isSelected))
    }
  }

  private var performer: String? {
    guard let song = song.song, !song.artistName.isEmpty, song.artistName != song.albumArtistName else { return nil }
    return song.artistName
  }
}

/// A song that stands alone: its own cover, title, "artist · album", and the length. The mark stands before the title, not
/// on so small a cover (design guide §4).
struct QueueSingleRow: View {
  @Environment(Music.self) private var music
  @Environment(Theme.self) private var theme
  let song: QueueSong
  let isSelected: Bool
  var look = QueueRowLook.column

  var body: some View {
    let playing = music.queue.current == song.id ? music.playingGlyph : nil
    HStack(spacing: look.coverGap) {
      CoverView(cover: song.song?.cover, size: look.cover, width: .small)
      VStack(alignment: .leading, spacing: look.lineGap) {
        HStack(spacing: 4) {
          if let playing {
            PlayingMark(glyph: playing, isSelected: isSelected).font(.system(size: look.number))
          }
          Text(song.title)
            .fontWeight(playing == nil ? nil : look.playingWeight)
            .foregroundStyle(Ink.row(playing == nil ? Ink.primary : theme.text, isSelected: isSelected))
        }
        Text(line(song.song?.artistName, song.song?.albumName))
          .font(.system(size: look.detail))
          .foregroundStyle(Ink.row(look.detailInk, isSelected: isSelected))
      }
      .lineLimit(1)
      Spacer(minLength: 4)
      QueueSongLength(song: song, isSelected: isSelected, look: look)
    }
    .font(.system(size: look.title))
    .padding(.vertical, look.padding)
  }
}

/// This Mac's speaker in the album's colour, another device's glyph in plain ink (design guide §5).
private struct PlayingMark: View {
  @Environment(Theme.self) private var theme
  let glyph: PlayingGlyph
  let isSelected: Bool
  /// Nil: by the font.
  var height: CGFloat?

  var body: some View {
    Group {
      if let height {
        Image(systemName: glyph.name).resizable().scaledToFit().frame(height: height)
      } else {
        Image(systemName: glyph.name)
      }
    }
    .foregroundStyle(Ink.row(glyph.isHere ? theme.text : Ink.secondary, isSelected: isSelected))
    .accessibilityLabel(glyph.words)
  }
}

private struct QueueSongLength: View {
  let song: QueueSong
  let isSelected: Bool
  let look: QueueRowLook

  var body: some View {
    Text(song.song.map { songLength(ms: $0.durationMs) } ?? "")
      .font(.system(size: look.length).monospacedDigit())
      .foregroundStyle(Ink.row(look.lengthInk, isSelected: isSelected))
  }
}

/// Over an album's songs: cover, name, "artist · year · length". Where that does not fit, the year goes, then the end of the
/// artist's name; the length stays.
struct QueueAlbumRow: View {
  @Environment(Music.self) private var music
  let block: QueueBlock
  let isSelected: Bool

  var body: some View {
    // Known once its page was read. The line is there either way, so nothing moves when the year comes.
    let year = block.first.albumID.flatMap { music.pages[album: $0].value?.album }.flatMap(AlbumFacts.year)
    HStack(spacing: 10) {
      CoverView(cover: block.first.song?.cover, size: 44, width: .small)
      VStack(alignment: .leading, spacing: 2) {
        Text(block.title)
          .font(.system(size: 13, weight: .semibold))
          .foregroundStyle(Ink.row(Ink.primary, isSelected: isSelected))
        ViewThatFits(in: .horizontal) {
          Text(block.line(year: year))
          HStack(spacing: 0) {
            Text(block.artist)
            if let length = block.length {
              Text(block.artist.isEmpty ? length : " · " + length).fixedSize()
            }
          }
          // One line for VoiceOver too.
          .accessibilityElement(children: .combine)
        }
        .font(.system(size: 12).monospacedDigit())
        .foregroundStyle(Ink.row(Ink.secondary, isSelected: isSelected))
      }
      .lineLimit(1)
    }
    .padding(.top, 8)
    .padding(.bottom, 2)
  }
}
