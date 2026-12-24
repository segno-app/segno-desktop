import Foundation
import SegnoClient
import Testing

@testable import SegnoApp

private func ms(_ time: String) -> UInt64 {
  UInt64((try? Date(time, strategy: .iso8601))?.timeIntervalSince1970 ?? 0) * 1_000
}

/// The album page's words and numbers (REQ-BRW-04; design guide §8).
@MainActor
struct AlbumFactsTests {
  private let now = Date(ms: ms("2026-12-01T12:00:00Z"))
  private let calendar = {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = .gmt
    return calendar
  }()

  private let album = Album.sample("al") {
    ($0.name, $0.artistName) = ("Surfing with the Alien", "Joe Satriani")
    ($0.year, $0.originalYear, $0.songCount, $0.durationMs) = (1999, 1987, 10, 2_280_000)
    ($0.releaseTypes, $0.genres) = (["album"], ["Rock", "Hard Rock"])
    ($0.recordLabel, $0.catalogNumber, $0.audioFormat) = ("Mobile Fidelity", "UDCD-751", "FLAC 16/44.1")
    ($0.createdAt, $0.playCount, $0.lastListenedAt) = (ms("2024-03-02T10:00:00Z"), 2, ms("2026-03-14T20:00:00Z"))
  }

  @Test func lengths() {
    #expect(runtime(ms: 0) == nil && runtime(ms: 20_000) == "1m" && runtime(ms: 2_310_000) == "39m")
    #expect(runtime(ms: 4_260_000) == "1h 11m" && runtime(ms: 7_200_000) == "2h 0m")
    #expect(runtime(ms: 20_000, spoken: true) == "1 minute" && runtime(ms: 7_200_000, spoken: true) == "2 hours")
    #expect(runtime(ms: 4_260_000, spoken: true) == "1 hour 11 minutes")
    #expect(songLength(ms: 201_600) == "3:22" && songLength(ms: 4_000) == "0:04" && clock(ms: 58_900) == "0:58")
  }

  @Test func theLineUnderTheArtist() {
    let stub = AlbumStub(id: "al")
    #expect(AlbumFacts.headerLine(album, stub: stub) == "1987 · 10 songs · 38m")
    var other = album
    (other.releaseTypes, other.media, other.editionTitle) = (["ep"], "CD", "Deluxe Edition")
    #expect(AlbumFacts.headerLine(other, stub: stub) == "EP · 1987 · CD · Deluxe Edition · 10 songs · 38m")
    #expect(AlbumFacts.headerLine(other, stub: stub, spoken: true).hasSuffix("10 songs · 38 minutes"))
    #expect(AlbumFacts.headerLine(nil, stub: stub) == "")
    #expect(AlbumFacts.headerLine(nil, stub: AlbumStub(album)) == "1987 · 10 songs")
  }

  @Test func onlyACompilationSaysWhoPerforms() {
    let song = Song.sample("s1")
    #expect(album.performer(of: song) == nil)
    var compilation = album
    compilation.isCompilation = true
    #expect(compilation.performer(of: song) == "Epica")
  }

  @Test func whatKindOfReleaseItIs() {
    #expect(AlbumFacts.kind(of: ["album"]) == nil && AlbumFacts.kind(of: []) == nil)
    #expect(AlbumFacts.kind(of: ["album", "Live"]) == "Live" && AlbumFacts.kind(of: ["ep", "live"]) == "Live")
    #expect(AlbumFacts.kind(of: ["EP", "single"]) == "EP" && AlbumFacts.kind(of: ["single"]) == "Single")
    #expect(AlbumFacts.kind(of: ["ep", "album"]) == nil)
  }

  /// The order, words and dates of the design guide.
  @Test func factsUnderTheCover() {
    let facts = AlbumFacts.facts(album, now: now, calendar: calendar)
    #expect(facts.tags == ["Rock", "Hard Rock"])
    #expect(
      facts.rows.map { "\($0.label): \($0.value)" } == [
        "Added: Mar 2024", "Label: Mobile Fidelity", "Catalogue: UDCD-751",
        "Format: FLAC 16/44.1", "Plays: 2 · last in March",
      ])
    // The year of this copy, when the line under the title shows another one.
    var copy = album
    for (year, said) in [(1987, nil), (2012, "2012"), (nil, nil)] as [(Int32?, String?)] {
      copy.editionYear = year
      let rows = AlbumFacts.facts(copy, now: now, calendar: calendar).rows
      #expect(
        rows.first { $0.label == "Edition" }?.value == said && rows.first?.label == (said == nil ? "Added" : "Edition"))
    }
    // Nothing that Segno does not know, and no zero.
    #expect(AlbumFacts.facts(.sample("al"), now: now, calendar: calendar) == Facts())
    #expect(AlbumFacts.facts(nil, now: now, calendar: calendar) == Facts())
    #expect(AlbumFacts.plays(5, last: nil, now: now) == "5")
  }

  @Test func timesGoneBy() {
    func said(_ time: String) -> String {
      AlbumFacts.relative(Date(ms: ms(time)), now: now, calendar: calendar)
    }
    #expect(said("2026-12-01T00:10:00Z") == "today" && said("2026-12-02T00:00:00Z") == "today")
    // The day counts, not the hours.
    #expect(said("2026-11-30T23:50:00Z") == "yesterday")
    #expect(said("2026-11-28T09:00:00Z") == "3 days ago" && said("2026-11-23T09:00:00Z") == "a week ago")
    #expect(said("2026-11-15T09:00:00Z") == "2 weeks ago" && said("2026-11-01T09:00:00Z") == "in November")
    #expect(said("2025-03-14T20:00:00Z") == "in March 2025")
    var buddhist = Calendar(identifier: .buddhist)
    buddhist.timeZone = .gmt
    #expect(AlbumFacts.relative(Date(ms: ms("2025-03-14T20:00:00Z")), now: now, calendar: buddhist) == "in March 2025")
  }

  @Test("when an album was left starts its line, and is finer on the same day")
  func leftWhen() {
    func said(_ time: String?, at now: String = "2026-12-01T12:00:00Z") -> String? {
      var point = left
      point.updatedAt = time.map { ms($0) }
      return AlbumFacts.left(point, now: Date(ms: ms(now)), calendar: calendar)
    }
    #expect(said("2026-12-01T11:59:30Z") == "Just now" && said("2026-12-01T11:55:00Z") == "5 minutes ago")
    #expect(said("2026-11-30T23:50:00Z") == "Yesterday" && said("2026-11-01T09:00:00Z") == "In November")
    #expect(said("2026-11-30T23:50:00Z", at: "2026-12-01T00:05:00Z") == "Yesterday")
    // The clock of the other device is ahead.
    #expect(said("2026-12-01T00:00:20Z", at: "2026-11-30T23:59:50Z") == "Just now")
    #expect(said(nil) == nil)
  }

  private let left = ResumePoint(
    songId: "s4", index: 3, positionMs: 58_000, songDurationMs: 202_000, updatedAt: nil, updatedBy: nil)

  @Test func theButton() {
    func play(_ isCurrent: Bool, _ plays: Bool, _ resume: ResumePoint?) -> AlbumPlay {
      AlbumPlay(isCurrent: isCurrent, plays: plays, resume: resume)
    }
    #expect(play(false, false, nil).title == "Play" && play(false, false, left).title == "Resume Song 4")
    // What plays elsewhere changes nothing.
    #expect(play(false, true, left) == .resume(left) && play(false, true, nil) == .fromStart)
    // Details names it only while a press goes on from there.
    #expect(play(false, true, left).point == left && play(true, false, left).point == nil)
    // The queue's place is newer than the album's.
    #expect(play(true, false, left).title == "Resume" && play(true, false, nil) == .goOn)
    #expect(play(true, true, left).title == "Pause" && play(true, true, nil).glyph == "pause.fill")
    #expect(AlbumFacts.length(of: .sample("s4"), left: LeftAt(left)) == "0:58 of 3:22")
    #expect(AlbumFacts.length(of: .sample("s5"), left: LeftAt(left)) == "3:22")
    let begun = LeftAt(songID: "s4", positionMs: 999, durationMs: 202_000)
    #expect(AlbumFacts.length(of: .sample("s4"), left: begun) == "3:22")
  }

  @Test func theDeviceAnAlbumWasLeftOn() {
    let phone = Writer(deviceId: "phone", deviceName: "Pixel 9", kind: .phone)
    #expect(DeviceBadge(phone, thisDevice: "mac").name == "Pixel 9")
    #expect(DeviceBadge(phone, thisDevice: "mac").glyph == "smartphone")
    #expect(DeviceBadge(phone, thisDevice: "phone").name == "This Mac")
    #expect(DeviceBadge(Writer(deviceId: "x", deviceName: "", kind: nil), thisDevice: "mac").glyph == "hifispeaker")
    // Where an album was left has no glyph for a device that Segno has forgotten.
    let forgotten = Writer(deviceId: "x", deviceName: "Old Phone", kind: nil)
    #expect(DeviceBadge(known: forgotten, thisDevice: "mac") == nil)
    #expect(DeviceBadge(known: nil, thisDevice: "mac") == nil)
    #expect(DeviceBadge(known: forgotten, thisDevice: "x")?.name == "This Mac")
    #expect(DeviceBadge(known: phone, thisDevice: "mac")?.glyph == "smartphone")
  }

  @Test func discs() {
    var album = Album.sample("al")
    album.discs = [Disc(number: 2, title: "Live", durationMs: 60_000)]
    let discs = DiscSection.of(
      AlbumPage(
        album: album, songs: [.sample("a"), .sample("b", disc: 1), .sample("c", disc: 2), .sample("d", disc: 2)]))
    #expect(discs.map(\.number) == [1, 2] && discs.map { $0.songs.map(\.id) } == [["a", "b"], ["c", "d"]])
    #expect(discs.map(\.title) == [nil, "Live"] && discs.last?.durationMs == 60_000)
    #expect(DiscSection.haveHeadings(discs))
    #expect(!DiscSection.haveHeadings(DiscSection.of(AlbumPage(album: album, songs: [.sample("a")]))))
    let named = AlbumPage(album: album, songs: [.sample("a", subtitle: "Bonus")])
    #expect(DiscSection.haveHeadings(DiscSection.of(named)))
  }

  /// Segno says what is linked; no name is taken apart.
  @Test func theCreditsLinks() throws {
    let credit = [
      Credit(text: "Alice & Co", artistId: "ar 1&2"), Credit(text: " feat. ", artistId: nil),
      Credit(text: "Bob", artistId: "ar_2"),
    ]
    let text = ArtistCredit.linked(credit, name: "Something else")
    #expect(String(text.characters) == "Alice & Co feat. Bob")
    let artists = text.runs.compactMap(\.link).map { ArtistCredit.artist(of: $0, in: credit) }
    #expect(artists.map(\.?.id) == ["ar 1&2", "ar_2"] && artists.first??.name == "Alice & Co")
    #expect(ArtistCredit.linked([], name: "Alice & Bob").runs.allSatisfy { $0.link == nil })
    #expect(ArtistCredit.artist(of: try #require(URL(string: "https://example.org/?id=ar_2")), in: credit) == nil)
  }
}

/// REQ-BRW-03
@MainActor
struct AlbumsPageTests {
  @Test func headingsOfTheCoreMakeTheGroups() async throws {
    let sorted = [Heading.today, .today, .month(number: 11), .today, .letter(letter: "A")].enumerated()
      .map { SortedAlbum(album: .sample("\($0)"), heading: $1) }
    let core = FakeCore { _ in }
    core.library.withLock { $0.albums = sorted }
    let groups = try await AlbumGroup.read(core, .added)
    #expect(groups.map(\.title) == ["Today", "November", "Today", "A"])
    #expect(groups.map { $0.albums.map(\.id) } == [["0", "1"], ["2"], ["3"], ["4"]])
    #expect(Set(groups.map(\.id)).count == 4 && groups.map(\.isLetter) == [false, false, false, true])
    // A group that is new at the top leaves the ids of the others alone, and with them the place on the page.
    let later = AlbumGroup.of([SortedAlbum(album: .sample("new"), heading: .letter(letter: "0"))] + sorted)
    #expect(later.dropFirst().map(\.id) == groups.map(\.id))
  }

  @Test func theOrderIsKeptByName() {
    #expect(
      AlbumOrder.all.map(\.title) == ["Recently Added", "Recent Releases", "Best New", "Recently Played", "Title"])
    for order in AlbumOrder.all { #expect(AlbumOrder(name: order.name) == order) }
    #expect(AlbumOrder(name: "an order of a later version") == .added)
  }

  @Test func theGrid() {
    let page = AlbumsLayout(width: 984, count: 2_203)
    #expect(page.columns == 6 && page.pillsFit)
    #expect(AlbumsLayout(width: 1_280, count: 2_203).columns == 8)
    #expect(!AlbumsLayout(width: 600, count: 2_203).pillsFit)
    for width in stride(from: CGFloat(600), through: 2_000, by: 8) {
      let layout = AlbumsLayout(width: width, count: 2_203)
      let used = CGFloat(layout.columns) * layout.tile + CGFloat(layout.columns - 1) * layout.gap
      #expect(abs(used - (width - 2 * layout.margin)) < 0.01, "from edge to edge at \(width)")
      #expect(layout.gap >= 16 && layout.tile >= 128 && layout.tile.truncatingRemainder(dividingBy: 8) == 0)
    }
  }

  /// REQ-BRW-11, design guide §4: the whole set changes at 120, with the corners.
  @Test func theMarksOnACover() {
    #expect(CoverMarks(cover: 64) == CoverMarks(cover: 119.5) && CoverMarks(cover: 120) == CoverMarks(cover: 400))
    let (small, large) = (CoverMarks(cover: 119), CoverMarks(cover: 120))
    #expect(
      [small.inset, small.size, small.play] == [5, 16, 28] && [large.inset, large.size, large.play] == [7, 20, 36])
    #expect([40, 48, 119, 120, 390].map { PageMetrics.radius(cover: $0, .standard) } == [4, 6, 6, 8, 8])
    #expect(PageMetrics.radius(cover: 224, .large) == 10)
  }

  /// By what is drawn, which is what the guide measures.
  @Test(arguments: [16, 20] as [CGFloat]) func signsFillTheirRoom(disc: CGFloat) {
    let marks = CoverMarks(cover: disc == 16 ? 64 : 120)
    func drawn(_ glyph: PlayingGlyph) -> CGSize {
      let scale = Sign.scale(of: glyph.isHere ? PlayingGlyph.playsHere : glyph.name, in: marks.room(for: glyph))
      let ink = Sign.ink(of: glyph.name)
      return CGSize(width: ink.width * scale, height: ink.height * scale)
    }
    let speaker = drawn(PlayingGlyph(output: nil, plays: true))
    // Apple's speaker with waves is wider for its height than the guide's room. Its size at 100 pt is in whole points and
    // differs by one between computers.
    #expect(abs(speaker.width - (disc == 16 ? 10 : 12)) < 0.2 && speaker.height > 0.44 * disc)
    let quiet = drawn(PlayingGlyph(output: nil, plays: false))
    #expect(quiet.width < speaker.width && quiet.height <= speaker.height)
    for kind in [Kind.phone, .tablet, .laptop, .desktop, .car, .web, .other] {
      let device = Device(
        id: "d", name: "", appName: "", kind: kind, online: true, isHolder: true, canPlay: true)
      let glyph = PlayingGlyph(output: device, plays: true)
      let (size, room) = (drawn(glyph), marks.room(for: glyph))
      #expect(size.width <= room.width + 0.01 && size.height <= room.height + 0.01, "\(kind)")
      #expect(size.width > room.width - 0.01 || size.height > room.height - 0.01, "\(kind)")
      // A symbol that this macOS does not have would be a dot.
      #expect(Sign.ink(of: glyph.name).height > 20, "\(kind)")
    }
  }

  /// The detail pages' cover and title.
  @Test func theDetailPage() {
    func layout(_ width: CGFloat, _ height: CGFloat, _ title: String = "Omega") -> DetailLayout {
      DetailLayout(size: CGSize(width: width, height: height), title: title)
    }
    let page = layout(990, 790)
    #expect(page.margin == 40 && page.cover == 376 && page.titleSize == 40 && page.titleLines == 1)
    #expect(layout(1_400, 900).cover == 400)
    // A low window leaves room for the facts.
    #expect(layout(990, 530).cover == 280)
    let folded = DetailLayout(size: CGSize(width: 990, height: 450), title: "Omega", detailsAreOpen: false)
    #expect(folded.cover == 360)
    let narrow = layout(600, 790)
    #expect(narrow.margin == 24 && narrow.cover == 224 && narrow.textWidth == 304)
    let long = layout(990, 790, "Lucro Sucio; Los Restos del Fuego, Unfinished Business and Everything After")
    #expect(long.titleSize == 28 && long.titleLines == 2)
    let scaled = layout(990, 790, "Surfing with the Alien Again (Live)")
    #expect(scaled.titleLines == 1 && (28..<40).contains(scaled.titleSize))
    #expect(DetailLayout.stepped(CGSize(width: 997, height: 801)) == CGSize(width: 992, height: 800))
  }
}
