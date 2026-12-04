mod entry;
mod store;
mod tui;

use chrono::{Local, NaiveDate};
use clap::{Parser, Subcommand};
use entry::Entry;
use std::process;

#[derive(Parser)]
#[command(name = "jrnl", version)]
#[command(about = "A terminal-based journal app", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Quick entry: add a new journal entry directly
    #[arg(short = 'm', long = "message")]
    message: Option<String>,

    /// Date for the entry (YYYY-MM-DD), defaults to today
    #[arg(short = 'd', long = "date", requires = "message")]
    date: Option<String>,
}

#[derive(Subcommand)]
enum Commands {
    /// List recent entries
    List {
        /// Number of entries to show
        #[arg(short = 'n', long = "num", default_value = "10")]
        num: usize,
    },
    /// Search entries for a query
    Search {
        /// Search query
        query: String,
    },
    /// Show entries for a time range (for LLM context)
    Summary {
        /// Last N days (e.g. 7d, 30d)
        #[arg(long)]
        last: Option<String>,
        /// Start date (YYYY-MM-DD)
        #[arg(long)]
        from: Option<String>,
        /// End date (YYYY-MM-DD), defaults to today
        #[arg(long)]
        to: Option<String>,
    },
}

fn main() {
    let cli = Cli::parse();

    // Quick mode: `-m "text"` with an optional `-d` date
    if let Some(body) = cli.message {
        if body.trim().is_empty() {
            // Same policy as the TUI: an entry without text is never saved.
            eprintln!("Error: Entry is empty.");
            process::exit(1);
        }
        // Same trimming policy as the TUI: only leading/trailing whitespace.
        let body = body.trim().to_string();
        let entry = if let Some(date_str) = cli.date {
            let date = parse_date(&date_str);
            Entry::with_date(body, date)
        } else {
            Entry::new(body)
        };

        match store::append_entry(&entry) {
            Ok(path) => println!("✓ Entry saved to {}", path.display()),
            Err(e) => {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        }
        return;
    }

    // Subcommands
    match &cli.command {
        Some(Commands::List { num }) => match store::list_recent(*num) {
            Ok(entries) => {
                if entries.is_empty() {
                    println!("No entries found.");
                } else {
                    for entry in &entries {
                        print_entry(entry);
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        },
        Some(Commands::Search { query }) => match store::search(query) {
            Ok(entries) => {
                if entries.is_empty() {
                    println!("No matches for \"{}\"", query);
                } else {
                    println!("Found {} match(es):\n", entries.len());
                    for entry in &entries {
                        print_entry(entry);
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        },
        Some(Commands::Summary { last, from, to }) => {
            let now = Local::now().date_naive();
            let (start, end) = if let Some(ref from_str) = from {
                let s = parse_range_date(from_str);
                let e = to.as_ref().map(|t| parse_range_date(t)).unwrap_or(now);
                (s, e)
            } else if let Some(ref to_str) = to {
                // Only --to given: from earliest entry to that date
                let e = parse_range_date(to_str);
                let s = earliest_date().unwrap_or(e);
                (s, e)
            } else if let Some(ref last_str) = last {
                let days = parse_last_days(last_str);
                (now - chrono::Duration::days(days - 1), now)
            } else {
                (now - chrono::Duration::days(6), now)
            };

            let all_entries = store::read_range(start, end).unwrap_or_else(|e| {
                eprintln!("Error: {e}");
                process::exit(1);
            });
            if all_entries.is_empty() {
                println!(
                    "No entries from {} to {}.",
                    start.format("%Y-%m-%d"),
                    end.format("%Y-%m-%d")
                );
            } else {
                println!(
                    "=== Journal Entries — {} to {} ===\n",
                    start.format("%Y-%m-%d"),
                    end.format("%Y-%m-%d")
                );
                for entry in &all_entries {
                    println!("{}", entry.to_markdown());
                }
            }
        }
        None => {
            // No args: open fullscreen TUI
            if let Err(e) = tui::run() {
                eprintln!("TUI error: {e}");
                process::exit(1);
            }
        }
    }
}

fn parse_date(s: &str) -> chrono::DateTime<Local> {
    // Quick entry `-d` is lenient: warn and fall back to today on bad input.
    if let Ok(naive) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return entry::midnight_local(naive);
    }
    if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S") {
        return entry::resolve_local(naive);
    }
    eprintln!("Warning: Could not parse date '{s}', using today.");
    Local::now()
}

/// Strictly parse a `--from`/`--to` value. Unlike the quick-entry `-d` flag,
/// exporting the wrong time range silently would be much worse than failing.
fn parse_range_date(s: &str) -> NaiveDate {
    try_parse_range_date(s).unwrap_or_else(|| {
        eprintln!("Error: Invalid date '{s}'. Expected YYYY-MM-DD.");
        process::exit(1);
    })
}

fn try_parse_range_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

pub(crate) fn earliest_date() -> Option<NaiveDate> {
    store::list_dates().ok()?.into_iter().min()
}

/// Parse --last argument like "7d", "30d" (case-insensitive suffix).
/// Exits with error on invalid input.
fn parse_last_days(s: &str) -> i64 {
    match try_parse_last_days(s) {
        Some(d) => d,
        None => {
            eprintln!("Error: Invalid --last value '{}'. Expected a positive number followed by 'd' (e.g. 7d, 30d).", s);
            process::exit(1);
        }
    }
}

fn try_parse_last_days(s: &str) -> Option<i64> {
    s.strip_suffix(['d', 'D'])
        .and_then(|n| n.parse::<i64>().ok())
        .filter(|d| *d > 0)
}

fn print_entry(entry: &Entry) {
    println!(
        "{}",
        term_colors::dim(&format!("── {}", entry.date.format("%Y-%m-%d %H:%M")))
    );
    for line in entry.body.lines() {
        println!("   {}", line);
    }
    println!();
}

/// Minimal terminal styling without external crate.
mod term_colors {
    pub fn dim(s: &str) -> String {
        // Use ANSI escape code for dim/faint
        format!("\x1b[2m{}\x1b[0m", s)
    }
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;

    // ── parse_date ──

    #[test]
    fn test_parse_date_ymd() {
        let dt = parse_date("2025-06-15");
        assert_eq!(dt.format("%Y-%m-%d").to_string(), "2025-06-15");
    }

    #[test]
    fn test_parse_date_iso() {
        let dt = parse_date("2025-06-15T14:30:00");
        assert_eq!(
            dt.format("%Y-%m-%dT%H:%M:%S").to_string(),
            "2025-06-15T14:30:00"
        );
    }

    #[test]
    fn test_parse_date_invalid_falls_back_to_today() {
        let before = Local::now();
        let dt = parse_date("not-a-date");
        let after = Local::now();
        assert!(dt >= before);
        assert!(dt <= after);
    }

    #[test]
    fn test_parse_date_empty_falls_back() {
        let before = Local::now();
        let dt = parse_date("");
        let after = Local::now();
        assert!(dt >= before);
        assert!(dt <= after);
    }

    // ── parse_range_date ──

    #[test]
    fn test_parse_range_date_valid() {
        assert_eq!(
            try_parse_range_date("2025-12-25"),
            NaiveDate::from_ymd_opt(2025, 12, 25)
        );
    }

    #[test]
    fn test_parse_range_date_invalid_is_none() {
        // `summary --from garbage` must not silently export the wrong range.
        assert!(try_parse_range_date("garbage").is_none());
        assert!(try_parse_range_date("").is_none());
        assert!(try_parse_range_date("2025-13-45").is_none());
    }

    // ── try_parse_last_days ──

    #[test]
    fn test_try_parse_last_days() {
        assert_eq!(try_parse_last_days("7d"), Some(7));
        assert_eq!(try_parse_last_days("30D"), Some(30));
        assert_eq!(try_parse_last_days("0d"), None);
        assert_eq!(try_parse_last_days("30"), None);
        assert_eq!(try_parse_last_days("-5d"), None);
        assert_eq!(try_parse_last_days("7w"), None);
    }

    // ── term_colors ──

    #[test]
    fn test_dim_wraps_with_ansi() {
        let out = term_colors::dim("hello");
        assert!(out.starts_with("\x1b[2m"));
        assert!(out.ends_with("\x1b[0m"));
        assert!(out.contains("hello"));
    }
}
