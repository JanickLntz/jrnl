# Changelog

## [0.1.1] — 2026-12-04

### Added
- `--version` flag
- SHA-256 checksums for release binaries
- CI: dependency caching, `clippy --all-targets` (lints test code too), weekly `cargo audit` security scan, Dependabot for crates and actions

### Fixed
- Editing an entry in the TUI always saved to the **first** entry of the day instead of the selected one
- Editing/deleting an entry from search results rewrote the wrong day file (data corruption); entry edits/deletes now go through the store and always target the entry's own day file
- Markdown horizontal rules (`---`) inside an entry body no longer break parsing — previously they could silently destroy entries when a day file was rewritten
- Panics on DST-ambiguous/nonexistent local times and on rare unicode search highlighting (`İ`-style multi-byte case changes)
- TUI scrolling now uses the real panel height instead of hardcoded guesses; the date list can no longer appear empty after deleting the last entry of a day
- Ctrl+C now quits from every TUI mode (previously it typed a literal `c` in input modes)
- `jrnl summary --from/--to` now reject invalid dates instead of silently exporting the wrong range
- Empty quick entries (`jrnl -m ""`/whitespace-only) are rejected instead of creating junk files
- Quick entries trim surrounding whitespace, matching the TUI behavior
- Files with CRLF line endings and invalid UTF-8 are handled cleanly (no parse garbage, clean error)

### Changed
- `jrnl summary` reads only the day files inside the requested range instead of scanning the whole journal
- Search results are now sorted newest-first and can be edited/deleted in place; `Esc` leaves the search view
- New entries are selected automatically after adding in the TUI
- The TUI shows file-operation errors in the title bar
- `jrnl search`/`list` output is deterministic (newest first)
- `-d` without `-m` is now a clear clap error instead of silently opening the TUI

## [0.1.0] — 2026-08-04

### Added
- CLI quick-entry mode via `-m` / `--message` with optional `-d` / `--date`
- `list` subcommand to show recent entries
- `search` subcommand to find entries by keyword
- `summary` subcommand to export entries for a time range (LLM-friendly markdown)
- Fullscreen TUI with date-picker, entry viewer, add/edit/delete/search
- Entries stored as YAML-frontmatter markdown files under `YYYY/MM/DD.md`
- Cross-platform builds (Linux, Windows, macOS Intel, macOS Apple Silicon) via GitHub Actions
