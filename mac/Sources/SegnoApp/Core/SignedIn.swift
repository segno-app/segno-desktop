import Foundation
import SegnoClient

/// Who is signed in where: what a sign-in gave, without its token.
struct SignedIn: Codable, Equatable, Sendable {
  let address: String
  let serverID: String
  let serverName: String
  let userID: String
  let userName: String
  /// This computer in Segno's device lists.
  let deviceID: String
  /// Each sign-in has a Keychain entry of its own: the last one may be of a build that this one cannot replace. Nil:
  /// the sign-in's entry has no name of its own.
  var entry: String?

  /// `music.example:7440`.
  var host: String { address.split(separator: "://").last.map(String.init) ?? address }
}

extension SignedIn {
  init(_ session: Session) {
    self.init(
      address: session.address, serverID: session.serverId, serverName: session.serverName, userID: session.userId,
      userName: session.userName, deviceID: session.deviceId, entry: UUID().uuidString)
  }
}

extension UserDefaults {
  /// Nil when nobody is signed in.
  var signedIn: SignedIn? {
    get { data(forKey: "signed-in").flatMap { try? JSONDecoder().decode(SignedIn.self, from: $0) } }
    set { set(newValue.flatMap { try? JSONEncoder().encode($0) }, forKey: "signed-in") }
  }

  /// What the sign-in page starts with.
  var lastAddress: String {
    get { string(forKey: "last-address") ?? "" }
    set { set(newValue, forKey: "last-address") }
  }

  var lastUser: String {
    get { string(forKey: "last-user") ?? "" }
    set { set(newValue, forKey: "last-user") }
  }
}
