import SegnoClient
import SwiftUI

/// The player at the bottom of every page. It is there as long as there is a song.
struct PlayerCapsule: View {
  static let foldsAfter: Duration = .seconds(3)

  @Environment(Music.self) private var music

  var body: some View {
    let now = music.now
    ZStack {
      if let now {
        Capsule(now: now)
          .padding(.bottom, PageMetrics.bottom)
          .transition(.opacity.combined(with: .scale(scale: 0.97, anchor: .bottom)))
      }
    }
    .animation(.easeInOut(duration: 0.2), value: now == nil)
    .background { WindowSight { music.position.seen($0) }.frame(width: 0, height: 0) }
  }

  private struct Capsule: View {
    @Environment(Music.self) private var music
    @Environment(NowPlaying.self) private var nowPlaying
    @Environment(Theme.self) private var theme
    let now: NowSong
    @State private var showsVolume = false
    @State private var showsPlayOn = false
    @State private var isHovered = false

    var body: some View {
      let isElsewhere = music.elsewhere != nil
      let layout = CapsuleLayout(hasPill: isElsewhere)
      HStack(spacing: 0) {
        Transport(now: now)
        Spacer().frame(width: CapsuleLayout.transportToTrack)
        CapsuleSong(now: now, showsVolume: showsVolume, showsPlayOn: $showsPlayOn).layoutPriority(1)
        Spacer().frame(width: CapsuleLayout.trackToTrailing)
        CapsuleOutput(showsVolume: $showsVolume)
      }
      .padding(.leading, CapsuleLayout.leading)
      .padding(.trailing, layout.trailing)
      .frame(width: CapsuleLayout.width, height: CapsuleLayout.height)
      .glassEffect(.regular.tint(theme.capsuleTint), in: .capsule)
      .contentShape(.interaction, .capsule)
      .onHover { isHovered = $0 }
      // Not under the pointer, and not while Play On is open from it.
      .task(id: showsVolume && !isHovered && !showsPlayOn) {
        guard showsVolume, !isHovered, !showsPlayOn else { return }
        do { try await music.wait(PlayerCapsule.foldsAfter) } catch { return }
        showsVolume = false
      }
      .background { if showsVolume { EscapeWatch { showsVolume = false }.frame(width: 0, height: 0) } }
      .onChange(of: isElsewhere) { if isElsewhere { showsVolume = false } }
      .onChange(of: nowPlaying.isShown) { if nowPlaying.isShown { showsVolume = false } }
    }
  }
}

/// The measures of the five buttons, in the capsule and in Now Playing.
struct TransportLook {
  static let capsule = TransportLook(side: .side, play: .play, wing: .wing, gap: 2, wingGap: 4, nudge: 1.5)

  let side, play, wing: CapsuleGlyph
  let gap, wingGap: CGFloat
  /// play.fill looks left of its centre.
  let nudge: CGFloat
}

/// Previous, Play and Next, between Shuffle and Repeat. With a DJ, Dislike and Skip Album stand there instead
/// (REQ-QUE-07).
struct Transport: View {
  @Environment(Music.self) private var music
  @Environment(Theme.self) private var theme
  let now: NowSong
  var look = TransportLook.capsule
  @State private var dislikes = 0
  @State private var isFlashing = false

  var body: some View {
    let isDJ = music.live?.queue?.station != nil
    HStack(spacing: look.wingGap) {
      ZStack {
        if isDJ { dislike.transition(Self.wing) } else { shuffle.transition(Self.wing) }
      }
      HStack(spacing: look.gap) {
        CapsuleButton(title: "Previous", symbol: "backward.fill", glyph: look.side, action: music.previous)
          .disabled(!music.canGoBack)
        CapsuleButton(
          title: play, symbol: music.showsPause ? "pause.fill" : "play.fill", glyph: look.play,
          // Where another device plays, Segno decides where Play goes.
          help: music.elsewhere == nil ? "\(play) — \(line(now.title, now.artistName))" : play,
          nudge: music.showsPause ? 0 : look.nudge, action: music.playOrPause)
        CapsuleButton(title: "Next", symbol: "forward.fill", glyph: look.side, action: music.next)
          .disabled(!music.canGoNext)
      }
      ZStack {
        if isDJ { skipAlbum.transition(Self.wing) } else { `repeat`.transition(Self.wing) }
      }
    }
    .animation(theme.isStill ? nil : .spring(duration: 0.28, bounce: 0), value: isDJ)
  }

  private var shuffle: some View {
    CapsuleButton(
      title: "Shuffle", symbol: "shuffle", glyph: look.wing,
      isLit: music.shuffles, hasPlate: true, action: music.toggleShuffle
    )
    .disabled(!music.hasModes)
    .accessibilityAddTraits(.isToggle)
    .accessibilityValue(music.shuffles ? "On" : "Off")
  }

  private var `repeat`: some View {
    let mode = music.repeats
    return CapsuleButton(
      title: "Repeat", symbol: mode == .one ? "repeat.1" : "repeat", glyph: look.wing,
      help: mode == .off ? "Repeat" : mode == .all ? "Repeat the Queue" : "Repeat This Song",
      isLit: mode != .off, hasPlate: true, action: music.nextRepeat
    )
    .disabled(!music.hasModes)
    .accessibilityValue(mode == .off ? "Off" : mode == .all ? "Queue" : "Song")
    // The value says it.
    .accessibilityHint("")
  }

  private var dislike: some View {
    CapsuleButton(
      title: "Dislike on \(station)", symbol: isFlashing ? "hand.thumbsdown.fill" : "hand.thumbsdown",
      glyph: look.wing, help: "Dislike: skip this album and never play it on \(station)", isLit: isFlashing
    ) {
      dislikes += 1
      music.dislikeAlbum()
    }
    .disabled(!music.canDislike)
    .task(id: dislikes) {
      guard dislikes > 0 else { return }
      isFlashing = true
      try? await Task.sleep(for: .milliseconds(600))
      isFlashing = false
    }
  }

  private var skipAlbum: some View {
    CapsuleButton(title: "Skip Album", symbol: "forward.end.alt", glyph: look.wing, action: music.skipAlbum)
      .disabled(!music.canSkipAlbum)
  }

  private static let wing = AnyTransition.opacity.combined(with: .scale(scale: 0.85))

  private var play: String { music.showsPause ? "Pause" : "Play" }
  private var station: String { music.live?.queue?.station.flatMap(music.stationName) ?? "this DJ" }
}

/// The cover, and beside it the song's line over the seek bar. The unfolded volume takes the place of both. The cover and
/// the line open Now Playing.
private struct CapsuleSong: View {
  @Environment(Music.self) private var music
  @Environment(NowPlaying.self) private var nowPlaying
  let now: NowSong
  let showsVolume: Bool
  @Binding var showsPlayOn: Bool
  @State private var drag: SeekDrag?
  @State private var coverIsHovered = false
  @State private var lineIsHovered = false

  var body: some View {
    HStack(spacing: CapsuleLayout.coverGap) {
      Button(action: nowPlaying.open) {
        CoverView(cover: now.cover, size: CapsuleLayout.cover, width: .small)
          .overlay { OpensMark(isShown: coverIsHovered || lineIsHovered && !showsVolume) }
      }
      .modifier(QuietButton())
      .onHover { coverIsHovered = $0 }
      .help("Show Now Playing")
      .accessibilityLabel("Show Now Playing")
      VStack(spacing: 0) {
        HStack(alignment: .firstTextBaseline, spacing: CapsuleLayout.timeGap) {
          SongLine(title: now.title, artist: now.artistName).frame(maxWidth: .infinity, alignment: .leading)
          if music.interruption == nil { CapsuleTime(entry: now.entry, drag: drag).fixedSize().layoutPriority(1) }
        }
        .frame(height: CapsuleLayout.lineHeight)
        .padding(.top, CapsuleLayout.lineTop)
        .frame(height: CapsuleLayout.seekTop, alignment: .top)
        .contentShape(.rect)
        .onHover { lineIsHovered = $0 }
        // No button: for VoiceOver the cover is it, and this stays text.
        .onTapGesture(perform: nowPlaying.open)
        PlaceInSong(entry: now.entry, drag: $drag).frame(height: CapsuleLayout.seekHeight)
      }
      .opacity(showsVolume ? 0 : 1)
      .allowsHitTesting(!showsVolume)
      .accessibilityHidden(showsVolume)
      .overlay { if showsVolume { UnfoldedVolume(showsPlayOn: $showsPlayOn).transition(.opacity) } }
      .animation(.easeInOut(duration: 0.2), value: showsVolume)
    }
  }
}

/// Over the capsule's cover, under the pointer: it opens something, and does not play.
private struct OpensMark: View {
  @Environment(Theme.self) private var theme
  let isShown: Bool

  var body: some View {
    let shape = RoundedRectangle(
      cornerRadius: PageMetrics.radius(cover: CapsuleLayout.cover, .small), style: .continuous)
    ZStack {
      if isShown {
        ZStack {
          shape.fill(.black.opacity(theme.isHighContrast ? 0.55 : 0.42))
          shape.strokeBorder(.white.opacity(0.10), lineWidth: 0.5)
          Image(systemName: "arrow.up.left.and.arrow.down.right")
            .font(.system(size: 12, weight: .semibold))
            .foregroundStyle(.white)
            .shadow(color: .black.opacity(0.5), radius: 2, y: 0.5)
        }
        .transition(.opacity)
      }
    }
    .animation(.easeOut(duration: isShown ? 0.12 : 0.18), value: isShown)
    .accessibilityHidden(true)
  }
}

/// The title, and the artist only when there is room for all of both.
struct SongLine: View {
  let title: String
  let artist: String

  var body: some View {
    let title = Text(title).font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.94))
    ViewThatFits(in: .horizontal) {
      if !artist.isEmpty {
        HStack(alignment: .firstTextBaseline, spacing: 0) {
          title
          Text(" · \(artist)").font(.system(size: 12)).foregroundStyle(.white.opacity(0.56))
        }
        .fixedSize()
      }
      title.truncationMode(.tail)
    }
    .lineLimit(1)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(artist.isEmpty ? self.title : "\(self.title), \(artist)")
  }
}

/// "2:36 / 6:48". The only text that is drawn again by the second.
private struct CapsuleTime: View {
  @Environment(Music.self) private var music
  let entry: QueueEntry
  let drag: SeekDrag?

  var body: some View {
    let position = music.position
    let duration = position.place.durationMs
    let dragged = drag.flatMap { $0.entry == entry ? $0.ms(of: duration) : nil }
    let elapsed = clock(ms: dragged ?? position.seconds * 1_000)
    let length = songLength(ms: duration)
    HStack(spacing: 0) {
      Text(elapsed).foregroundStyle(.white.opacity(dragged == nil ? 0.62 : 0.94))
      Text(" / ").foregroundStyle(.white.opacity(0.28))
      Text(length).foregroundStyle(.white.opacity(0.42))
    }
    .font(.system(size: 11).monospacedDigit())
    .accessibilityElement(children: .ignore)
    .accessibilityLabel("\(elapsed) of \(length)")
  }
}

/// The seek bar, or why there is none (REQ-CON-09).
struct PlaceInSong: View {
  /// A move that is quicker shows only the spinner.
  private static let patience: Duration = .milliseconds(300)

  @Environment(Music.self) private var music
  let entry: QueueEntry
  @Binding var drag: SeekDrag?
  var look = SeekLook.capsule
  @State private var isMoving = false

  var body: some View {
    let comesHere = music.live?.movingToId == music.account.deviceID
    Group {
      if comesHere, isMoving {
        HStack(spacing: 6) {
          ProgressView().controlSize(.mini)
          Text(music.elsewhere.map { "Taking over from \(Words.name(ofDevice: $0.name))…" } ?? "Starting on this Mac…")
        }
      } else if let words = music.interruption {
        Text(words).help(words)
      } else {
        SeekBar(entry: entry, drag: $drag, look: look)
      }
    }
    .font(.system(size: 11))
    .foregroundStyle(.white.opacity(0.62))
    .lineLimit(1)
    .frame(maxWidth: .infinity, alignment: .leading)
    .task(id: comesHere) {
      isMoving = false
      guard comesHere else { return }
      do { try await Task.sleep(for: Self.patience) } catch { return }
      isMoving = true
    }
  }
}
