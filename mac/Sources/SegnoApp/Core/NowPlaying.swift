import AppKit
import Observation
import SwiftUI

/// Now Playing over the pages (REQ-QUE-11): whether it is shown, what closes it, and when it opens by
/// itself. It fades in and out and does nothing in between, so Reduce Motion has nothing to take away.
@MainActor @Observable
final class NowPlaying {
  static let fadeSeconds = 0.34
  static let opensItselfKey = "automatically-show-now-playing"

  private(set) var isShown = false
  /// From the start of its opening to the end of its fading out. The page beneath keeps its width meanwhile, though the
  /// queue column steps aside.
  private(set) var coversPage = false
  /// The volume in its toolbar.
  var showsVolume = false
  /// View > Automatically Show Now Playing.
  var opensItself: Bool {
    didSet {
      settings.set(opensItself, forKey: Self.opensItselfKey)
      wait()
    }
  }
  private(set) var hasSong = false

  /// Its list is there, not only the player.
  @ObservationIgnored var showsList = false
  /// Clears the selection in its list. False when there was none.
  @ObservationIgnored var clearSelection: () -> Bool = { false }
  @ObservationIgnored weak var window: NSWindow?
  @ObservationIgnored var menuIsOpen = false

  @ObservationIgnored private let settings: UserDefaults
  /// Without a click, a key or a scroll in the window.
  @ObservationIgnored private let inFront: Duration
  /// At most, while another app is in front.
  @ObservationIgnored private let behind: Duration
  @ObservationIgnored private var plays = false
  @ObservationIgnored private var isActive = true
  @ObservationIgnored private var due: ContinuousClock.Instant?
  @ObservationIgnored private var waiting: Task<Void, Never>?
  /// Only the last fade may end `coversPage`.
  @ObservationIgnored private var fades = 0

  init(settings: UserDefaults, inFront: Duration = .seconds(60), behind: Duration = .seconds(15)) {
    self.settings = settings
    (self.inFront, self.behind) = (inFront, behind)
    opensItself = settings.object(forKey: Self.opensItselfKey) as? Bool ?? true
  }

  // MARK: What it goes by

  func follow(hasSong: Bool) {
    if hasSong != self.hasSong { self.hasSong = hasSong }
    if !hasSong { close() }
    wait()
  }

  func follow(plays: Bool) {
    self.plays = plays
    wait()
  }

  func follow(isActive: Bool) {
    guard isActive != self.isActive else { return }
    self.isActive = isActive
    wait(until: isActive ? nil : min(due ?? .now + behind, .now + behind), again: true)
  }

  /// A click, a key or a scroll.
  func touched() { wait(again: true) }

  /// The window has no pages any more.
  func leave() {
    follow(plays: false)
    follow(hasSong: false)
  }

  // MARK: Opening and closing

  func toggle() {
    if isShown { close() } else { open() }
  }

  func open() {
    guard !isShown, hasSong else { return }
    stopWaiting()
    // Neither the search field nor a list beneath it keeps the keyboard.
    if let window { window.makeFirstResponder(window.initialFirstResponder) }
    fade(in: true)
  }

  func close() {
    guard isShown else { return }
    if showsVolume { showsVolume = false }
    fade(in: false)
    wait(again: true)
  }

  /// After a step of the library beneath it. In the same turn as the step, the pages would arrive only after the fade.
  func closeAfterStep() {
    guard isShown else { return }
    Task { close() }
  }

  /// Esc: what is open within it goes first.
  func escape() {
    if showsVolume {
      withAnimation(.volume) { showsVolume = false }
    } else if !clearSelection() {
      close()
    }
  }

  private func fade(in isShown: Bool) {
    fades += 1
    let fade = fades
    withAnimation(.easeInOut(duration: Self.fadeSeconds)) {
      if isShown { coversPage = true }
      self.isShown = isShown
    } completion: { [weak self] in
      guard let self, fade == fades, !self.isShown else { return }
      coversPage = false
    }
  }

  // MARK: Opening by itself

  private var mayOpenItself: Bool { opensItself && hasSong && plays && !isShown }

  /// Never over something that the user has open, nor where nobody sees it.
  private var isCovered: Bool {
    guard let window else { return true }
    return window.isMiniaturized || menuIsOpen || window.attachedSheet != nil || window.hasPopover
  }

  /// Starts to wait, unless it waits already. `again`: from now. One task waits, however often the end is put off, because
  /// each step of a scroll does that.
  private func wait(until end: ContinuousClock.Instant? = nil, again: Bool = false) {
    guard mayOpenItself else { return stopWaiting() }
    guard again || due == nil else { return }
    let end = end ?? .now + (isActive ? inFront : behind)
    let isEarlier = due.map { end < $0 } ?? true
    due = end
    guard isEarlier || waiting == nil else { return }
    waiting?.cancel()
    waiting = Task { [weak self] in
      while let due = self?.due, due > .now {
        do { try await Task.sleep(until: due, clock: .continuous) } catch { return }
      }
      guard let self, !Task.isCancelled else { return }
      (waiting, due) = (nil, nil)
      if isCovered { wait() } else { open() }
    }
  }

  private func stopWaiting() {
    waiting?.cancel()
    (waiting, due) = (nil, nil)
  }
}

extension Animation {
  /// The volume unfolds.
  static let volume = spring(duration: 0.28, bounce: 0)
}
