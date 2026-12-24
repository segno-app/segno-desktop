import Foundation
import IOKit.ps
import SegnoClient
import SystemConfiguration

/// This computer and app as Segno sees them (§7.9.17; REQ-SES-05).
enum ThisMac {
  static let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"

  /// Segno goes by the same: a Mac with a battery is a laptop.
  static let kind: Kind = hasBattery() ? .laptop : .desktop

  static func device(_ names: Names, settings: UserDefaults) -> ThisDevice {
    let model = hardwareModel()
    return ThisDevice(
      installId: installID(in: settings),
      // The name the user gave the computer in System Settings.
      name: (SCDynamicStoreCopyComputerName(nil, nil) as String? ?? model ?? "Mac") + names.deviceSuffix,
      platform: "macos",
      model: model,
      app: names.short,
      appName: names.app.replacing("Segno", with: "Segno for Mac"),
      appVersion: version,
      laptop: kind == .laptop
    )
  }

  /// Made once and kept.
  static func installID(in settings: UserDefaults) -> String {
    let key = "install-id"
    if let kept = settings.string(forKey: key), UUID(uuidString: kept) != nil { return kept }
    let made = UUID().uuidString.lowercased()
    settings.set(made, forKey: key)
    return made
  }

  /// `Mac16,7`.
  private static func hardwareModel() -> String? {
    var size = 0
    guard sysctlbyname("hw.model", nil, &size, nil, 0) == 0 else { return nil }
    var text = [UInt8](repeating: 0, count: size)
    guard sysctlbyname("hw.model", &text, &size, nil, 0) == 0 else { return nil }
    return String(decoding: text.prefix { $0 != 0 }, as: UTF8.self)
  }

  private static func hasBattery() -> Bool {
    guard let all = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
      let sources = IOPSCopyPowerSourcesList(all)?.takeRetainedValue() as? [CFTypeRef]
    else { return false }
    return sources.contains { source in
      let facts = IOPSGetPowerSourceDescription(all, source)?.takeUnretainedValue() as? [String: Any]
      // Not the battery of a power supply beside a desktop Mac.
      return facts?[kIOPSTypeKey] as? String == kIOPSInternalBatteryType
    }
  }
}
