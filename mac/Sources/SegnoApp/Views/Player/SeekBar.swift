import SegnoClient
import SwiftUI

/// The measures of the seek bar, in the capsule and in Now Playing.
struct SeekLook: Equatable {
  static let capsule = SeekLook(
    height: CapsuleLayout.seekHeight, centre: CapsuleLayout.seekCentre, line: 3, activeLine: 5, thumb: 9, rail: 0.16,
    pausedFill: 0.68)
  static let nowPlaying = SeekLook(
    height: 24, centre: 12, line: 4, activeLine: 6, thumb: 12, rail: 0.18, pausedFill: 1)

  /// Of the strip that catches clicks, and in it the middle of the line.
  let height, centre: CGFloat
  let line, activeLine, thumb: CGFloat
  /// White, this strong.
  let rail: Double
  let pausedFill: Float
}

/// The place in the song as a line, and a drag to another one. While the song runs the fill moves by itself, so this view is
/// drawn only when the place changes.
struct SeekBar: View {
  @Environment(Music.self) private var music
  let entry: QueueEntry
  @Binding var drag: SeekDrag?
  var look = SeekLook.capsule
  @State private var isHovered = false

  var body: some View {
    let position = music.position
    let place = position.place
    let duration = Double(place.durationMs)
    // What was dragged when another song began is over.
    let drag = drag.flatMap { $0.entry == entry ? $0 : nil }
    let canSeek = music.canSeek
    let isActive = canSeek && (isHovered || drag != nil)
    GeometryReader { geometry in
      let width = max(geometry.size.width, 1)
      let _ = position.looks
      let part = duration > 0 ? drag?.part ?? Double(position.ms) / duration : 0
      SeekLine(
        state: SeekLineView.Line(
          part: part, secondsToEnd: place.running && drag == nil ? duration * (1 - part) / 1_000 : nil,
          seconds: duration / 1_000),
        isActive: isActive, opacity: music.showsPause || drag != nil ? 1 : look.pausedFill, look: look
      )
      .frame(height: 2 * look.centre)
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      .contentShape(.rect)
      .gesture(
        DragGesture(minimumDistance: 0)
          .onChanged { value in
            guard canSeek else { return }
            self.drag = SeekDrag(entry: self.drag?.entry ?? entry, part: min(max(value.location.x / width, 0), 1))
          }
          .onEnded { _ in
            self.drag.map(music.seek)
            self.drag = nil
          }
      )
    }
    .frame(height: look.height)
    .opacity(canSeek ? 1 : 0.35)
    .onHover { isHovered = $0 }
    .accessibilityHidden(true)
    .overlay { SpokenPlace().allowsHitTesting(false) }
  }
}

/// The seek bar for VoiceOver.
private struct SpokenPlace: View {
  @Environment(Music.self) private var music

  var body: some View {
    let position = music.position
    let duration = position.place.durationMs
    Color.clear
      .accessibilityElement()
      .accessibilityLabel("Playback position")
      .accessibilityValue("\(clock(ms: position.seconds * 1_000)) of \(songLength(ms: duration))")
      .accessibilityAdjustableAction(music.seek)
  }
}

/// The line, its fill and its thumb. Core Animation, because SwiftUI would draw what moves for every frame.
private struct SeekLine: NSViewRepresentable {
  @Environment(Theme.self) private var theme
  let state: SeekLineView.Line
  let isActive: Bool
  let opacity: Float
  let look: SeekLook

  func makeNSView(context: Context) -> SeekLineView { SeekLineView(look) }

  func updateNSView(_ view: SeekLineView, context: Context) {
    view.look(
      isActive: isActive, fill: theme.fill.resolve(in: context.environment).cgColor, opacity: opacity,
      fade: theme.isStill ? 0 : Theme.fadeSeconds)
    view.show(state)
  }
}

final class SeekLineView: NSView {
  struct Line: Equatable {
    /// Of the song, from 0 to 1.
    var part = 0.0
    /// Nil: it stands.
    var secondsToEnd: Double?
    /// Of the whole song.
    var seconds = 0.0

    /// Where a fill is that has run for so long.
    func after(_ elapsed: Double) -> Line {
      guard let secondsToEnd, secondsToEnd > 0 else { return self }
      let elapsed = min(elapsed, secondsToEnd)
      return Line(
        part: part + (1 - part) * elapsed / secondsToEnd, secondsToEnd: secondsToEnd - elapsed, seconds: seconds)
    }

    /// Too small a step to be seen: what runs already runs on.
    func continues(_ other: Line) -> Bool {
      secondsToEnd != nil && other.secondsToEnd != nil && seconds == other.seconds
        && abs(part - other.part) * seconds < 0.25
    }
  }

  private let look: SeekLook
  private let rail = CALayer()
  private let fill = CALayer()
  private let thumb = CALayer()
  private var line = Line()
  private var since = CACurrentMediaTime()
  private var isActive = false

  init(_ look: SeekLook = .capsule) {
    self.look = look
    super.init(frame: .zero)
    wantsLayer = true
    fill.anchorPoint = CGPoint(x: 0, y: 0.5)
    rail.backgroundColor = NSColor.white.withAlphaComponent(look.rail).cgColor
    layer?.addSublayer(rail)
    layer?.addSublayer(fill)
    let circle = CGRect(x: 0, y: 0, width: look.thumb, height: look.thumb)
    thumb.bounds = circle
    thumb.cornerRadius = look.thumb / 2
    thumb.backgroundColor = .white
    thumb.shadowPath = CGPath(ellipseIn: circle, transform: nil)
    thumb.shadowOpacity = 0.35
    thumb.shadowRadius = 1.5
    thumb.shadowOffset = .zero
    thumb.isHidden = true
    layer?.addSublayer(thumb)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { nil }

  override var isFlipped: Bool { true }

  /// Clicks are the drag's above.
  override func hitTest(_ point: NSPoint) -> NSView? { nil }

  /// Under the pointer it is thicker, and its thumb shows.
  func look(isActive: Bool, fill colour: CGColor, opacity: Float, fade: Double) {
    if fill.backgroundColor != colour {
      CATransaction.begin()
      CATransaction.setAnimationDuration(fade)
      fill.backgroundColor = colour
      CATransaction.commit()
    }
    if fill.opacity != opacity { fill.opacity = opacity }
    if self.isActive != isActive {
      self.isActive = isActive
      needsLayout = true
    }
  }

  func show(_ new: Line) {
    let now = CACurrentMediaTime()
    let shown = line.after(now - since)
    guard new != shown, !new.continues(shown) else { return }
    (line, since) = (new, now)
    draw()
  }

  /// In another width, or thicker, it goes on from where it is.
  override func layout() {
    super.layout()
    let now = CACurrentMediaTime()
    (line, since) = (line.after(now - since), now)
    draw()
  }

  private func draw() {
    let (width, middle, thickness) = (bounds.width, bounds.height / 2, isActive ? look.activeLine : look.line)
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    rail.frame = CGRect(x: 0, y: middle - thickness / 2, width: width, height: thickness)
    rail.cornerRadius = thickness / 2
    fill.removeAnimation(forKey: "runs")
    fill.bounds = CGRect(x: 0, y: 0, width: width * line.part, height: thickness)
    fill.position = CGPoint(x: 0, y: middle)
    fill.cornerRadius = thickness / 2
    thumb.removeAnimation(forKey: "runs")
    let end = width - look.thumb / 2
    let start = min(max(width * line.part, look.thumb / 2), end)
    thumb.position = CGPoint(x: start, y: middle)
    thumb.isHidden = !isActive
    CATransaction.commit()
    guard let seconds = line.secondsToEnd, seconds > 0, width > 0, line.part < 1 else { return }
    fill.add(runs("bounds.size.width", from: width * line.part, to: width, in: seconds), forKey: "runs")
    if isActive { thumb.add(runs("position.x", from: start, to: end, in: seconds), forKey: "runs") }
  }

  private func runs(_ key: String, from start: CGFloat, to end: CGFloat, in seconds: Double) -> CABasicAnimation {
    let runs = CABasicAnimation(keyPath: key)
    runs.fromValue = start
    runs.toValue = end
    runs.duration = seconds
    runs.fillMode = .forwards
    runs.isRemovedOnCompletion = false
    return runs
  }
}
