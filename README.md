# Segno desktop

Desktop apps for [Segno](docs/api-v1.md), a self-hosted music server. They browse the albums, artists and playlists on
your server, play them without gaps, and share one live queue with every other device that is signed in: music that plays
on one can be paused, skipped or taken over from any other.

Each app is native to its system. What they have in common, everything about Segno and playback, is one core in Rust.

| Part | What it is |
|---|---|
| `linux/` | Segno for Linux: GTK 4 and libadwaita, in Rust |
| `windows/` | Segno for Windows: WinUI 3, in C# |
| `mac/` | Segno for Mac: SwiftUI, in Swift |
| `segno-client/` | The core: everything about Segno and playback, without any user interface |
| `segno-player-mpv/` | The player: libmpv behind the core's `Player` trait |
| `segno-client-ffi/` | Both as one library for C# and Swift |

## Install

**There is no release yet.** Until the first one you can only build the apps yourself. The Segno server will get a public
repository of its own, which follows later; you need such a server and an account on it.

Each release will have these files, on the [Releases](../../releases) page:

| System | File |
|---|---|
| Ubuntu 26.04, Intel or AMD | `segno-linux-<version>-x64.deb`. Install it with `sudo apt install ./segno-linux-<version>-x64.deb`, in the folder it is in |
| Ubuntu 26.04, ARM | `segno-linux-<version>-arm64.deb`. Install it with `sudo apt install ./segno-linux-<version>-arm64.deb`, in the folder it is in |
| Windows 10 22H2 or later, Intel or AMD | `segno-windows-<version>-x64-setup.exe`, or the zip, which needs no installation |
| Windows 10 22H2 or later, ARM | `segno-windows-<version>-arm64-setup.exe`, or the zip, which needs no installation |
| macOS 26 or later, Apple silicon | `segno-macos-<version>-arm64.zip`. Open it and move Segno into the Applications folder |

Neither Microsoft nor Apple knows who made these files, so both systems warn you once:

- **Windows** may show "Windows protected your PC". Choose **More info**, then **Run anyway**.
- **macOS** refuses to open Segno the first time. Close that message, open **System Settings > Privacy & Security**, scroll
  down to the line about Segno and choose **Open Anyway**. macOS asks once more and wants your password; after that, Segno
  opens like any other app. After an update it can ask again.

A release also has the source code of the playback libraries that the Windows and Mac apps bring along, and
`SHA256SUMS`, the checksums of all files.

## Build

The rest of this page is for building the apps yourself. Every app also makes a **development build**, with a name,
settings and a sign-in of its own, so that it can live beside an installed one. It signs in to test servers only (see
"Development builds").

**Without a Segno server** you can still build everything, run all the checks, and start the apps as far as the sign-in page.
The checks bring a small server of their own. Only the tests called `check-live` need a real one.

Get the source first; the commands below run in its folder. It needs `git`, and rustup's own command on its page needs
`curl` (on Ubuntu `sudo apt install git curl`):

```bash
git clone https://github.com/segno-app/segno-desktop.git
cd segno-desktop
```

Leave about 10 GB of room for what a build makes. [rustup](https://rustup.rs) is needed everywhere. It installs the pinned Rust version by itself. Open a new terminal after
installing it, or the commands do not find Rust.

### Segno for Linux

For Ubuntu 26.04, or anything with GTK 4.20 and libadwaita 1.9, on x86-64 or ARM64. Build it on the kind of computer it is for.

```bash
sudo apt install build-essential blueprint-compiler libadwaita-1-dev libglib2.0-dev-bin libgtk-4-dev libmpv-dev libpulse-dev
```

| Command | Does |
|---|---|
| `scripts/install` | Builds the app and installs it for the current user. It names the packages that are missing. `scripts/install --remove` removes it again |
| `scripts/package` | Builds a package for other computers with Ubuntu 26.04, in `target/package/`. `sudo apt install ./segno-linux-<version>-<x64 or arm64>.deb` installs or updates it |
| `cargo run -p segno-desktop` | Builds and starts the development build |
| `scripts/check` | Everything a commit must pass: format, lints, tests, the rules for the core, a check for Windows. Needs `ffmpeg` and `mingw-w64` too |

An app from `scripts/install` hides one from the package: remove that one first. Settings and the sign-in stay in every
case.

### Segno for Windows

Runs on Windows 10 22H2 or later, x64 or ARM64. To build it, on the kind of computer it is for:

1. The [.NET 10 SDK](https://dotnet.microsoft.com/download), Git, and the C++ build tools, which Rust needs: the workload "Desktop
   development with C++" of the [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/).
   On ARM64 also their optional part "C++ Clang tools for Windows", which compiles one of the crates.
2. `cargo install uniffi-bindgen-cs --git https://github.com/NordSecurity/uniffi-bindgen-cs --rev b9c7a749336545753068aff0e454cefe392ae22d --locked`,
   which writes the C# binding of the core. That is its v0.12.1+v0.32.2.
3. [MSYS2](https://www.msys2.org), for libmpv only. In its UCRT64 shell (on ARM64 the CLANGARM64 shell, with
   `mingw-w64-clang-aarch64` in place of `mingw-w64-ucrt-x86_64`):

   ```bash
   p=mingw-w64-ucrt-x86_64
   pacman -S --needed git make patch tar xz bzip2 unzip diffutils $p-toolchain $p-meson $p-ninja $p-nasm $p-pkgconf \
     $p-python $p-python-jinja $p-freetype $p-harfbuzz $p-fribidi $p-libunibreak $p-zlib $p-bzip2 $p-libiconv $p-vulkan-headers
   ```

   When it cannot find a package or a file, bring MSYS2 up to date first: `pacman -Syu`, twice. Then go to this repository in the same
   shell (`C:\code` is `/c/code` there) and run once: `windows/scripts/build-libmpv.sh`. It takes about 20 minutes.
4. For the installer, [Inno Setup 6](https://jrsoftware.org/isinfo.php).
5. For the checks, any [FFmpeg](https://ffmpeg.org/download.html#build-windows) whose `ffmpeg.exe` is on the `PATH`.

In PowerShell. If it refuses to run scripts, allow them for this window: `Set-ExecutionPolicy -Scope Process Bypass`.

| Command | Does |
|---|---|
| `windows\scripts\build-release.ps1` | Builds an installer and a zip in `windows\.build\release\`. The installer needs no administrator rights and brings everything along; Settings > Apps removes the app again. `-NoInstaller` makes the zip only |
| `windows\scripts\build-core.ps1` | Builds the core and its C# binding, for the development build. After every change to the core |
| `dotnet build windows\Segno -p:Platform=x64`, or `arm64` | The development build. After `build-libmpv.sh` and `build-core.ps1`: without libmpv it builds, but cannot start |
| `windows\Segno\bin\x64\Debug\net10.0-windows10.0.26100.0\win-x64\Segno.exe` | Starts it. On ARM64 with `arm64` and `win-arm64` in the path |
| `windows\scripts\check-windows.ps1` | Everything a commit must pass there. Needs `ffmpeg` on the `PATH` |

### Segno for Mac

Runs on macOS 26 or later on Apple silicon. To build it:

1. Xcode 26. Open it once, so that it sets itself up; `xcodebuild -version` has to answer.
2. With [Homebrew](https://brew.sh): `brew install meson ninja pkgconf libunibreak harfbuzz fribidi freetype libpng graphite2 vulkan-headers jq`, and `ffmpeg` for the checks.

That is enough. The app is then signed ad hoc, and that signature changes with every build, so macOS asks for the local
network again after each one. If you build often, sign with a certificate of your own: in Keychain Access, Certificate
Assistant > Create a Certificate, Identity Type "Self-Signed Root", Certificate Type "Code Signing".
`security find-identity -v -p codesigning` has to list it; if it does not, open the certificate and trust it for code
signing. Then tell your clone its name, once: `git config segno.signingIdentity "<name>"`. The variable
`SEGNO_SIGNING_IDENTITY` does the same for one build, and `-` there means ad hoc.

| Command | Does |
|---|---|
| `mac/scripts/build-app release` | Builds `mac/.build/Segno.app`. The first build makes libmpv and takes a few minutes. Warnings about deprecated functions are normal; its last line is the path of the app |
| `mac/scripts/package` | The same, packed as a zip for other Macs in `mac/.build/release/` |
| `mac/scripts/build-app` | The development build. `open "mac/.build/Segno Dev.app"` starts it |
| `mac/scripts/check` | Everything a commit must pass there. Run it while you are signed in to the Mac's desktop, not over ssh: some tests need windows, the clipboard and the keychain |

An app you built runs on your own Mac. On another one macOS has to be told to open it, as under "Install".

### Development builds

A development build signs in only to a server on the same computer, and to the hosts in `SEGNO_APP_TEST_SERVERS`, with commas
between them. This keeps it out of the queue of a server that is in daily use, unless that server runs on the computer
you develop on: `localhost` is always allowed, so use a second Segno with an account of its own there. These settings
are read from the environment, by development builds only:

| Setting | Does |
|---|---|
| `SEGNO_APP_TEST_SERVERS` | The hosts it may sign in to, such as `music-test,192.0.2.7` |
| `SEGNO_APP_SILENT=1` | No sound; on the Mac also no window in sight |
| `SEGNO_APP_SIGN_IN` | Signs in at the start, for this run only. On the Mac it is `user@address`, with the password in the file `SEGNO_APP_PASSWORD_FILE`; on Linux and Windows `user:password@address` |
| `SEGNO_APP_KEEP=1` | Keeps that sign-in |
| `SEGNO_APP_PICTURES` | Windows and Mac. A folder that exists already: an empty `name.want` in it becomes a picture of the window, `name.png`. On the Mac the file may hold steps that come first, which `mac/Sources/SegnoApp/Mac/TestPictures.swift` lists |

**Pictures on Linux.** A development build that runs writes a picture of its window with

```bash
gdbus call --session --dest io.github.segno_app.Segno.Devel --object-path /io/github/segno_app/Segno/Devel \
  --method org.gtk.Actions.Activate test-screenshot '[<"/home/you/page.png">]' {}
```

`linux/src/driving.rs` lists what else it can be told in this way. Without a screen, start it with
`xvfb-run dbus-run-session cargo run -p segno-desktop` (packages `xvfb` and `xauth`), and call `gdbus` in the same session.

**The log** of a development build: on Linux it is what the app prints in the terminal, with `SEGNO_APP_LOG=debug` for more; on
Windows `%LOCALAPPDATA%\Segno-development\logs\segno.log`; on the Mac `~/Library/Logs/Segno Dev/segno.log`.

**What it keeps.** All development builds of an account on a computer share their settings, their sign-in and what they have saved, whatever
clone they come from, and only one of them runs at a time: a second one brings the first to the front, or says that
it runs already from another folder. To begin afresh, sign out in the
app, quit it and delete its folders:

| System | Folders |
|---|---|
| Linux | `~/.config/segno-desktop-devel`, `~/.local/share/segno-desktop-devel`, `~/.cache/segno-desktop-devel` |
| Windows | `%LOCALAPPDATA%\Segno-development`. The app also puts itself into the Start menu, as "Segno (Development)" |
| Mac | `~/Library/Application Support/Segno Dev`, `~/Library/Caches/Segno Dev`. Its settings: `defaults delete io.github.segno-app.Segno-Dev` |

**Tests against a real Segno.** `scripts/check-live`, `windows\scripts\check-live.ps1` and `mac/scripts/check-live` sign in to
a test server and play there, without sound. They change the account's queues and plays, so give them an account of its own.
All three take `SEGNO_APP_TEST_SERVERS`, `SEGNO_APP_SIGN_IN` as `user@address`, and `SEGNO_APP_PASSWORD_FILE`; each says at its top
what else it needs. The ones on Windows and the Mac run after the checks there.

## Taking part

Issues and pull requests are welcome. [AGENTS.md](AGENTS.md) has the rules and says when a change is ready. Please report security problems in private,
as [SECURITY.md](SECURITY.md) says.

## Documents

| Document | What it holds |
|---|---|
| [docs/requirements.md](docs/requirements.md) | What the core and the apps must do, numbered and testable |
| [docs/architecture.md](docs/architecture.md) | How the core and the apps are built, and why |
| [docs/design-guide.md](docs/design-guide.md) | The look and words all apps share, and where they differ and why |
| [docs/api-v1.md](docs/api-v1.md) | Segno's API, copied byte for byte from the Segno server. Never edited here |
| [CHANGELOG.md](CHANGELOG.md) | What is new in each version |
| [SECURITY.md](SECURITY.md) | How to report a security problem |
| [AGENTS.md](AGENTS.md) | The rules for work on this repository, for people and agents |

## Licence

Copyright 2026 The Segno Authors, under the [Apache License 2.0](LICENSE).

The apps play with [mpv](https://mpv.io) and [FFmpeg](https://ffmpeg.org). The Windows and Mac apps bring their own LGPL
builds of both, with the changes in `patches/`; Segno for Linux uses the system's. The files in `patches/` change mpv and
FFmpeg, so they are not under the Apache License but under the licence of those projects, the LGPL 2.1 or later. Every
package has the licences of everything in it. `scripts/library-sources` collects the source code of these
libraries for a build, to be offered beside it.
