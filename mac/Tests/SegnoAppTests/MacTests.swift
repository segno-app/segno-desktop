import Foundation
import Testing

@testable import SegnoApp

/// REQ-QLT-05, REQ-MAC-02
struct NamesTests {
  @Test(arguments: [
    ("http://test-one:7440", true),
    ("https://test-two.example/music", true),
    ("http://192.0.2.40:7440", true),
    ("http://[::1]:4999", true),
    ("http://music:7440", false),
    ("http://test-one@music:7440", false),
    ("https://test-one.example.com", false),
    ("http://music/test-one", false),
    ("test-one", false),
  ])
  func aDevelopmentBuildSignsInToTestServersOnly(address: String, may: Bool) {
    let named = ["SEGNO_APP_TEST_SERVERS": "test-one, test-two.example,192.0.2.40"]
    #expect(Names(bundle: "Segno Dev", environment: named).maySignIn(to: address) == may)
    #expect(Names(bundle: "Segno").maySignIn(to: address))
  }

  @Test func withoutNamedServersOnlyThisComputerIsOne() {
    let names = Names(bundle: "Segno Dev", environment: [:])
    #expect(names.maySignIn(to: "http://localhost:7440") && !names.maySignIn(to: "http://test-one:7440"))
  }

  @Test func onlyTheReleasedNameMakesARelease() {
    for name in [nil, "", "Another", "segno", "Segno Dev", "xctest"] {
      #expect(Names(bundle: name).isDevelopment)
    }
    #expect(!Names(bundle: "Segno").isDevelopment)
  }

  /// REQ-MAC-02
  @Test func aDevelopmentBuildSharesNothing() {
    let (released, development) = (Names(bundle: "Segno"), Names(bundle: nil))
    for names in [released, development] {
      let folders = [names.dataFolder, names.cacheFolder, names.logFolder].map(\.lastPathComponent)
      #expect(folders.allSatisfy { $0 == names.app })
    }
    #expect(released.app == "Segno" && released.short == "segno-macos")
    #expect(development.app == "Segno Dev" && development.short == "segno-macos-dev")
  }

  /// REQ-SES-05: what Segno is told.
  @Test func segnoIsToldWhatThisIs() throws {
    let folder = TestFolder()
    let device = ThisMac.device(Names(bundle: "Segno"), settings: try folder.settings())
    #expect(device.platform == "macos" && device.app == "segno-macos" && device.appName == "Segno for Mac")
    #expect(device.model?.contains(",") == true && !device.name.isEmpty && !device.name.hasSuffix(")"))
    #expect(!device.appVersion.isEmpty && UUID(uuidString: device.installId) != nil)
  }

  @Test func theInstallIDIsMadeOnce() throws {
    let folder = TestFolder()
    let settings = try folder.settings()
    let made = ThisMac.installID(in: settings)
    #expect(UUID(uuidString: made) != nil)
    #expect(ThisMac.installID(in: settings) == made)
  }
}

/// REQ-SES-06
struct NetworkChangeTests {
  @Test(arguments: [
    [("wifi", false), ("wifi", false), (nil, false), (nil, false), ("wifi", true), ("cable", true), ("cable", false)],
    [(nil, false), ("wifi", true)],
  ])
  func onlyAReturnOrAnotherNetworkCounts(steps: [(String?, Bool)]) {
    var change = NetworkChange()
    let told = steps.map { change.isReturn($0.0) }
    #expect(told == steps.map(\.1))
  }
}

/// REQ-DSK-02
struct SingleInstanceTests {
  private let folder = TestFolder()
  private var place: URL { folder.url.appending(path: "running") }

  /// Nil when another one runs or does not end.
  private func take(longest: TimeInterval = 0) throws -> SingleInstance? {
    if case .none(let instance) = try SingleInstance.take(place, longest: longest) { instance } else { nil }
  }

  @Test func theSecondFindsTheFirst() throws {
    let first = try #require(try take())
    #expect(!first.lastRunBroke)
    guard case .running(let process) = try SingleInstance.take(place, longest: 0) else {
      Issue.record("the first one is not found")
      return
    }
    #expect(process == getpid())
    withExtendedLifetime(first) {}
  }

  @Test func aStartWhileTheOtherQuitsWaitsForItsEnd() async throws {
    var first = try take()
    try #require(first != nil)
    first?.ends()
    guard case .stuck = try SingleInstance.take(place, longest: 0.1) else {
      Issue.record("it did not wait")
      return
    }
    let waiting = Task.detached { [place] in
      if case .none(let second) = try SingleInstance.take(place, longest: 5) { second.lastRunBroke } else { true }
    }
    try await Task.sleep(for: .milliseconds(150))
    first = nil
    #expect(try await !waiting.value)
  }

  @Test func aRunThatBrokeOffIsNoticed() throws {
    _ = try #require(try take())
    let next = try #require(try take())
    #expect(next.lastRunBroke)
  }
}

/// REQ-SES-02, with entries of the test's own.
struct KeychainTests {
  @Test func aTokenIsKeptReplacedAndForgotten() throws {
    Tokens.neverAsk()
    let tokens = Tokens.keychain(service: "Segno tests \(getpid())")
    func account(_ server: String, entry: String? = nil) -> SignedIn {
      SignedIn(
        address: "a", serverID: server, serverName: "Server", userID: "u", userName: "alice", deviceID: "d",
        entry: entry)
    }
    let (here, again, elsewhere) = (account("s1"), account("s1", entry: "2"), account("s2"))
    defer { try? tokens.keepOnly(nil) }
    #expect(try tokens.read(here) == nil)
    try tokens.write(here, "first")
    try tokens.write(again, "second ü")
    // The last one is there until the new one is known to be kept.
    #expect(try tokens.read(here) == "first")
    #expect(try tokens.read(again) == "second ü")
    #expect(try tokens.read(elsewhere) == nil)
    try tokens.keepOnly(again)
    #expect(try tokens.read(here) == nil && tokens.read(again) == "second ü")
    try tokens.keepOnly(nil)
    #expect(try tokens.read(again) == nil)
    try tokens.keepOnly(nil)
  }
}
