import QuartzCore
import SegnoClient
import Testing

@testable import SegnoApp

/// REQ-CON-02, REQ-PLY-09: where the song is between two words of the core.
@MainActor
struct PositionTests {
  private final class Time {
    var ms: UInt64 = 1_000_000
  }

  private let time = Time()
  private let position: Position

  init() {
    let time = time
    position = Position { time.ms }
  }

  /// The core says that the song is there now.
  private func told(_ ms: UInt64, running: Bool = true) {
    position.take(Place(positionMs: ms, at: time.ms, running: running, durationMs: 300_000))
  }

  @Test func runsWithTheClockAndStandsWhenPaused() {
    told(10_000)
    time.ms += 5_500
    #expect(position.ms == 15_500)
    told(15_500, running: false)
    time.ms += 60_000
    #expect(position.ms == 15_500 && position.seconds == 15)
    // It never runs past the song's end.
    told(299_000)
    time.ms += 60_000
    #expect(position.ms == 300_000)
  }

  /// The view follows without a word from the core, and does nothing while nobody sees it.
  @Test func ticksOnlyWhileItIsSeen() async throws {
    told(10_990)
    #expect(!position.ticks)
    position.seen(true)
    #expect(position.ticks && position.seconds == 10)
    time.ms += 20
    #expect(try await eventually { position.seconds == 11 })

    position.seen(false)
    #expect(!position.ticks)
    // What happened meanwhile shows at once.
    time.ms += 42_000
    #expect(position.seconds == 11)
    position.seen(true)
    #expect(position.seconds == 53 && position.ticks)

    told(53_010, running: false)
    #expect(!position.ticks)
    // At its end the song stands, until the core says what comes next.
    told(299_990)
    time.ms += 20
    #expect(try await eventually { !position.ticks })
    #expect(position.seconds == 300)
  }

  /// After a sleep the clock is right at once, and what ran by itself is told to look at it.
  @Test func afterASleep() {
    position.seen(true)
    told(10_000)
    let looks = position.looks
    time.ms += 90_000
    position.look()
    #expect(position.seconds == 100 && position.looks == looks + 1)
  }

  /// The song's place is one value until something happens to it, so what shows it moves by itself.
  @Test func aTickIsNoNewPlace() {
    told(10_000)
    let place = position.place
    time.ms += 5_000
    position.look()
    #expect(position.place == place && position.seconds == 15)
  }

  /// It is there before the core says so, and then the core counts.
  @Test func aSeekShowsAtOnce() {
    told(10_000)
    time.ms += 1_000
    position.ask(200_000)
    #expect(position.ms == 200_000 && position.seconds == 200)
    time.ms += 700
    #expect(position.ms == 200_700)
    told(11_700)
    #expect(position.ms == 11_700)
    told(11_700, running: false)
    position.ask(5_000)
    time.ms += 700
    #expect(position.ms == 5_000)
  }

  /// The fill runs by itself, so a word that changes nothing leaves it alone.
  @Test func theLineRunsOn() {
    let line = SeekLineView.Line(part: 0.2, secondsToEnd: 160, seconds: 200)
    let later = line.after(16)
    #expect(abs(later.part - 0.28) < 0.000_1 && later.secondsToEnd == 144)
    #expect(line.after(1_000).part == 1)
    #expect(later.continues(SeekLineView.Line(part: 0.280_5, secondsToEnd: 143.9, seconds: 200)))
    // A seek, a pause, another song.
    #expect(!later.continues(SeekLineView.Line(part: 0.29, secondsToEnd: 142, seconds: 200)))
    #expect(!later.continues(SeekLineView.Line(part: 0.28, seconds: 200)))
    #expect(!later.continues(SeekLineView.Line(part: 0.28, secondsToEnd: 72, seconds: 100)))
    let still = SeekLineView.Line(part: 0.2, seconds: 200)
    #expect(still.after(100) == still)
  }
}
