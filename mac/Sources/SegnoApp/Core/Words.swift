import Foundation
import SegnoClient

/// What the app says in words.
enum Words {
  static let keychainLocked =
    "The login keychain is locked or refused. Unlock it and open the app again, or sign in again."
  static let notAnAddress = "This is not a server address. Example: https://music.example:7440"
  static let testServersOnly = "A development build signs in to test servers only."
  static let notSegno = "There is no Segno server at this address."
  static let noAnswer =
    "No Segno server answers at this address. If the address is right, see whether macOS lets this app use the "
    + "network: System Settings > Privacy & Security > Local Network."
  /// What the sign-in waits for (REQ-MAC-12).
  static func of(wait: LocalNetwork.Wait) -> String {
    switch wait {
    // Also after a refusal.
    case .denied:
      "Allow this app to find devices on local networks, and the sign-in goes on by itself. If macOS does not ask, the "
        + "switch is in System Settings > Privacy & Security > Local Network."
    case .lookup:
      "The server has not been found yet. If macOS asks whether this app may find devices on local networks, choose Allow."
    }
  }
  /// What is to correct is the server, not the password.
  static let aboutAddress: Set = [notAnAddress, testServersOnly, notSegno, noAnswer]
  static let didNotStart = "The app could not start. The details are in its log."
  static let signedOutBySegno = "This Mac was signed out at Segno. Sign in again."

  static func notRevoked(_ account: SignedIn) -> String {
    "Segno did not answer. This Mac may still be signed in there: see the devices at \(account.host)."
  }

  static func of(signIn error: any Error) -> String {
    switch error as? SignInError {
    case .Address: notAnAddress
    case .Credentials: "The user name or password is wrong."
    case .TooManyAttempts: "Too many attempts. Try again in a few minutes."
    case .NotSegno: notSegno
    case .AppTooOld: appTooOld
    case .ServerTooOld: serverTooOld
    case .NoAnswer, nil: noAnswer
    }
  }

  private static let appTooOld = "This app is too old for your Segno server. Update this app."
  private static let serverTooOld = "Your Segno server is too old for this app. Update Segno on your server."

  /// Nil while the two fit (REQ-SES-09).
  static func of(_ versions: Versions) -> String? {
    switch versions {
    case .fit: nil
    case .appTooOld: appTooOld
    case .serverTooOld: serverTooOld
    }
  }

  /// Why the library is not there, or nil while it is or may come at once (REQ-SES-08, REQ-SES-09).
  static func unreachable(_ connection: Connection, _ versions: Versions) -> String? {
    switch connection {
    case .wrongVersion: of(versions) ?? unreachable(.serverError, versions)
    case .noAnswer: "Segno is not answering. The app keeps trying by itself."
    case .serverError: "Segno answers with an error. The app keeps trying by itself."
    case .connecting, .online, .reconnecting, .signedOut: nil
    }
  }

  static func of(_ connection: Connection) -> String {
    switch connection {
    case .connecting: "Connecting…"
    case .online: "Connected"
    case .reconnecting: "Reconnecting…"
    case .noAnswer: "Segno is not answering"
    case .serverError, .wrongVersion: "Segno answers with an error"
    case .signedOut: "Signed out"
    }
  }

  /// How much louder or quieter the song is played, and by which value.
  static func of(_ gain: Gain) -> String {
    let source =
      switch gain.source {
      case .album: "Album"
      case .song: "Song"
      case .none: "None"
      }
    let number = String(format: "%.2f", abs(gain.db))
    return "\(source) · \(gain.db < 0 ? "−" : "+")\(number) dB"
  }

  static func of(read error: any Error) -> String {
    switch error as? ReadError {
    case .Gone: "It has been removed from the library."
    case .Failed: "Segno gave an answer that the app does not understand."
    case .NoAnswer, nil: "Segno did not answer."
    }
  }

  static func of(_ heading: Heading) -> String {
    switch heading {
    case .letter(let letter): letter
    case .year(let year?): String(year)
    case .year(nil): "Undated"
    case .today: "Today"
    case .yesterday: "Yesterday"
    case .thisWeek: "This Week"
    case .earlierInMonth(let number): "Earlier in \(EnglishMonth.name(Int(number)))"
    case .month(let number): EnglishMonth.name(Int(number))
    case .unknownDate: "Unknown Date"
    }
  }

  static func of(_ notice: Notice) -> String {
    switch notice {
    case .didNotRespond(let device): "“\(device)” did not respond"
    case .couldNot(let device, "song_unavailable"): "“\(device)” could not play this song"
    case .couldNot(let device, "offline"), .couldNot(let device, "device_offline"), .couldNot(let device, "no_answer"):
      "“\(device)” is offline"
    case .couldNot(let device, _): "“\(device)” could not do that"
    case .segnoDidNotAnswer: "Segno did not answer"
    case .refused(let why): of(why)
    case .queueChanged: "The queue changed meanwhile, so nothing was done"
    case .notAdded(.noAnswer): of(read: ReadError.NoAnswer)
    case .notAdded(.gone): of(read: ReadError.Gone)
    case .notAdded(.failed): of(read: ReadError.Failed)
    case .notAdded(.empty): "There are no songs in it."
    case .nothingToPlay: "None of these songs is in the library any more"
    case .didNotStart: "The song did not start"
    case .brokeOff: "The connection broke off, so the music is paused"
    case .unplayable: "This song cannot be played"
    case .skipped(let title): "“\(title)” cannot be played, so it was skipped"
    case .noOutput: "There is no sound output, so the music is paused"
    case .disliked: "The album will not play on this DJ again"
    case .notRated: "The rating could not be saved"
    case .internal: "Something went wrong in the app. The details are in its log"
    }
  }

  /// Why nothing plays (REQ-CON-09).
  static func lost(_ device: LastPlayer, at positionMs: UInt64) -> String {
    let what = device.online ? "lost connection" : "is offline"
    return "\(name(ofDevice: device.deviceName)) \(what) · stopped at \(clock(ms: positionMs))"
  }

  static func name(ofDevice name: String) -> String { name.isEmpty ? "Another device" : name }

  private static func of(_ refusal: Refusal) -> String {
    switch refusal {
    case .emptyQueue: "There is nothing to play"
    case .endOfQueue: "This is the last song of the queue"
    case .nothingToPlay: "The DJ found nothing to play"
    case .noPlayer: "No device can play now"
    case .deviceOffline: "This device is offline"
    case .singleRelease: "There is only one album by this artist"
    case .notFound: "It is no longer in the library"
    case .queueChanged: "The queue changed meanwhile"
    case .notReady: "Segno is not ready yet"
    case .other: "Segno refused this"
    }
  }
}
