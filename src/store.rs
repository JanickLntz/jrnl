use chrono::{DateTime, NaiveDate};
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::entry::{midnight_local, Entry};
use directories::ProjectDirs;

// ── Path resolution ────────────────────────────────────────────────────────

fn journal_dir() -> PathBuf {
    let proj_dirs =
        ProjectDirs::from("com", "jrnl", "jrnl").expect("Could not determine project directories");
    proj_dirs.data_local_dir().to_path_buf()
}

fn day_path_in(base: &Path, date: &DateTime<chrono::Local>) -> PathBuf {
    let mut p = base.to_path_buf();
    p.push(date.format("%Y").to_string());
    p.push(date.format("%m").to_string());
    p.push(date.format("%d.md").to_string());
    p
}

// ── Public API ─────────────────────────────────────────────────────────────

/// Append an entry to the journal file for its date.
pub fn append_entry(entry: &Entry) -> Result<PathBuf, String> {
    append_entry_in(&journal_dir(), entry)
}

/// Read all entries from a specific date.
pub fn read_day(date: NaiveDate) -> Result<Vec<Entry>, String> {
    read_day_in(&journal_dir(), date)
}

/// Read all entries in a date range (inclusive), oldest first.
///
/// Only day files whose `YYYY/MM/DD.md` name falls inside the range are read;
/// entries are additionally filtered by their frontmatter date.
pub fn read_range(start: NaiveDate, end: NaiveDate) -> Result<Vec<Entry>, String> {
    read_range_in(&journal_dir(), start, end)
}

/// List all dates that have at least one entry, sorted newest first.
pub fn list_dates() -> Result<Vec<NaiveDate>, String> {
    list_dates_in(&journal_dir())
}

/// List recent entries across all files, newest first.
pub fn list_recent(limit: usize) -> Result<Vec<Entry>, String> {
    list_recent_in(&journal_dir(), limit)
}

/// Search entries for a query string (case-insensitive), newest first.
pub fn search(query: &str) -> Result<Vec<Entry>, String> {
    search_in(&journal_dir(), query)
}

/// Delete the entry `orig` (matched by date and body) from its day file.
/// Removes the day file once the last entry is gone.
pub fn delete_entry(orig: &Entry) -> Result<(), String> {
    delete_entry_in(&journal_dir(), orig)
}

/// Replace the body of the entry matching `orig` with `new_body`.
pub fn update_entry(orig: &Entry, new_body: &str) -> Result<(), String> {
    update_entry_in(&journal_dir(), orig, new_body)
}

// ── Internal (base_dir parameterized, testable) ────────────────────────────

pub(crate) fn append_entry_in(base: &Path, entry: &Entry) -> Result<PathBuf, String> {
    let path = day_path_in(base, &entry.date);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create dirs: {e}"))?;
    }

    let md = entry.to_markdown();
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("Cannot open file: {e}"))?;

    file.write_all(md.as_bytes())
        .map_err(|e| format!("Write error: {e}"))?;

    Ok(path)
}

pub(crate) fn read_day_in(base: &Path, date: NaiveDate) -> Result<Vec<Entry>, String> {
    let path = day_path_in(base, &midnight_local(date));
    if !path.exists() {
        return Ok(vec![]);
    }
    let content = fs::read_to_string(&path).map_err(|e| format!("Read error: {e}"))?;
    let (entries, errors) = parse_entries(&content);
    for e in &errors {
        eprintln!("Parse error: {e}");
    }
    Ok(entries)
}

pub(crate) fn list_dates_in(base: &Path) -> Result<Vec<NaiveDate>, String> {
    let mut dates = Vec::new();
    for_each_day_file(base, |date, _| {
        dates.push(date);
        Ok(())
    })?;
    dates.sort_unstable_by(|a, b| b.cmp(a)); // newest first
    Ok(dates)
}

pub(crate) fn list_recent_in(base: &Path, limit: usize) -> Result<Vec<Entry>, String> {
    let mut all = walk_all(base)?;
    all.sort_by_key(|e| std::cmp::Reverse(e.date));
    all.truncate(limit);
    Ok(all)
}

pub(crate) fn search_in(base: &Path, query: &str) -> Result<Vec<Entry>, String> {
    let q = query.to_lowercase();
    let mut results: Vec<Entry> = walk_all(base)?
        .into_iter()
        .filter(|e| e.body.to_lowercase().contains(&q))
        .collect();
    results.sort_by_key(|e| std::cmp::Reverse(e.date));
    Ok(results)
}

/// Read all entries in a date range (inclusive), oldest first.
pub(crate) fn read_range_in(
    base: &Path,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Vec<Entry>, String> {
    let mut all = Vec::new();
    for_each_day_file(base, |date, path| {
        if date < start || date > end {
            return Ok(()); // out of range: don't even read the file
        }
        let content = fs::read_to_string(path).map_err(|e| format!("Read error: {e}"))?;
        let (entries, errors) = parse_entries(&content);
        for e in &errors {
            eprintln!("Parse error: {e}");
        }
        all.extend(entries.into_iter().filter(|e| {
            let d = e.date.date_naive();
            d >= start && d <= end
        }));
        Ok(())
    })?;
    all.sort_by_key(|e| e.date);
    Ok(all)
}

pub(crate) fn update_entry_in(base: &Path, orig: &Entry, new_body: &str) -> Result<(), String> {
    let day = orig.date.date_naive();
    let mut entries = read_day_in(base, day)?;
    let pos = entries
        .iter()
        .position(|e| e == orig)
        .ok_or_else(|| "Entry no longer exists".to_string())?;
    entries[pos].body = new_body.to_string();
    write_day_in(base, day, &entries)
}

pub(crate) fn delete_entry_in(base: &Path, orig: &Entry) -> Result<(), String> {
    let day = orig.date.date_naive();
    let mut entries = read_day_in(base, day)?;
    let pos = entries
        .iter()
        .position(|e| e == orig)
        .ok_or_else(|| "Entry no longer exists".to_string())?;
    entries.remove(pos);
    if entries.is_empty() {
        fs::remove_file(day_path_in(base, &midnight_local(day)))
            .map_err(|e| format!("Delete file error: {e}"))?;
    } else {
        write_day_in(base, day, &entries)?;
    }
    Ok(())
}

/// Overwrite a day file with exactly these entries (after edit/delete).
fn write_day_in(base: &Path, day: NaiveDate, entries: &[Entry]) -> Result<(), String> {
    let mut content = String::new();
    for entry in entries {
        content.push_str(&entry.to_markdown());
    }
    let path = day_path_in(base, &midnight_local(day));
    fs::write(&path, content).map_err(|e| format!("Write error: {e}"))
}

// ── Traversal ───────────────────────────────────────────────────────────────

/// Visit every `YYYY/MM/DD.md` journal file under `base`, together with its
/// date. Names that don't fit the layout are skipped silently so a stray file
/// can never break scanning; I/O errors abort the walk.
fn for_each_day_file(
    base: &Path,
    mut visit: impl FnMut(NaiveDate, &Path) -> Result<(), String>,
) -> Result<(), String> {
    if !base.exists() {
        return Ok(());
    }
    for year_entry in fs::read_dir(base).map_err(|e| format!("Read dir error: {e}"))? {
        let year_entry = year_entry.map_err(|e| format!("Dir entry error: {e}"))?;
        if !year_entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let Some(year) = parse_dir_name::<i32>(&year_entry.file_name()) else {
            continue;
        };
        for month_entry in
            fs::read_dir(year_entry.path()).map_err(|e| format!("Read dir error: {e}"))?
        {
            let month_entry = month_entry.map_err(|e| format!("Dir entry error: {e}"))?;
            if !month_entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let Some(month) = parse_dir_name::<u32>(&month_entry.file_name()) else {
                continue;
            };
            for file_entry in
                fs::read_dir(month_entry.path()).map_err(|e| format!("Read dir error: {e}"))?
            {
                let file_entry = file_entry.map_err(|e| format!("Dir entry error: {e}"))?;
                let fname = file_entry.file_name();
                let Some(stem) = fname.to_str().and_then(|s| s.strip_suffix(".md")) else {
                    continue;
                };
                let Some(day) = stem.parse::<u32>().ok() else {
                    continue;
                };
                let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
                    continue;
                };
                visit(date, &file_entry.path())?;
            }
        }
    }
    Ok(())
}

/// Parse a directory/file name into a number (years, months, day stems).
fn parse_dir_name<T: std::str::FromStr>(name: &OsStr) -> Option<T> {
    name.to_str().and_then(|s| s.parse().ok())
}

/// Read every entry from every journal file (unsorted).
fn walk_all(base: &Path) -> Result<Vec<Entry>, String> {
    let mut all: Vec<Entry> = Vec::new();
    for_each_day_file(base, |_, path| {
        let content = fs::read_to_string(path).map_err(|e| format!("Read error: {e}"))?;
        let (entries, errors) = parse_entries(&content);
        for e in &errors {
            eprintln!("Parse error: {e}");
        }
        all.extend(entries);
        Ok(())
    })?;
    Ok(all)
}

// ── Parsing ────────────────────────────────────────────────────────────────

/// Parse multiple entries from raw file content.
///
/// A `---` line only starts a new entry when a `date:` line follows before the
/// matching closing `---`. Any other `---` line (e.g. a markdown horizontal
/// rule inside a body, or a broken frontmatter block) is kept as body text of
/// the current entry — user text is never silently dropped. Residual
/// ambiguity: a body containing `---` immediately followed by a `date:` line
/// would still be misread as a new entry.
///
/// Returns (valid_entries, parse_errors).
pub(crate) fn parse_entries(content: &str) -> (Vec<Entry>, Vec<String>) {
    let lines: Vec<&str> = content.lines().collect();
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut in_frontmatter = false;

    for (i, line) in lines.iter().enumerate() {
        if line.trim() == "---" {
            if in_frontmatter {
                in_frontmatter = false;
                current.push(line);
            } else if opens_entry(&lines, i + 1) {
                flush_entry(&mut current, &mut entries, &mut errors);
                in_frontmatter = true;
                current.push(line);
            } else {
                // Body text, e.g. a markdown horizontal rule.
                current.push(line);
            }
        } else {
            current.push(line);
        }
    }
    flush_entry(&mut current, &mut entries, &mut errors);

    (entries, errors)
}

/// Does a `date:` line appear before the next `---` delimiter?
fn opens_entry(lines: &[&str], from: usize) -> bool {
    lines[from..]
        .iter()
        .take_while(|l| l.trim() != "---")
        .any(|l| l.trim().starts_with("date:"))
}

/// Parse what has been accumulated as one entry; empty or blank-only
/// buffers (e.g. a file of stray newlines) are skipped without a parse error.
fn flush_entry(current: &mut Vec<&str>, entries: &mut Vec<Entry>, errors: &mut Vec<String>) {
    if current.is_empty() {
        return;
    }
    let text = current.join("\n");
    current.clear();
    if text.trim().is_empty() {
        return;
    }
    match Entry::from_markdown(&text) {
        Ok(e) => entries.push(e),
        Err(e) => errors.push(e),
    }
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Entry;
    use chrono::Local;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    /// Helper: create an entry at a fixed date/time
    fn make_entry(date_str: &str, body: &str) -> Entry {
        let dt = chrono::NaiveDateTime::parse_from_str(date_str, "%Y-%m-%dT%H:%M:%S")
            .unwrap()
            .and_local_timezone(Local)
            .single()
            .unwrap();
        Entry {
            date: dt,
            body: body.to_string(),
        }
    }

    /// Each test gets its own unique temp dir — no shared state, fully parallel-safe.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
            let tmp = std::env::temp_dir().join(format!("jrnl_test_{}_{}", std::process::id(), n));
            let _ = std::fs::remove_dir_all(&tmp);
            std::fs::create_dir_all(&tmp).unwrap();
            TestDir(tmp)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // ── append + read ──

    #[test]
    fn test_append_and_read_single() {
        let dir = TestDir::new();
        let entry = make_entry("2025-06-15T14:30:00", "Einkaufen");

        let path = append_entry_in(dir.path(), &entry).unwrap();
        assert!(path.exists());
        assert!(
            path.ends_with(Path::new("2025").join("06").join("15.md")),
            "unexpected path: {}",
            path.display()
        );

        let entries =
            read_day_in(dir.path(), NaiveDate::from_ymd_opt(2025, 6, 15).unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, "Einkaufen");
    }

    #[test]
    fn test_append_multiple_same_day() {
        let dir = TestDir::new();
        append_entry_in(dir.path(), &make_entry("2025-03-01T10:00:00", "Erster")).unwrap();
        append_entry_in(dir.path(), &make_entry("2025-03-01T11:00:00", "Zweiter")).unwrap();

        let entries =
            read_day_in(dir.path(), NaiveDate::from_ymd_opt(2025, 3, 1).unwrap()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].body, "Erster");
        assert_eq!(entries[1].body, "Zweiter");
    }

    #[test]
    fn test_read_empty_day() {
        let dir = TestDir::new();
        let entries =
            read_day_in(dir.path(), NaiveDate::from_ymd_opt(1999, 1, 1).unwrap()).unwrap();
        assert!(entries.is_empty());
    }

    // ── list_dates ──

    #[test]
    fn test_list_dates_sorted() {
        let dir = TestDir::new();
        append_entry_in(dir.path(), &make_entry("2025-01-03T08:00:00", "A")).unwrap();
        append_entry_in(dir.path(), &make_entry("2025-01-01T08:00:00", "B")).unwrap();
        append_entry_in(dir.path(), &make_entry("2025-01-02T08:00:00", "C")).unwrap();

        let dates = list_dates_in(dir.path()).unwrap();
        assert_eq!(dates.len(), 3);
        assert_eq!(
            dates,
            vec![
                NaiveDate::from_ymd_opt(2025, 1, 3).unwrap(),
                NaiveDate::from_ymd_opt(2025, 1, 2).unwrap(),
                NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            ]
        );
    }

    // ── list_recent ──

    #[test]
    fn test_list_recent_limit() {
        let dir = TestDir::new();
        for i in 1..=5 {
            append_entry_in(
                dir.path(),
                &make_entry(&format!("2025-02-{:02}T12:00:00", i), &format!("Tag {}", i)),
            )
            .unwrap();
        }

        let recent = list_recent_in(dir.path(), 3).unwrap();
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].body, "Tag 5");
        assert_eq!(recent[1].body, "Tag 4");
        assert_eq!(recent[2].body, "Tag 3");
    }

    // ── search ──

    #[test]
    fn test_search_finds_match() {
        let dir = TestDir::new();
        append_entry_in(
            dir.path(),
            &make_entry("2025-04-01T09:00:00", "Rust ist toll"),
        )
        .unwrap();
        append_entry_in(
            dir.path(),
            &make_entry("2025-04-01T10:00:00", "Python ist okay"),
        )
        .unwrap();

        let results = search_in(dir.path(), "rust").unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].body, "Rust ist toll");

        let results = search_in(dir.path(), "ist").unwrap();
        assert_eq!(results.len(), 2);

        let results = search_in(dir.path(), "XYZ").unwrap();
        assert!(results.is_empty());
    }

    // ── read_range ──

    #[test]
    fn test_read_range_filters_and_sorts() {
        let dir = TestDir::new();
        append_entry_in(dir.path(), &make_entry("2025-01-01T08:00:00", "Januar")).unwrap();
        append_entry_in(dir.path(), &make_entry("2025-06-16T08:00:00", "Juni spät")).unwrap();
        append_entry_in(dir.path(), &make_entry("2025-06-15T08:00:00", "Juni früh")).unwrap();
        append_entry_in(dir.path(), &make_entry("2025-07-01T08:00:00", "Juli")).unwrap();

        let start = NaiveDate::from_ymd_opt(2025, 6, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2025, 6, 30).unwrap();
        let entries = read_range_in(dir.path(), start, end).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].body, "Juni früh"); // oldest first
        assert_eq!(entries[1].body, "Juni spät");
    }

    #[test]
    fn test_read_range_empty() {
        let dir = TestDir::new();
        append_entry_in(dir.path(), &make_entry("2024-05-05T08:00:00", "Alt")).unwrap();
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        assert!(read_range_in(dir.path(), start, end).unwrap().is_empty());

        let dir2 = TestDir::new();
        assert!(read_range_in(dir2.path(), start, end).unwrap().is_empty());
    }

    // ── update / delete entry ──

    #[test]
    fn test_update_entry_in_changes_body() {
        let dir = TestDir::new();
        let first = make_entry("2025-06-15T10:00:00", "Erster");
        let second = make_entry("2025-06-15T11:00:00", "Zweiter");
        append_entry_in(dir.path(), &first).unwrap();
        append_entry_in(dir.path(), &second).unwrap();

        update_entry_in(dir.path(), &second, "Zweiter (bearbeitet)").unwrap();

        let day = NaiveDate::from_ymd_opt(2025, 6, 15).unwrap();
        let entries = read_day_in(dir.path(), day).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].body, "Erster");
        assert_eq!(entries[1].body, "Zweiter (bearbeitet)");
    }

    #[test]
    fn test_update_entry_in_not_found_err() {
        let dir = TestDir::new();
        let entry = make_entry("2025-06-15T10:00:00", "Existiert nicht");
        assert!(update_entry_in(dir.path(), &entry, "neu").is_err());
    }

    #[test]
    fn test_delete_entry_in_keeps_other_entries() {
        let dir = TestDir::new();
        append_entry_in(dir.path(), &make_entry("2025-06-15T10:00:00", "Erster")).unwrap();
        let second = make_entry("2025-06-15T11:00:00", "Zweiter");
        append_entry_in(dir.path(), &second).unwrap();

        delete_entry_in(dir.path(), &second).unwrap();

        let day = NaiveDate::from_ymd_opt(2025, 6, 15).unwrap();
        let entries = read_day_in(dir.path(), day).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, "Erster");
    }

    #[test]
    fn test_delete_entry_in_last_removes_file() {
        let dir = TestDir::new();
        let only = make_entry("2025-06-15T10:00:00", "Einziger");
        append_entry_in(dir.path(), &only).unwrap();
        let day = NaiveDate::from_ymd_opt(2025, 6, 15).unwrap();
        assert!(day_path_in(dir.path(), &midnight_local(day)).exists());

        delete_entry_in(dir.path(), &only).unwrap();

        assert!(!day_path_in(dir.path(), &midnight_local(day)).exists());
        assert!(list_dates_in(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn test_delete_entry_in_not_found_err() {
        let dir = TestDir::new();
        let entry = make_entry("2025-06-15T10:00:00", "Existiert nicht");
        assert!(delete_entry_in(dir.path(), &entry).is_err());
    }

    // ── parse_entries (unit test, no I/O) ──

    #[test]
    fn test_parse_single_entry() {
        let md = "---\ndate: \"2025-05-10T12:00:00\"\n---\n\nHello World\n";
        let (entries, errors) = parse_entries(md);
        assert!(errors.is_empty());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, "Hello World");
    }

    #[test]
    fn test_parse_multiple_entries() {
        let md = "---\ndate: \"2025-05-10T10:00:00\"\n---\n\nEntry 1\n---\ndate: \"2025-05-10T11:00:00\"\n---\n\nEntry 2\n";
        let (entries, errors) = parse_entries(md);
        assert!(errors.is_empty());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].body, "Entry 1");
        assert_eq!(entries[1].body, "Entry 2");
    }

    #[test]
    fn test_parse_empty_file() {
        let (entries, errors) = parse_entries("");
        assert!(errors.is_empty());
        assert!(entries.is_empty());
    }

    #[test]
    fn test_parse_blank_lines_no_errors() {
        // Stray newlines/whitespace must not produce phantom parse errors.
        let (entries, errors) = parse_entries("\n\n  \n\n");
        assert!(errors.is_empty());
        assert!(entries.is_empty());
    }

    #[test]
    fn test_parse_body_with_horizontal_rule() {
        // `---` inside a body is a markdown rule, not a new entry.
        let md = "---\ndate: \"2025-01-01T10:00:00\"\n---\n\nBefore\n---\nAfter\n";
        let (entries, errors) = parse_entries(md);
        assert!(errors.is_empty());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, "Before\n---\nAfter");
    }

    #[test]
    fn test_parse_crlf_line_endings() {
        // Files saved by Windows editors like Notepad use CRLF line endings.
        let md = "---\r\ndate: \"2025-01-01T10:00:00\"\r\n---\r\n\r\nBody line\r\n";
        let (entries, errors) = parse_entries(md);
        assert!(errors.is_empty(), "errors: {errors:?}");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, "Body line");
    }

    #[test]
    fn test_parse_body_line_starting_with_date_key() {
        // A body line that merely starts with `date:` is just text.
        let md = "---\ndate: \"2025-01-01T10:00:00\"\n---\n\ndate: not frontmatter\n";
        let (entries, errors) = parse_entries(md);
        assert!(errors.is_empty());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, "date: not frontmatter");
    }

    #[test]
    fn test_read_day_invalid_utf8_is_error() {
        let dir = TestDir::new();
        let dt = midnight_local(NaiveDate::from_ymd_opt(2025, 6, 15).unwrap());
        let path = day_path_in(dir.path(), &dt);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, [0xFF, 0xFE, 0x00, 0xD8]).unwrap();

        // Invalid UTF-8 must surface as a clean error, never a panic.
        assert!(read_day_in(dir.path(), dt.date_naive()).is_err());
    }

    #[test]
    fn test_parse_rule_between_entries() {
        // The rule in the first body must not swallow the second entry.
        let md = concat!(
            "---\ndate: \"2025-01-01T10:00:00\"\n---\n\nRules:\n---\ndone.\n",
            "---\ndate: \"2025-01-01T12:00:00\"\n---\n\nNext entry\n",
        );
        let (entries, errors) = parse_entries(md);
        assert!(errors.is_empty());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].body, "Rules:\n---\ndone.");
        assert_eq!(entries[1].body, "Next entry");
    }

    #[test]
    fn test_parse_broken_block_preserved_as_body() {
        // A frontmatter-like block without a date: key is treated as body text
        // of the previous entry instead of being dropped on rewrite.
        let md = concat!(
            "---\ndate: \"2025-01-01T10:00:00\"\n---\n\nFirst\n",
            "---\nbroken: yes\n---\n\nBad\n",
            "---\ndate: \"2025-01-01T12:00:00\"\n---\n\nThird\n",
        );
        let (entries, errors) = parse_entries(md);
        assert!(errors.is_empty(), "errors: {errors:?}");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].body, "First\n---\nbroken: yes\n---\n\nBad");
        assert_eq!(entries[1].body, "Third");
    }

    #[test]
    fn test_parse_rule_survives_rewrite() {
        // End-to-end: append → delete another entry → rule body must survive.
        let dir = TestDir::new();
        let with_rule = make_entry("2025-01-01T10:00:00", "Before\n---\nAfter");
        append_entry_in(dir.path(), &with_rule).unwrap();
        let other = make_entry("2025-01-01T11:00:00", "Plain");
        append_entry_in(dir.path(), &other).unwrap();

        delete_entry_in(dir.path(), &other).unwrap();

        let day = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let entries = read_day_in(dir.path(), day).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, "Before\n---\nAfter");
    }

    #[test]
    fn test_parse_text_before_first_frontmatter() {
        let md = "garbage before\n---\ndate: \"2025-03-03T09:00:00\"\n---\n\nBody\n";
        let (entries, _errors) = parse_entries(md);
        // The garbage is treated as a broken "entry" before the valid one; valid entry still parsed
        assert!(entries.iter().any(|e| e.body == "Body"));
    }

    // ── empty directory edge cases ──

    #[test]
    fn test_list_dates_empty_dir() {
        let dir = TestDir::new();
        assert!(list_dates_in(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn test_list_recent_empty_dir() {
        let dir = TestDir::new();
        assert!(list_recent_in(dir.path(), 5).unwrap().is_empty());
    }

    #[test]
    fn test_search_empty_dir() {
        let dir = TestDir::new();
        assert!(search_in(dir.path(), "anything").unwrap().is_empty());
    }

    #[test]
    fn test_read_day_empty_dir() {
        let dir = TestDir::new();
        let entries =
            read_day_in(dir.path(), NaiveDate::from_ymd_opt(2025, 12, 25).unwrap()).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn test_traversal_ignores_junk_names() {
        let dir = TestDir::new();
        append_entry_in(dir.path(), &make_entry("2025-06-15T10:00:00", "Gültig")).unwrap();
        let base = dir.path();
        std::fs::create_dir_all(base.join("junk")).unwrap();
        std::fs::write(base.join("junk").join("xx.md"), "random").unwrap();
        std::fs::create_dir_all(base.join("2025").join("nope")).unwrap();
        std::fs::write(base.join("2025").join("readme.txt"), "not md").unwrap();
        std::fs::write(base.join("2025").join("06").join("notes.md"), "no date").unwrap();

        let dates = list_dates_in(base).unwrap();
        assert_eq!(dates, vec![NaiveDate::from_ymd_opt(2025, 6, 15).unwrap()]);

        let entries = walk_all(base).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].body, "Gültig");
    }

    // ── day_path_in ──

    #[test]
    fn test_day_path_in_structure() {
        let base = Path::new("/tmp/jrnl");
        let dt = midnight_local(NaiveDate::from_ymd_opt(2025, 4, 7).unwrap());
        let path = day_path_in(base, &dt);
        let s = path.to_string_lossy();
        assert!(s.contains("2025"));
        assert!(s.contains("04"));
        assert!(s.ends_with("07.md"));
    }

    // ── search edge cases ──

    #[test]
    fn test_search_unicode() {
        let dir = TestDir::new();
        append_entry_in(
            dir.path(),
            &make_entry("2025-08-01T12:00:00", "Café résumé naïve"),
        )
        .unwrap();

        let results = search_in(dir.path(), "café").unwrap();
        assert_eq!(results.len(), 1);

        let results = search_in(dir.path(), "RÉSUMÉ").unwrap();
        assert_eq!(results.len(), 1);
    }
}
