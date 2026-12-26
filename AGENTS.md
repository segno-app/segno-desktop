# Segno desktop: instructions for agents

`CLAUDE.md` points here. This repository holds the shared Rust core `segno-client`, Segno for Linux, Segno for
Windows and Segno for Mac. They are clients of Segno, a self-hosted music server. The rules are the same for
every part, and for people too. `README.md` says how to build and check each part.

If there is an `AGENTS.local.md`, read it as well: it holds what applies to your machine and test server only. Git ignores
it, so a new clone and a new worktree do not have it yet: put it there before you start.

## Start here

1. `README.md`, "Build": the tools for your system and the commands that build, start and check its app. No Segno server is
   needed for that.
2. Run the check of your system once before you change anything: `scripts/check`, `windows\scripts\check-windows.ps1` or
   `mac/scripts/check`. It ends with "all checks passed". The first run
   compiles for several minutes, and needs `ffmpeg` and, on Windows, the project's own libmpv: `README.md` says how to get both.
3. `docs/requirements.md` says what the apps must do, `docs/architecture.md` how the core does it and why, and
   `docs/design-guide.md` how it looks. Segno's contract ("Rules") is what the server does.
4. What all apps share is in `segno-client/` (state, queue, network) and `segno-player-mpv/` (sound). Each app is in a folder of its
   own. A change of the core's interface also goes through `segno-client-ffi/` to Windows and the Mac.

## Rules

- **The core has no UI.** `segno-client` knows nothing of GTK, WinUI or any desktop. Only plain data goes in and
  out. What both apps would otherwise write twice belongs in it; how something looks belongs in the app.
- **One look.** `docs/design-guide.md` holds the look and words all apps share, and every allowed difference with its reason. Read
  it before changing a view, a mark or a word. Search for a word in `linux/`, `windows/` and `mac/` first: it changes in all of
  them, or the guide's section 10 gets the difference with its reason.
- **Native first.** Use the platform's own components. One of our own needs a one-line reason (REQ-P-01).
- **Requirements first.** Work names the requirement it meets (`docs/requirements.md`). Behaviour that no requirement
  covers is a question for the maintainer. A word or a measure needs no requirement: the design guide decides it.
- **The contract** is [Segno's `api-v1.md`](https://github.com/segno-app/segno/blob/v0.43.0/docs/api/api-v1.md)
  at the tag in this link. No copy is kept here. An update of the
  link comes with what changes for the apps, and `README.md` has the same link. A gap in the contract is a question for the maintainer, never a workaround.
- **Segno owns the state and the derived data.** The app shows Segno's live state, sends commands, and plays only with a
  lease Segno granted.
- **Test servers.** Test against a Segno of your own that holds nothing you would miss, never against one that is in
  daily use. A development build signs in only to this computer and to the hosts in `SEGNO_APP_TEST_SERVERS`.
- **Silent tests.** Automated tests play to a null output.
- **Tests.** Everything that `scripts/check` and its like on Windows and the Mac check must pass. A fixed fault in playback
  or the live queue gets a test in the core's machine first, seen to fail without the change.
- **Logging.** Through `tracing` in Rust and `Log` in C# and Swift, which end up in one file. Never with print calls, in tests
  neither; the checks refuse them. A script whose output is its result may print.
- **Secrets.** Never print, log or commit a device token or password.
- **Documents** say how things work now, without dates or history. A change of behaviour changes its document in the same
  commit. Comments and test names cite requirements (REQ) and sections of the contract (§), not people or reviews. A doc
  over about 60 KB is trimmed or split before more is added; normative reference specs (`docs/architecture.md`,
  `docs/design-guide.md`) are exempt so they stay searchable in one place.
- **Private things stay out**: no names of your hosts, servers, accounts or people in code, tests or documents.

## When a change is ready

1. The check of your system passes. A change of the core or of a shared word touches the other apps too: change them as well, and say in
   the pull request which of the checks you could not run. GitHub runs them for all three systems; for a first pull request from outside only
   after the maintainer has approved it.
2. After a change of `Cargo.lock`, `cargo deny check licenses` passes too (`cargo install --locked cargo-deny@0.22.3`).
3. The documents say what is true now, in the same commit. `CHANGELOG.md` has a line if users notice the change.
4. You looked at every page you changed: no test looks at the pages of the Linux and Windows apps. "Development builds" in `README.md` says how
   to take pictures of them.
5. The commit's first line says what is different for the user or the reader, and its text names the requirement (REQ).

Then open a pull request against `main`. Questions for the maintainer go into an issue; problems of security never do (`SECURITY.md`).
