import SegnoClient

/// The core's calls around a sign-in. A test brings its own.
struct Segno: Sendable {
  var signIn: @Sendable (_ address: String, _ user: String, _ password: String) async throws -> Session
  /// False: Segno did not answer, so the token may still be valid there.
  var signOut: @Sendable (_ address: String, _ token: String) async -> Bool
  var start: @Sendable (SignedIn, _ token: String, any Listener) throws -> any SegnoCoreProtocol
  /// See `LocalNetwork.opens`.
  var networkOpens:
    @Sendable (_ address: String, _ waits: @escaping @MainActor @Sendable (LocalNetwork.Wait) -> Void) async -> Bool = {
      _, _ in false
    }
}

extension Segno {
  static func real(_ names: Names, device: ThisDevice) -> Segno {
    Segno(
      signIn: { address, user, password in
        try await SegnoClient.signIn(address: address, user: user, password: password, device: device)
      },
      signOut: { address, token in
        await SegnoClient.signOut(address: address, token: token, device: device)
      },
      start: { account, token, listener in
        let place = Account(
          address: account.address, serverId: account.serverID, userId: account.userID, folder: names.dataFolder.path,
          cache: names.cacheFolder.path)
        return try SegnoCore.start(
          account: place, token: token, device: device, silent: names.isSilent, listener: listener)
      },
      networkOpens: LocalNetwork.opens
    )
  }
}

/// What the core calls a press. `Update.pressed` says once what became of it (REQ-CON-14).
typealias PressID = UInt64

extension SegnoCoreProtocol {
  @discardableResult
  func press(_ press: Press) -> PressID { self.press(press: press) }
}
