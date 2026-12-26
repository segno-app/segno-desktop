# Segno desktop: instructions for agents

`CLAUDE.md` points here. This repository holds today's shared Rust core `segno-client`, `segno-player-mpv`,
`segno-client-ffi`, and the Linux, Windows and Mac apps. The rules apply equally to people and agents.

If a gitignored `AGENTS.local.md` exists in this checkout, read it too (local machine and test-server overrides).

## Start here

- `README.md` ("Build") lists platform toolchains and build/check commands (`scripts/check`,
  `windows\scripts\check-windows.ps1`, `mac/scripts/check`). Run the baseline check before coding only in a new
  environment or when diagnosing an unknown baseline; always run it before finishing.
- Specs: `docs/requirements.md` (what), `docs/architecture.md` (core design), `docs/design-guide.md` (shared look and
  words).
- Shared code lives in `segno-client/` (state, queue, network) and `segno-player-mpv/` (sound); interface changes also
  flow through `segno-client-ffi/` to Windows and Mac.

## Rules

- **Core has no UI.** `segno-client` knows nothing of GTK, WinUI or SwiftUI — plain data only. Logic shared across apps
  belongs in the core; look and layout belong in each app.
- **One look.** Read `docs/design-guide.md` before changing views, marks or shared wording. Keep shared words in sync
  across `linux/`, `windows/` and `mac/`, or document allowed platform differences in section 10.
- **Native first.** Prefer platform components; custom infrastructure needs a one-line reason (REQ-P-01).
- **Contract & compatibility.** Built against
  [Segno `api-v1.md` (`v0.43.0`)](https://github.com/segno-app/segno/blob/v0.43.0/docs/api/api-v1.md) (no local copy;
  keep `README.md` pinned to the same tag, never `main`). Never work around contract gaps silently; ask the maintainer.
  Changes to `segno-client` or `segno-client-ffi` must check affected consumers (`linux/`, `windows/`, `mac/`, and
  `foobar2000-segno`) and document compatibility/version impact.
- **Segno owns state and derived data.** Show Segno's live state, send commands, and play only with a Segno lease.
- **Test servers & silent tests.** Test only against a throwaway Segno instance (`SEGNO_APP_TEST_SERVERS`), never daily
  production. Automated tests play to a null output.
- **Regression tests.** Playback and live-queue bugs get a red-first test in `segno-client/src/machine/` before fixing.
- **Logging & secrets.** Use `tracing` (Rust) and `Log` (C#/Swift) — never print calls (checks reject them, except CLI
  scripts whose stdout is their output). Never print, log or commit device tokens or passwords.
- **Docs & privacy.** Describe current behaviour in a neutral voice, update owning docs in the same commit, cite `REQ`
  and `§` ids where helpful, and keep private hosts, accounts, people and workshop links out of the repo.

## Completion & Shipping

1. Run your platform's check script after the final edit. If `Cargo.lock` changed, also pass `cargo deny check licenses`.
2. Update all affected apps (`linux/`, `windows/`, `mac/`) for core or shared-wording changes, and visually inspect any
   changed UI pages (`README.md`, "Development builds").
3. Report commit/revision tested, exact commands and results, any checks you could not run (a skipped check is not a
   pass), and remaining risks. Stage only intended changes.
4. Commit first line describes the user-visible or reader-visible change; body cites relevant `REQ` ids (`CHANGELOG.md`
   for user-visible changes).
5. Maintainers push reviewed changes directly to `main`; outside contributors open PRs against `main`. Tags/releases
   require maintainer approval. Report security issues per `SECURITY.md`, never in public issues.
