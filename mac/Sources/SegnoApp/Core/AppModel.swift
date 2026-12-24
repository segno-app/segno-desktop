import Foundation
import Observation
import SegnoClient

/// Signing in and out, and which page is there (REQ-SES-01 to 04).
@MainActor @Observable
final class AppModel {
  enum Screen {
    /// Something short: the keychain at the start, or the end of a sign-in.
    case waiting
    case signIn
    case music(Music)
  }

  private(set) var screen = Screen.waiting
  /// Here and not in the page, which goes with its window.
  private var signingIn: Task<Void, Never>?
  var isSigningIn: Bool { signingIn != nil }
  /// The sign-in goes on once macOS lets the app into the local network (REQ-MAC-12).
  private(set) var networkWait: LocalNetwork.Wait?
  /// What the sign-in page has to say.
  private(set) var message: String?

  /// Where the library is. A new sign-in starts over.
  let navigation: LibraryNavigation
  let search = LibrarySearch()
  let queueColumn: QueueColumn
  let nowPlaying: NowPlaying
  let window = MainWindow()

  let names: Names
  @ObservationIgnored let settings: UserDefaults
  @ObservationIgnored private let device: ThisDevice
  @ObservationIgnored private let segno: Segno
  @ObservationIgnored private let tokens: Tokens
  /// Only here and in the keychain.
  @ObservationIgnored private var token = ""
  /// Entered while a sign-in ends, which quitting waits for.
  @ObservationIgnored private let leaving = DispatchGroup()

  /// Without `segno` and `tokens` it is the real app.
  init(names: Names, settings: UserDefaults, segno: Segno? = nil, tokens: Tokens? = nil) {
    self.names = names
    self.settings = settings
    nowPlaying = NowPlaying(settings: settings)
    navigation = LibraryNavigation(nowPlaying: nowPlaying)
    queueColumn = QueueColumn(settings: settings, nowPlaying: nowPlaying)
    device = ThisMac.device(names, settings: settings)
    self.segno = segno ?? .real(names, device: device)
    self.tokens = tokens ?? .keychain(service: names.app)
    // Nobody would see that it waits.
    window.closed = { [weak self] in self?.cancelSignIn() }
  }

  var music: Music? {
    if case .music(let music) = screen { music } else { nil }
  }

  /// With the token from the last time, or with the sign-in page.
  func begin() async {
    guard let account = settings.signedIn else { return ask(nil) }
    do {
      let token = try await Task.detached { [tokens] in try tokens.read(account) }.value
      if let token { open(account, token) } else { ask(nil) }
    } catch {
      Log.failed("reading the token", error)
      ask(Words.keychainLocked)
    }
  }

  private func ask(_ message: String?) {
    if let message { Log.note("sign-in page: \(message)") }
    self.message = message
    screen = .signIn
  }

  /// `keep` is false for a test run that leaves nothing behind.
  func signIn(server: String, user: String, password: String, keep: Bool = true) async {
    guard !isSigningIn, music == nil else { return }
    let server = server.trimmingCharacters(in: .whitespacesAndNewlines)
    let user = user.trimmingCharacters(in: .whitespacesAndNewlines)
    guard let address = plainAddress(address: server, device: device) else { return ask(Words.notAnAddress) }
    guard names.maySignIn(to: address) else { return ask(Words.testServersOnly) }
    message = nil
    let task = Task { await signIn(at: address, user, password, keep: keep) }
    signingIn = task
    await task.value
    signingIn = nil
  }

  /// Ends the wait for the local network. A sign-in that Segno has already answered goes on.
  func cancelSignIn() { signingIn?.cancel() }

  private func signIn(at address: String, _ user: String, _ password: String, keep: Bool) async {
    let session: Session
    do {
      session = try await self.session(at: address, user, password)
    } catch is CancellationError {
      return ask(nil)
    } catch {
      return ask(Words.of(signIn: error))
    }
    let account = SignedIn(session)
    if keep {
      do {
        try await Task.detached { [tokens] in try tokens.write(account, session.token) }.value
      } catch {
        Log.failed("keeping the token", error)
        // Without a place for the token there is no sign-in, so it must not stay valid either (REQ-SES-02).
        let revoked = await segno.signOut(account.address, session.token)
        return ask(revoked ? Words.keychainLocked : "\(Words.keychainLocked) \(Words.notRevoked(account))")
      }
      settings.signedIn = account
      // Only now, so that no failure costs the sign-in from before.
      await Task.detached { [tokens] in Self.forget(tokens, except: account) }.value
    }
    settings.lastAddress = account.address
    settings.lastUser = account.userName
    open(account, session.token)
  }

  private func session(at address: String, _ user: String, _ password: String) async throws -> Session {
    do {
      return try await segno.signIn(address, user, password)
    } catch SignInError.NoAnswer {
      defer { networkWait = nil }
      let opens = await segno.networkOpens(address) { [weak self] wait in
        Log.note("the sign-in waits for the local network: \(wait)")
        self?.networkWait = wait
      }
      try Task.checkCancellation()
      guard opens else { throw SignInError.NoAnswer }
    }
    return try await segno.signIn(address, user, password)
  }

  private func open(_ account: SignedIn, _ token: String) {
    guard names.maySignIn(to: account.address) else { return ask(Words.testServersOnly) }
    do {
      let music = try Music(account: account) { [segno] listener in
        try segno.start(account, token, listener)
      } signedOut: { [weak self] music in
        self?.signedOut(music)
      }
      self.token = token
      message = nil
      navigation.startOver()
      queueColumn.saves = nil
      search.startOver()
      screen = .music(music)
    } catch {
      Log.failed("starting the core", error)
      ask(Words.didNotStart)
    }
  }

  /// This computer lets go of the music, Segno revokes the token, and the sign-in page comes (REQ-SES-03).
  func signOut() async {
    guard let music else { return }
    let revoked = await leave(music, revoking: true)
    ask(revoked ? nil : Words.notRevoked(music.account))
  }

  /// Segno does not know the token any more (REQ-SES-04).
  private func signedOut(_ music: Music) {
    Task {
      // The user may have signed out meanwhile.
      guard music === self.music else { return }
      _ = await leave(music, revoking: false)
      ask(Words.signedOutBySegno)
    }
  }

  /// One that stays behind is in nobody's way.
  nonisolated private static func forget(_ tokens: Tokens, except account: SignedIn?) {
    do { try tokens.keepOnly(account) } catch { Log.failed("deleting old tokens", error) }
  }

  private func leave(_ music: Music, revoking: Bool) async -> Bool {
    let (account, token, end) = (music.account, token, music.end())
    self.token = ""
    screen = .waiting
    settings.signedIn = nil
    leaving.enter()
    return await Task.detached { [segno, tokens, leaving] in
      defer { leaving.leave() }
      Self.forget(tokens, except: nil)
      end()
      return revoking ? await segno.signOut(account.address, token) : true
    }.value
  }

  /// What the app still has to do before it ends. It blocks, for two seconds at most (REQ-DSK-10).
  func quit() -> @Sendable () -> Void {
    let end = music?.end()
    return { [leaving] in
      end?()
      if leaving.wait(timeout: .now() + 2) == .timedOut { Log.note("the sign-out was not over in time") }
    }
  }
}
