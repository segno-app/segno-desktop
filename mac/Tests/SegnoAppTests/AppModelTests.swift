import AppKit
import Foundation
import SegnoClient
import Synchronization
import Testing

@testable import SegnoApp

/// A Segno, a keychain and a core that do as they are told, and what was asked of them in its order.
private final class World: Sendable {
  struct State {
    var done: [String] = []
    var kept: [String: String] = [:]
    var ears: [any Listener] = []
    var keychainRefuses = false
    var oldTokensStay = false
    var answers = true
    var signInError: SignInError?
    /// Nil: something else than macOS is in the way.
    var networkOpensAfter: Duration?
    var signOutTakes = Duration.zero
  }

  private let state = Mutex(State())
  var done: [String] { state.withLock { $0.done } }
  var kept: [String: String] { state.withLock { $0.kept } }

  func set(_ change: @Sendable (inout State) -> Void) {
    state.withLock { change(&$0) }
  }

  private func note(_ what: String) {
    state.withLock { $0.done.append(what) }
  }

  /// What the core of the sign-in `number` says, on a thread of its own.
  func say(_ connections: Connection..., as number: Int = 0) async {
    await say(connections.map { .connection(connection: $0) }, as: number)
  }

  func say(_ updates: [Update], as number: Int = 0) async {
    let ear = state.withLock { $0.ears[number] }
    await Task.detached {
      for update in updates { ear.update(update: update) }
    }.value
  }

  var segno: Segno {
    Segno(
      signIn: { address, user, _ in
        self.note("sign in")
        if let error = self.state.withLock({ $0.signInError }) { throw error }
        return Session(
          address: address, token: "token of \(user)", serverId: "s", serverName: "Server", userId: "u-\(user)",
          userName: user, deviceId: "d")
      },
      signOut: { _, token in
        try? await Task.sleep(for: self.state.withLock { $0.signOutTakes })
        self.note("revoke \(token)")
        return self.state.withLock { $0.answers }
      },
      start: { _, token, ear in
        self.note("start with \(token)")
        self.state.withLock { $0.ears.append(ear) }
        return FakeCore { self.note($0) }
      },
      networkOpens: { _, waits in
        guard let after = self.state.withLock({ $0.networkOpensAfter }) else { return false }
        await waits(.denied)
        do { try await Task.sleep(for: after) } catch { return false }
        self.set { $0.signInError = nil }
        return true
      })
  }

  var tokens: Tokens {
    @Sendable func ask() throws {
      if state.withLock({ $0.keychainRefuses }) { throw Tokens.Failed(status: errSecAuthFailed) }
    }
    return Tokens(
      read: { account in
        try ask()
        return self.kept[account.userID]
      },
      write: { account, token in
        try ask()
        self.state.withLock { $0.kept[account.userID] = token }
      },
      keepOnly: { account in
        try ask()
        if self.state.withLock({ $0.oldTokensStay }) { throw Tokens.Failed(status: errSecInvalidOwnerEdit) }
        self.state.withLock { $0.kept = $0.kept.filter { $0.key == account?.userID } }
      })
  }
}

@MainActor
final class AppModelTests {
  private let world = World()
  private let settings: UserDefaults
  private let folder = TestFolder()
  private static let server = "http://localhost:7440"

  init() throws {
    settings = try folder.settings()
  }

  /// A start of the app. The settings and the keychain are the same each time.
  private func start() async -> AppModel {
    let model = AppModel(names: Names(bundle: nil), settings: settings, segno: world.segno, tokens: world.tokens)
    await model.begin()
    return model
  }

  private func signedIn() async throws -> AppModel {
    let model = await start()
    await model.signIn(server: Self.server, user: "alice", password: "secret-word")
    try #require(model.music != nil)
    return model
  }

  private func until(_ holds: () -> Bool) async throws { try #require(try await eventually(holds)) }

  private func asks(_ model: AppModel) -> Bool {
    if case .signIn = model.screen { true } else { false }
  }

  /// REQ-SES-01
  @Test func aLaterStartNeedsNoSignIn() async throws {
    _ = try await signedIn()
    let next = await start()
    #expect(next.music?.account.userName == "alice")
    #expect(world.done == ["sign in", "start with token of alice", "start with token of alice"])
    // Neither secret is in the settings.
    let written = "\(settings.dictionaryRepresentation()) \(String(describing: settings.signedIn))"
    #expect(written.contains("alice") && !written.contains("token of") && !written.contains("secret-word"))
  }

  /// The keys 0 to 5 rate what is in Now Playing, and are only digits while something is searched.
  @Test func theDigitsRate() async throws {
    let model = try await signedIn()
    let music = try #require(model.music)
    let menu = LibraryCommands(model: model)
    let window = NSWindow()
    model.window.found(window)
    await world.say([.connection(connection: .online), .live(live: .sample(state: .playing, holder: "d"))])
    try await until { music.isConnected && music.now?.albumID == "al2" }
    music.pages[album: "al2"].value = AlbumPage(album: .sample("al2"), songs: [])
    #expect(!menu.canRate)
    model.nowPlaying.follow(hasSong: true)
    model.nowPlaying.open()
    #expect(menu.canRate)
    model.search.fieldIsFocused = true
    #expect(!menu.canRate)
    model.search.fieldIsFocused = false
    NotificationCenter.default.post(name: NSWindow.willCloseNotification, object: window)
    #expect(!menu.canRate)
    model.window.found(window)
    #expect(menu.canRate)
    model.nowPlaying.close()
    #expect(!menu.canRate)
  }

  /// REQ-MAC-06: a sheet that nobody sees would keep the menus off.
  @Test func withoutTheWindowNothingIsSavedOrShown() async throws {
    let model = try await signedIn()
    await world.say([.connection(connection: .online), .live(live: .sample(state: .playing, holder: "d"))])
    try await until { model.music?.queue.isEmpty == false && model.music?.isConnected == true }
    let menu = QueueCommands(model: model)
    model.nowPlaying.follow(hasSong: true)
    #expect(!menu.canSave && !menu.canShowNowPlaying)
    let window = NSWindow()
    model.window.found(window)
    #expect(menu.canSave && menu.canShowNowPlaying)
    NotificationCenter.default.post(name: NSWindow.willCloseNotification, object: window)
    #expect(!menu.canSave && !menu.canShowNowPlaying)
  }

  /// REQ-MAC-12
  @Test func theSignInGoesOnOnceMacOSAllowsTheNetwork() async throws {
    world.set { ($0.signInError, $0.networkOpensAfter) = (.NoAnswer, .milliseconds(200)) }
    let model = await start()
    let signIn = Task { await model.signIn(server: Self.server, user: "alice", password: "p") }
    try await until { model.networkWait == .denied }
    #expect(model.isSigningIn && model.message == nil)
    await signIn.value
    #expect(model.music != nil && model.networkWait == nil)
    #expect(world.done == ["sign in", "sign in", "start with token of alice"])
  }

  /// REQ-MAC-12
  @Test func aSignInThatWaitsForTheNetworkCanBeCancelled() async throws {
    world.set { ($0.signInError, $0.networkOpensAfter) = (.NoAnswer, .seconds(600)) }
    let model = await start()
    let signIn = Task { await model.signIn(server: Self.server, user: "alice", password: "p") }
    try await until { model.networkWait == .denied }
    model.cancelSignIn()
    await signIn.value
    #expect(asks(model) && model.message == nil && !model.isSigningIn && model.networkWait == nil)
    #expect(world.done == ["sign in"])
  }

  /// REQ-MAC-12: a new window has a page that knows nothing of the old one's sign-in.
  @Test func closingTheWindowCancelsTheWaitForTheNetwork() async throws {
    world.set { ($0.signInError, $0.networkOpensAfter) = (.NoAnswer, .seconds(600)) }
    let model = await start()
    let window = NSWindow()
    model.window.found(window)
    let signIn = Task { await model.signIn(server: Self.server, user: "alice", password: "p") }
    try await until { model.networkWait == .denied }
    NotificationCenter.default.post(name: NSWindow.willCloseNotification, object: window)
    await signIn.value
    #expect(asks(model) && model.message == nil && !model.isSigningIn && model.networkWait == nil)
    #expect(world.done == ["sign in"])
  }

  @Test func aServerThatDoesNotAnswerIsSaid() async {
    world.set { $0.signInError = .NoAnswer }
    let model = await start()
    await model.signIn(server: Self.server, user: "alice", password: "p")
    #expect(asks(model) && model.message == Words.noAnswer)
    #expect(world.done == ["sign in"])
  }

  /// A port that nobody listens at, on this Mac, which macOS never asks about.
  @Test func anotherFaultIsNotTheNetworks() async {
    #expect(await LocalNetwork.opens(to: "http://127.0.0.1:9") { _ in Issue.record("not macOS") } == false)
  }

  /// REQ-SES-02
  @Test func withoutTheKeychainThereIsNoSignIn() async {
    world.set { $0.keychainRefuses = true }
    let model = await start()
    await model.signIn(server: Self.server, user: "alice", password: "p")
    #expect(asks(model) && model.message == Words.keychainLocked)
    #expect(world.done == ["sign in", "revoke token of alice"])
    #expect(settings.signedIn == nil)
  }

  /// REQ-SES-02: the sign-in is still there when the keychain is open again.
  @Test func aLockedKeychainAtTheStartIsSaid() async throws {
    _ = try await signedIn()
    world.set { $0.keychainRefuses = true }
    let locked = await start()
    #expect(asks(locked) && locked.message == Words.keychainLocked)
    world.set { $0.keychainRefuses = false }
    #expect(await start().music != nil)
  }

  /// REQ-SES-02: an entry of another build, which macOS does not give up.
  @Test func anOldTokenThatStaysIsNotInTheWay() async throws {
    let model = try await signedIn()
    world.set { $0.oldTokensStay = true }
    await model.signOut()
    #expect(asks(model) && model.message == nil && settings.signedIn == nil)
    await model.signIn(server: Self.server, user: "alice", password: "p")
    #expect(model.music != nil)
    #expect(await start().music != nil)
  }

  /// REQ-SES-03: the core lets go before the token goes. Without an answer the app says so.
  @Test(arguments: [true, false]) func signingOut(answers: Bool) async throws {
    let model = try await signedIn()
    world.set { $0.answers = answers }
    await model.signOut()
    #expect(world.done.suffix(2) == ["quit", "revoke token of alice"])
    #expect(world.kept.isEmpty && settings.signedIn == nil)
    #expect(asks(model))
    #expect((model.message == nil) == answers)
    #expect(answers || model.message?.contains("localhost:7440") == true)
  }

  /// REQ-SES-04
  @Test func signedOutBySegno() async throws {
    let model = try await signedIn()
    await world.say(.online, .signedOut)
    try await until { asks(model) }
    #expect(model.message == Words.signedOutBySegno)
    #expect(world.done.last == "quit")
    #expect(world.kept.isEmpty && settings.signedIn == nil)
  }

  /// REQ-SES-06, REQ-SES-08
  @Test func tryingAgainAndWakingReachTheCore() async throws {
    let music = try #require(try await signedIn().music)
    music.tryAgain()
    music.woke()
    #expect(world.done.suffix(2) == ["connect", "woke"])
  }

  /// REQ-SES-08
  @Test func onlyAnUnreachableSegnoIsAReason() {
    for connection in [Connection.noAnswer, .serverError] { #expect(Words.unreachable(connection, .fit) != nil) }
    for connection in [Connection.connecting, .online, .reconnecting] {
      #expect(Words.unreachable(connection, .appTooOld) == nil)
    }
  }

  /// The sign-in page comes filled in. A test run keeps nothing.
  @Test func whatASignInLeavesBehind() async throws {
    let model = try await signedIn()
    await model.signIn(server: Self.server, user: "bob", password: "p")
    #expect(model.music?.account.userName == "alice" && !world.done.contains("start with token of bob"))
    await model.signOut()
    #expect(settings.lastAddress == Self.server && settings.lastUser == "alice")
    await model.signIn(server: Self.server, user: "bob", password: "p", keep: false)
    #expect(model.music?.account.userName == "bob")
    #expect(world.kept.isEmpty && settings.signedIn == nil)
  }

  /// What the core of an earlier sign-in still says does not touch the present one.
  @Test func anEndedCoreIsNotHeard() async throws {
    let model = try await signedIn()
    let before = try #require(model.music)
    await model.signOut()
    await model.signIn(server: Self.server, user: "bob", password: "p")
    await world.say(.signedOut, as: 0)
    await world.say(.online, as: 1)
    try await until { model.music?.connection == .online }
    #expect(before.connection == .connecting)
    #expect(world.kept == ["u-bob": "token of bob"])
  }

  @Test func theLastOfManyUpdatesHolds() async throws {
    let model = try await signedIn()
    for _ in 0..<50 { await world.say(.online, .reconnecting, .online, .serverError) }
    await world.say(.noAnswer)
    try await until { model.music?.connection == .noAnswer }
    try await Task.sleep(for: .milliseconds(20))
    #expect(model.music?.connection == .noAnswer)
  }

  /// REQ-QLT-05: neither a new sign-in nor one that is in the settings gets as far as the network.
  @Test func aDevelopmentBuildStaysAwayFromOtherServers() async {
    let model = await start()
    await model.signIn(server: "music.example:7440", user: "alice", password: "p")
    #expect(model.message == Words.testServersOnly)

    settings.signedIn = SignedIn(
      address: "http://music.example:7440", serverID: "s", serverName: "", userID: "u", userName: "", deviceID: "")
    world.set { $0.kept["u"] = "t" }
    let next = await start()
    #expect(asks(next) && next.message == Words.testServersOnly)
    #expect(world.done.isEmpty)
  }

  @Test func aFailedSignInCanBeTriedAgain() async {
    let model = await start()
    world.set { $0.signInError = .Credentials }
    await model.signIn(server: Self.server, user: "alice", password: "wrong")
    #expect(asks(model) && !model.isSigningIn && model.message == Words.of(signIn: SignInError.Credentials))
    await model.signIn(server: "no address at all", user: "alice", password: "p")
    #expect(model.message == Words.notAnAddress)
    world.set { $0.signInError = nil }
    await model.signIn(server: " \(Self.server)\n", user: " alice ", password: "p")
    #expect(model.music?.account.userName == "alice" && model.message == nil)
  }

  /// REQ-SES-03, REQ-DSK-10: an app that is quit while it signs out still tells Segno.
  @Test func quittingWaitsForTheSignOut() async throws {
    let model = try await signedIn()
    world.set { $0.signOutTakes = .milliseconds(300) }
    let signOut = Task { await model.signOut() }
    try await until { model.music == nil }
    let lastWords = model.quit()
    await Task.detached { lastWords() }.value
    #expect(world.done.last == "revoke token of alice")
    await signOut.value
  }

  @Test func quittingEndsTheCoreAndKeepsTheSignIn() async throws {
    let model = try await signedIn()
    let lastWords = model.quit()
    await Task.detached { lastWords() }.value
    #expect(world.done.last == "quit")
    #expect(world.kept == ["u-alice": "token of alice"] && settings.signedIn != nil)
  }
}
