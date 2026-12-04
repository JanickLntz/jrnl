<p align="center">
  <img src=".github/assets/banner.png" alt="jrnl — Terminal Journal" width="700">
</p>

<p align="center">
  <a href="https://github.com/JanickLntz/jrnl/actions/workflows/ci.yml"><img src="https://github.com/JanickLntz/jrnl/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://crates.io/crates/jrnl"><img src="https://img.shields.io/crates/v/jrnl" alt="crates.io"></a>
  <a href="LICENSE.md"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

---

**jrnl** is a fast, keyboard-driven journal for the terminal. Add entries from
the command line, browse them in a fullscreen TUI, or export a date range as
markdown — everything lives in plain files you own.

## Quick start

```bash
cargo install jrnl
jrnl -m "Finally understood Rust lifetimes"
jrnl          # opens the fullscreen TUI
```

## Features

- **Quick entry** — capture a thought without leaving your shell: `jrnl -m "..."`
- **Back-dating** — `jrnl -m "..." -d 2025-01-01` files a thought under any date
- **Fullscreen TUI** — browse dates, read, add, edit and delete entries;
  live search with highlighted matches while you type
- **Search** — case-insensitive across the whole journal; results can be
  edited and deleted in place
- **Summary export** — dump a date range as clean markdown, e.g. as context
  for ChatGPT/Claude or for your own scripts
- **Your files, your rules** — every day is one `YYYY/MM/DD.md` file:
  readable in any editor, backup-friendly, script-friendly

## Installation

| Method | How |
|--------|-----|
| **cargo** (recommended) | `cargo install jrnl` |
| Pre-built binaries | [Releases](https://github.com/JanickLntz/jrnl/releases) — Linux amd64, macOS Apple Silicon, Windows amd64 |
| From source | `git clone https://github.com/JanickLntz/jrnl.git && cd jrnl && cargo build --release` → binary at `./target/release/jrnl` (`jrnl.exe` on Windows) |

## CLI reference

| Command | What it does |
|---------|--------------|
| `jrnl` | Open the fullscreen TUI |
| `jrnl -m "<text>"` | Add an entry dated right now |
| `jrnl -m "<text>" -d <DATE>` | Add an entry under a specific date — `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM:SS`. Requires `-m`; an unparsable date falls back to *today* with a warning. |
| `jrnl --version` | Print the version |
| `jrnl list` | Show the 10 most recent entries |
| `jrnl list -n 30` | Show the 30 most recent entries |
| `jrnl search "<query>"` | Case-insensitive full-text search (newest first) |
| `jrnl summary` | Print entries as markdown — default: the last 7 days |
| `jrnl summary --last 30d` | The last N days (`Nd`) |
| `jrnl summary --from 2025-06-01 [--to …]` | Custom range; `--to` defaults to today |
| `jrnl summary --to 2025-06-30` | `--to` alone: from your earliest entry to that date |

Empty entries (`jrnl -m ""`) are rejected. `summary --from/--to` dates are
validated strictly — a typo is an error, never a silently wrong range.

## The TUI

Run `jrnl` without arguments. Two panels: **dates** (left), **entries** (right).

| Key | Action |
|-----|--------|
| `↑` `↓` | Move the selection — dates or entries, depending on the active panel |
| `←` `→` | Switch panels |
| `Tab` | Toggle panels |
| `a` | Add a new entry — **multi-line capable**: `Enter` inserts a newline, `Enter` on an empty line saves |
| `e` | Edit the selected entry |
| `d` | Delete the selected entry (Yes/No confirm dialog) |
| `s` or `/` | Search — results update live while typing, matches are highlighted |
| `Esc` | Cancel input, close a dialog, or leave the search view |
| `q` or `Ctrl+C` | Quit — works in every mode, including while typing |

## Storage

Entries live under your system's local data directory:

| Platform | Path |
|----------|------|
| Linux | `~/.local/share/jrnl/` |
| macOS | `~/Library/Application Support/com.jrnl.jrnl/` |
| Windows | `C:\Users\<Name>\AppData\Local\jrnl\jrnl\data` |

One file per day, one directory per month, under the platform path above:

```
2025/
├── 06/
│   ├── 15.md
│   └── 16.md
└── 07/
    └── ...
```

Each file contains one or more entries, separated by YAML frontmatter:

```markdown
---
date: "2025-06-15T09:12:00"
---

Morning pages: finally a morning routine that sticks.

---
date: "2025-06-15T21:47:00"
---

Refactored the parser. The tests are green and I can sleep.
```

Bodies are plain markdown and round-trip safely — lists, headings, even
`---` horizontal rules survive saving, editing and deleting.

Your journal is fully portable: read it in any editor, back it up with git,
sync it with whatever you already use, or process it with your own scripts.

## Development

```bash
cargo test                              # 57 unit and regression tests
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
```

CI runs the test suite on Linux, Windows and macOS for every push,
audits dependencies weekly and publishes releases — see
[CHANGELOG.md](CHANGELOG.md) for release notes and
[SECURITY.md](SECURITY.md) for how to report vulnerabilities.

## License

[MIT](LICENSE.md)
