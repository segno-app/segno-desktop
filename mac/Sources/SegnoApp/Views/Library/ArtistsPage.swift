import SegnoClient
import SwiftUI

/// Recently played artists, then all of them under Segno's letters (REQ-BRW-01).
struct ArtistsPage: View {
  private static let recentCount: UInt32 = 24

  @Environment(Music.self) private var music
  @Environment(LibraryNavigation.self) private var navigation
  @Environment(LibrarySearch.self) private var search
  @State private var width = PageWidth.last
  @State private var filter = ""
  @FocusState private var gridHasFocus: Bool
  @State private var jump: ArtistJump

  /// `jump` is given by tests, which type no keys.
  init(jump: ArtistJump = ArtistJump()) {
    _jump = State(initialValue: jump)
  }

  var body: some View {
    let layout = ArtistsLayout(width: width)
    let recent = music.pages.recentArtists
    let all = music.pages.allArtists
    ScrollViewReader { proxy in
      ScrollView {
        VStack(alignment: .leading, spacing: 32) {
          if let failure = all.failure {
            FailureView(title: "Couldn’t Load Artists", message: failure)
          } else if all.value == nil, recent.value?.isEmpty != false {
            LoadingView()
          }
          if let artists = recent.value, !artists.isEmpty {
            PagedSection(title: "Recently Played", count: artists.count, pageSize: layout.recentColumns) { range in
              HStack(alignment: .top, spacing: layout.recentGap) {
                ForEach(artists[range], id: \.id) { artist in
                  ArtistCircle(artist: artist) { open(artist) }
                }
              }
            }
          }
          // Not before the list is here: no count of none over the spinner.
          if let artists = all.value {
            list(artists, of: all, layout, proxy: proxy)
          }
        }
        .pageContent(margin: layout.margin)
      }
      .measuresPageWidth($width)
      // A letter that still waits must not take the user away from where they have gone since.
      .onScrollGeometryChange(for: CGFloat.self, of: \.contentOffset.y) { _, y in jump.scrolled(to: y) }
    }
    .onChange(of: filter) { jump.forget() }
    .navigationTitle("Artists")
    .shows(.playing)
    .reads(\.recentArtists) { try await $0.recentArtists(count: Self.recentCount) }
    .reads(\.allArtists, start: ArtistGroup.start, { try await $0.artists() })
  }

  private func list(
    _ artists: [Artist], of read: Read<[Artist]>, _ layout: ArtistsLayout, proxy: ScrollViewProxy
  ) -> some View {
    let groups = ArtistGroup.of(artists, filter: filter)
    let column = GridItem(.flexible(), spacing: 24, alignment: .leading)
    // The matches in the beginning are not all of them: no count then.
    let isPartial = read.isStart && !filter.trimmingCharacters(in: .whitespaces).isEmpty
    return VStack(alignment: .leading, spacing: 12) {
      HStack(spacing: 8) {
        CountedHeading(title: "All Artists", total: isPartial ? nil : read.count(shown: artists.count))
        Spacer(minLength: 16)
        FilterField(text: $filter).frame(maxWidth: 300)
      }
      .frame(height: 28)
      LazyVGrid(columns: Array(repeating: column, count: layout.columns), alignment: .leading, spacing: 4) {
        ForEach(groups) { group in
          SwiftUI.Section {
            ForEach(group.artists, id: \.id) { artist in
              ArtistRow(artist: artist) { open(artist) }.id(ListedArtist(id: artist.id))
            }
          } header: {
            BrowserHeading(title: group.letter, isLetter: true)
          }
        }
      }
      // The grid, not the page, takes the keys for type-select: a focusable page keeps the Filter field from them.
      .focusable()
      .focusEffectDisabled()
      .focused($gridHasFocus)
      .contentShape(Rectangle())
      .onTapGesture { gridHasFocus = true }
      // Not while the toolbar's search field has the keyboard: the next letter belongs to the field.
      .onAppear { if !search.fieldIsFocused { gridHasFocus = true } }
      .onChange(of: navigation.path.isEmpty) { _, isOnTop in
        // Gone to another page, by whichever way: a letter that still waits is over.
        if !isOnTop { jump.forget() }
        if isOnTop, !search.fieldIsFocused { gridHasFocus = true }
      }
      .onChange(of: search.fieldIsFocused) { _, focused in if focused { gridHasFocus = false } }
      .onKeyPress(phases: .down) { typeSelect($0, in: groups, isStart: read.isStart) }
      .onChange(of: read.isStart) { _, isStart in if !isStart { jump.arrived(in: groups) } }
      .onChange(of: jump.target) { _, target in
        if let target { proxy.scrollTo(ListedArtist(id: target.artistID), anchor: .top) }
      }
      if groups.isEmpty, !filter.isEmpty {
        // The rest of the list may have it.
        if read.isStart {
          LoadingView()
        } else {
          ContentUnavailableView.search(text: filter).frame(maxWidth: .infinity)
        }
      }
    }
  }

  private func open(_ artist: Artist) {
    // Otherwise SwiftUI hands the focus to the artist page's first control, and takes the keyboard back out of the
    // search field when that page goes.
    gridHasFocus = false
    navigation.open(.artist(ArtistStub(artist)))
  }

  private func typeSelect(_ press: KeyPress, in groups: [ArtistGroup], isStart: Bool) -> KeyPress.Result {
    guard press.modifiers.isDisjoint(with: [.command, .control, .option]),
      let scalar = press.characters.unicodeScalars.first, press.characters.unicodeScalars.count == 1,
      !CharacterSet.controlCharacters.contains(scalar), !(0xF700...0xF8FF).contains(scalar.value)
    else { return .ignored }
    // A space alone is not the start of a name: the system has it.
    guard jump.isOpen() || !CharacterSet.whitespaces.contains(scalar) else { return .ignored }
    jump.type(press.characters, in: groups, isStart: isStart)
    return .handled
  }
}

/// Type-select on Artists: characters typed within a second make one prefix, and the first artist whose name starts with
/// it scrolls to the top.
@MainActor @Observable
final class ArtistJump {
  /// Where to scroll. Each is a new one, also to the same artist.
  struct Target: Equatable {
    let artistID: String
    let number: Int
  }

  private(set) var target: Target?
  @ObservationIgnored private var typed = ""
  @ObservationIgnored private var typedAt = Date.distantPast
  /// What was typed for an artist that the beginning of the list does not have (REQ-BRW-10).
  @ObservationIgnored private var sought: String?
  @ObservationIgnored private var offset: CGFloat = 0

  /// More characters still join what was typed.
  func isOpen(at now: Date = Date()) -> Bool { now.timeIntervalSince(typedAt) < 1 && !typed.isEmpty }

  /// The first match of the beginning is the first of the whole list. Without one, the whole list has to say.
  func type(_ characters: String, in groups: [ArtistGroup], isStart: Bool, at now: Date = Date()) {
    typed = isOpen(at: now) ? typed + characters : characters
    typedAt = now
    let artist = ArtistGroup.match(typed, in: groups)
    sought = artist == nil && isStart ? typed : nil
    go(to: artist)
  }

  /// The whole list is there.
  func arrived(in groups: [ArtistGroup]) {
    guard let sought else { return }
    self.sought = nil
    go(to: ArtistGroup.match(sought, in: groups))
  }

  func forget() { sought = nil }

  /// The list's offset. While a letter waits, only the user moves it.
  func scrolled(to y: CGFloat) {
    if abs(y - offset) > 1 { forget() }
    offset = y
  }

  private func go(to artist: Artist?) {
    if let artist { target = Target(artistID: artist.id, number: (target?.number ?? 0) + 1) }
  }
}

/// An artist's place in the list. Recently Played has the same artists, and type-select must not find them there.
private struct ListedArtist: Hashable {
  let id: String
}

/// A 44 pt circle, the name and two genres. A click opens the artist.
private struct ArtistRow: View {
  @Environment(Music.self) private var music
  let artist: Artist
  let open: () -> Void

  var body: some View {
    let genres = ArtistFacts.genreLine(artist.genres)
    Button(action: open) {
      HStack(spacing: 12) {
        CoverView(
          cover: artist.cover, size: ArtistsLayout.rowCircle, width: .small, isCircle: true, placeholder: "person.fill")
        VStack(alignment: .leading, spacing: 2) {
          PlayingTitle(
            title: artist.name, playing: music.playingArtistID == artist.id ? music.playingGlyph : nil, isArtist: true)
          // Without genres the name stands in the middle of the picture.
          if !genres.isEmpty {
            Text(genres).font(.system(size: 12)).foregroundStyle(Ink.secondary).lineLimit(1)
          }
        }
        Spacer(minLength: 0)
      }
      .frame(height: 56)
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .focusEffectDisabled()
    .hoverPlate(isSelected: false)
    .dragsMusic(.artist(artist.id), title: artist.name, cover: artist.cover)
    .contextMenu { ArtistMenu(artist: artist, open: open) }
    .accessibilityLabel(artist.name)
  }
}

/// The system's search field, as Music's filter in a list: `.searchable` would be a second field in the toolbar.
private struct FilterField: NSViewRepresentable {
  @Binding var text: String

  func makeNSView(context: Context) -> NSSearchField {
    let field = NSSearchField()
    field.placeholderString = "Filter"
    field.setAccessibilityLabel("Filter Artists")
    field.sendsSearchStringImmediately = true
    field.delegate = context.coordinator
    field.target = context.coordinator
    field.action = #selector(Coordinator.changed(_:))
    field.stringValue = text
    return field
  }

  func updateNSView(_ field: NSSearchField, context: Context) {
    context.coordinator.text = $text
    if field.stringValue != text { field.stringValue = text }
  }

  func makeCoordinator() -> Coordinator { Coordinator(text: $text) }

  @MainActor
  final class Coordinator: NSObject, NSSearchFieldDelegate {
    var text: Binding<String>

    init(text: Binding<String>) { self.text = text }

    @objc func changed(_ sender: NSSearchField) {
      if text.wrappedValue != sender.stringValue { text.wrappedValue = sender.stringValue }
    }

    func controlTextDidChange(_ notification: Notification) {
      if let field = notification.object as? NSSearchField { changed(field) }
    }
  }
}
