// swift-tools-version: 6.2

import PackageDescription

// scripts/build-core puts the core and its libraries there.
let core = "\(Context.packageDirectory)/.build/core/\(Context.environment["SEGNO_APP_CORE"] ?? "debug")"

let package = Package(
  name: "SegnoApp",
  platforms: [.macOS(.v26)],
  targets: [
    // The binding of segno-client-ffi, written by scripts/build-core: the C border, and the Swift on top of it.
    .systemLibrary(name: "SegnoClientFFI"),
    .target(
      name: "SegnoClient",
      dependencies: ["SegnoClientFFI"],
      linkerSettings: [.unsafeFlags(["-L", core]), .linkedLibrary("segno_client_ffi")]
    ),
    .executableTarget(
      name: "SegnoApp",
      dependencies: ["SegnoClient"],
      linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"])]
    ),
    .testTarget(
      name: "SegnoAppTests",
      dependencies: ["SegnoApp"],
      linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", core])]
    ),
  ],
  swiftLanguageModes: [.v6]
)
