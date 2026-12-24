import Foundation
import Security

/// Where the device token is kept between two starts. A call may wait for the user, so never on the main thread.
struct Tokens: Sendable {
  /// Nil when there is none.
  var read: @Sendable (SignedIn) throws -> String?
  var write: @Sendable (SignedIn, String) throws -> Void
  /// Deletes every other token of this app, and with nil all of them.
  var keepOnly: @Sendable (SignedIn?) throws -> Void
}

extension Tokens {
  /// The keychain is locked or missing, or refused.
  struct Failed: Error, CustomStringConvertible {
    let status: OSStatus

    var description: String {
      "\(SecCopyErrorMessageString(status, nil) as String? ?? "keychain error") (\(status))"
    }
  }

  /// The login keychain (REQ-SES-02; why not the data protection keychain: architecture §14).
  static func keychain(service: String) -> Tokens {
    @Sendable func ask(_ more: [CFString: Any]) -> CFDictionary {
      more.merging([kSecClass: kSecClassGenericPassword, kSecAttrService: service]) { $1 } as CFDictionary
    }
    @Sendable func name(_ account: SignedIn) -> String {
      // A token never goes to another server or user.
      ["\(account.userID)@\(account.serverID)", account.entry].compactMap(\.self).joined(separator: " ")
    }
    @Sendable func check(_ status: OSStatus, orNone: Bool = false) throws {
      guard status == errSecSuccess || orNone && status == errSecItemNotFound else { throw Failed(status: status) }
    }
    return Tokens(
      read: { account in
        var found: CFTypeRef?
        let wanted = ask([kSecAttrAccount: name(account), kSecReturnData: true])
        try check(SecItemCopyMatching(wanted, &found), orNone: true)
        return (found as? Data).map { String(decoding: $0, as: UTF8.self) }
      },
      write: { account, token in
        let label = "\(service): \(account.userName) at \(account.serverName)"
        let new = ask([kSecAttrAccount: name(account), kSecAttrLabel: label, kSecValueData: Data(token.utf8)])
        try check(SecItemAdd(new, nil))
      },
      keepOnly: { account in
        var found: CFTypeRef?
        let all = ask([kSecMatchLimit: kSecMatchLimitAll, kSecReturnAttributes: true, kSecReturnRef: true])
        try check(SecItemCopyMatching(all, &found), orNone: true)
        var failed = errSecSuccess
        for entry in found as? [[CFString: Any]] ?? [] {
          guard entry[kSecAttrAccount] as? String != account.map(name), let item = entry[kSecValueRef] else { continue }
          // Not `SecItemDelete`, which refuses an entry that another build made (-25244).
          let status = SecKeychainItemDelete(item as! SecKeychainItem)
          if status != errSecSuccess { failed = status }
        }
        try check(failed)
      }
    )
  }

  /// From now on this process gets an error where macOS would ask the user about the keychain.
  static func neverAsk() {
    SecKeychainSetUserInteractionAllowed(false)
  }
}
