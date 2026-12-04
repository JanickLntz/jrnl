use chrono::{Local, NaiveDate};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span, Text},
    widgets::{Block, Clear, List, ListItem, Paragraph, Wrap},
    DefaultTerminal, Frame,
};
use std::io;
use std::time::Duration;

use crate::entry::Entry;
use crate::store;

// ── App State ──────────────────────────────────────────────────────────────

enum Mode {
    Normal,
    Searching,
    Adding,
    Editing(usize),
    ConfirmDelete(usize),
}

/// Which handler should receive the next key event. Copying this tiny value
/// lets us dispatch without borrowing `mode` (handlers need `&mut app`).
#[derive(Clone, Copy)]
enum ModeKind {
    Normal,
    Searching,
    Input,
    ConfirmDelete,
}

impl Mode {
    fn kind(&self) -> ModeKind {
        match self {
            Mode::Normal => ModeKind::Normal,
            Mode::Searching => ModeKind::Searching,
            Mode::Adding | Mode::Editing(_) => ModeKind::Input,
            Mode::ConfirmDelete(_) => ModeKind::ConfirmDelete,
        }
    }
}

pub struct App {
    dates: Vec<NaiveDate>,
    selected_date_idx: usize,
    date_scroll: usize,
    entries: Vec<Entry>,
    selected_entry_idx: usize,
    entry_scroll: usize,
    active_panel: usize,
    mode: Mode,
    input_buffer: String,
    /// Current (live or committed) search query; also drives highlighting.
    search: String,
    /// True while the entry panel shows search results instead of one day.
    search_active: bool,
    delete_confirm_yes: bool,
    /// Error message shown in the title bar until the next key press.
    status: Option<String>,
    /// Visible rows of each panel, measured during the last draw.
    date_view_h: usize,
    entry_view_h: usize,
}

impl App {
    fn new() -> Self {
        let mut app = App {
            dates: store::list_dates().unwrap_or_default(),
            selected_date_idx: 0,
            date_scroll: 0,
            entries: vec![],
            selected_entry_idx: 0,
            entry_scroll: 0,
            active_panel: 1,
            mode: Mode::Normal,
            input_buffer: String::new(),
            search: String::new(),
            search_active: false,
            delete_confirm_yes: true,
            status: None,
            date_view_h: 1,
            entry_view_h: 1,
        };
        app.load_day_entries();
        app
    }

    fn selected_date(&self) -> Option<NaiveDate> {
        self.dates.get(self.selected_date_idx).copied()
    }

    fn selected_entry(&self) -> Option<&Entry> {
        self.entries.get(self.selected_entry_idx)
    }

    /// Load the selected date's entries into the entry panel; leaves search.
    fn load_day_entries(&mut self) {
        self.entries = self
            .selected_date()
            .and_then(|d| store::read_day(d).ok())
            .unwrap_or_default();
        self.selected_entry_idx = 0;
        self.entry_scroll = 0;
        self.search_active = false;
    }

    /// Reload the date list, keep the selection (clamped) and sane scrolling.
    fn refresh_dates(&mut self) {
        self.dates = store::list_dates().unwrap_or_default();
        self.selected_date_idx = self
            .selected_date_idx
            .min(self.dates.len().saturating_sub(1));
        self.ensure_date_visible();
        self.load_day_entries();
    }

    /// Jump to a date in the list and show its entries (after adding).
    fn select_date(&mut self, date: NaiveDate) {
        if let Some(i) = self.dates.iter().position(|d| *d == date) {
            self.selected_date_idx = i;
            self.ensure_date_visible();
            // `refresh_dates` was called before us with the OLD selection,
            // so the entry panel still needs reloading for the new date.
            self.load_day_entries();
        }
    }

    /// Keep the selected date inside the visible window of the date list.
    fn ensure_date_visible(&mut self) {
        let visible = self.date_view_h.max(1);
        if self.selected_date_idx < self.date_scroll {
            self.date_scroll = self.selected_date_idx;
        }
        if self.selected_date_idx >= self.date_scroll + visible {
            self.date_scroll = self.selected_date_idx + 1 - visible;
        }
    }

    /// Run a (live or committed) search; an empty query shows the placeholder.
    fn run_search(&mut self, query: &str) {
        self.search = query.to_string();
        self.selected_entry_idx = 0;
        self.entry_scroll = 0;
        if query.is_empty() {
            self.entries.clear();
            self.search_active = false;
            return;
        }
        match store::search(query) {
            Ok(results) => {
                self.entries = results;
                self.search_active = true;
            }
            Err(e) => self.status = Some(e),
        }
    }

    /// How many text lines each entry occupies in the entry panel.
    fn entries_line_counts(&self) -> Vec<usize> {
        // Line-based: a long body line that wraps still counts as one.
        self.entries
            .iter()
            .map(|e| {
                let mut n = 1; // date line
                n += e.body.lines().count();
                n += 1; // blank separator
                n
            })
            .collect()
    }

    fn selected_entry_line_range(&self) -> Option<(usize, usize)> {
        if self.entries.is_empty() {
            return None;
        }
        let counts = self.entries_line_counts();
        let start: usize = counts.iter().take(self.selected_entry_idx).sum();
        let end = start + counts[self.selected_entry_idx];
        Some((start, end))
    }
}

// ── Entry Point ────────────────────────────────────────────────────────────

pub fn run() -> io::Result<()> {
    let mut terminal = ratatui::init();
    let mut app = App::new();
    let result = run_loop(&mut terminal, &mut app);
    ratatui::restore();
    result
}

fn run_loop(terminal: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    loop {
        terminal.draw(|frame| draw(frame, app))?;
        if event::poll(Duration::from_millis(100))? {
            let event = event::read()?;
            if handle_event(event, app)? {
                return Ok(());
            }
        }
    }
}

// ── Event Handler ──────────────────────────────────────────────────────────

/// Route one terminal event; returns true when the app should quit.
fn handle_event(event: Event, app: &mut App) -> io::Result<bool> {
    if let Event::Key(key) = event {
        if key.kind != KeyEventKind::Press {
            return Ok(false);
        }
        // Ctrl+C quits from every mode — even while typing.
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Ok(true);
        }
        app.status = None;
        match app.mode.kind() {
            ModeKind::Normal => handle_normal_key(key, app),
            ModeKind::Searching => handle_search_key(key, app),
            ModeKind::Input => handle_input_key(key, app),
            ModeKind::ConfirmDelete => handle_confirm_delete(key, app),
        }
    } else {
        Ok(false)
    }
}

/// Key bindings in normal (browse) mode.
fn handle_normal_key(key: KeyEvent, app: &mut App) -> io::Result<bool> {
    match key.code {
        KeyCode::Char('q') => return Ok(true),
        KeyCode::Esc => {
            if app.search_active {
                app.search.clear();
                app.load_day_entries();
            }
        }
        KeyCode::Down => move_cursor(app, 1),
        KeyCode::Up => move_cursor(app, -1),
        KeyCode::Tab => app.active_panel = (app.active_panel + 1) % 2,
        KeyCode::Left => app.active_panel = 0,
        KeyCode::Right => app.active_panel = 1,
        KeyCode::Char('a') => {
            app.mode = Mode::Adding;
            app.input_buffer.clear();
        }
        KeyCode::Char('e') => {
            if let Some(entry) = app.selected_entry() {
                app.input_buffer = entry.body.clone();
                app.mode = Mode::Editing(app.selected_entry_idx);
            }
        }
        KeyCode::Char('d') => {
            if app.selected_entry().is_some() {
                app.delete_confirm_yes = true;
                app.mode = Mode::ConfirmDelete(app.selected_entry_idx);
            }
        }
        KeyCode::Char('s') | KeyCode::Char('/') => {
            app.mode = Mode::Searching;
            app.input_buffer.clear();
            app.entries.clear();
        }
        _ => {}
    }
    Ok(false)
}

/// Move the selection up/down within the active panel.
fn move_cursor(app: &mut App, delta: i32) {
    if app.active_panel == 0 {
        let new = app.selected_date_idx as i32 + delta;
        if new >= 0 && (new as usize) < app.dates.len() {
            app.selected_date_idx = new as usize;
            app.ensure_date_visible();
            app.load_day_entries();
        }
    } else {
        if app.entries.is_empty() {
            return;
        }
        let new = app.selected_entry_idx as i32 + delta;
        if new >= 0 && (new as usize) < app.entries.len() {
            app.selected_entry_idx = new as usize;
            ensure_entry_visible(app);
        }
    }
}

/// Keep the selected entry inside the visible window of the entry panel.
fn ensure_entry_visible(app: &mut App) {
    if let Some((start, end)) = app.selected_entry_line_range() {
        let visible = app.entry_view_h.max(1);
        if end > app.entry_scroll + visible {
            app.entry_scroll = end.saturating_sub(visible);
        }
        if start < app.entry_scroll {
            app.entry_scroll = start;
        }
    }
}

/// Keys of the Yes/No delete confirmation.
fn handle_confirm_delete(key: KeyEvent, app: &mut App) -> io::Result<bool> {
    let idx = match app.mode {
        Mode::ConfirmDelete(i) => i,
        _ => return Ok(false),
    };
    let confirmed = match key.code {
        KeyCode::Char('y') => true,
        KeyCode::Char('n') | KeyCode::Esc => false,
        KeyCode::Enter => app.delete_confirm_yes,
        KeyCode::Left | KeyCode::Right => {
            app.delete_confirm_yes = !app.delete_confirm_yes;
            return Ok(false);
        }
        _ => return Ok(false),
    };
    app.mode = Mode::Normal;
    if confirmed {
        delete_entry(app, idx);
    }
    Ok(false)
}

/// Delete through the store, which rewrites the entry's own day file — even
/// when the entry comes from search results spanning multiple days.
fn delete_entry(app: &mut App, idx: usize) {
    let Some(entry) = app.entries.get(idx).cloned() else {
        return;
    };
    match store::delete_entry(&entry) {
        Ok(()) => {
            app.entries.remove(idx);
            if !app.search_active {
                // may drop the date entirely if the day is now empty
                app.refresh_dates();
            }
            app.selected_entry_idx = idx.min(app.entries.len().saturating_sub(1));
            ensure_entry_visible(app);
        }
        Err(e) => app.status = Some(e),
    }
}

/// Keys of the add/edit input popup: Enter inserts a newline, double Enter saves.
fn handle_input_key(key: KeyEvent, app: &mut App) -> io::Result<bool> {
    match key.code {
        KeyCode::Esc => {
            app.mode = Mode::Normal;
            app.input_buffer.clear();
        }
        KeyCode::Enter => {
            // First Enter inserts a newline; Enter on an empty line saves.
            let finishes = app.input_buffer.is_empty() || app.input_buffer.ends_with('\n');
            if !finishes {
                app.input_buffer.push('\n');
                return Ok(false);
            }
            let body = app.input_buffer.trim().to_string();
            // Extract the mode (and edit index) before resetting it.
            let mode = std::mem::replace(&mut app.mode, Mode::Normal);
            app.input_buffer.clear();
            if body.is_empty() {
                return Ok(false);
            }
            match mode {
                Mode::Editing(idx) => save_edit(app, idx, body),
                Mode::Adding => save_add(app, body),
                _ => {}
            }
        }
        KeyCode::Backspace => {
            app.input_buffer.pop();
        }
        KeyCode::Char(c)
            if key.modifiers == KeyModifiers::NONE || key.modifiers == KeyModifiers::SHIFT =>
        {
            app.input_buffer.push(c);
        }
        _ => {}
    }
    Ok(false)
}

/// Update through the store: rewrites the entry's own day file, so this is
/// safe even when editing an entry found via search.
fn save_edit(app: &mut App, idx: usize, body: String) {
    let Some(orig) = app.entries.get(idx).cloned() else {
        app.status = Some("Entry no longer exists".into());
        return;
    };
    match store::update_entry(&orig, &body) {
        Ok(()) => {
            app.entries[idx].body = body;
            if app.search_active {
                // The edited entry may no longer match the query.
                let q = app.search.clone();
                app.run_search(&q);
                app.selected_entry_idx = idx.min(app.entries.len().saturating_sub(1));
            }
            ensure_entry_visible(app);
        }
        Err(e) => app.status = Some(e),
    }
}

/// Append a new entry and jump to its day.
fn save_add(app: &mut App, body: String) {
    let entry = Entry::new(body);
    match store::append_entry(&entry) {
        Ok(_) => {
            // Show the day that just got the new entry.
            app.search_active = false;
            app.refresh_dates();
            app.select_date(entry.date.date_naive());
        }
        Err(e) => app.status = Some(e),
    }
}

/// Keys of the live search bar; results update on every keystroke.
fn handle_search_key(key: KeyEvent, app: &mut App) -> io::Result<bool> {
    match key.code {
        KeyCode::Esc => {
            app.mode = Mode::Normal;
            app.input_buffer.clear();
            app.search.clear();
            app.load_day_entries();
        }
        KeyCode::Enter => {
            app.mode = Mode::Normal;
            let query = std::mem::take(&mut app.input_buffer);
            if query.is_empty() {
                app.load_day_entries();
            } else {
                // Results are already live; committing just leaves input mode.
                app.run_search(&query);
            }
        }
        KeyCode::Backspace => {
            app.input_buffer.pop();
            let q = app.input_buffer.clone();
            app.run_search(&q);
        }
        KeyCode::Char(c)
            if key.modifiers == KeyModifiers::NONE || key.modifiers == KeyModifiers::SHIFT =>
        {
            app.input_buffer.push(c);
            let q = app.input_buffer.clone();
            app.run_search(&q);
        }
        _ => {}
    }
    Ok(false)
}

// ── Popup helpers ──────────────────────────────────────────────────────────

/// Create a centered rectangle of given dimensions (percentage of parent).
fn centered_rect(percent_x: u16, height: u16, r: Rect) -> Rect {
    let w = r.width * percent_x / 100;
    let h = height.min(r.height);
    let x = r.x + (r.width.saturating_sub(w)) / 2;
    let y = r.y + (r.height.saturating_sub(h)) / 2;
    Rect {
        x,
        y,
        width: w,
        height: h,
    }
}

// ── Render ─────────────────────────────────────────────────────────────────

/// Draw one frame; also records the panel heights used for scrolling.
fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();

    // ── Main layout ──
    let vertical = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]);
    let [title_area, main_area] = vertical.areas(area);

    let horizontal = Layout::horizontal([Constraint::Length(24), Constraint::Fill(1)]);
    let [date_area, entry_area] = horizontal.areas(main_area);

    // ── Title ──
    let today = Local::now().format("%Y-%m-%d").to_string();
    let mode_str = match &app.mode {
        Mode::Adding => Span::styled(" ADDING", Style::new().green().bold()),
        Mode::Editing(_) => Span::styled(" EDITING", Style::new().yellow().bold()),
        Mode::Searching => Span::styled(" SEARCHING", Style::new().magenta().bold()),
        Mode::ConfirmDelete(_) => Span::styled(" DELETING", Style::new().red().bold()),
        Mode::Normal => Span::raw(""),
    };
    let mut title_spans: Vec<Span> = vec![
        Span::styled(" Journal — ", Style::new().bold()),
        Span::styled(today, Style::new().cyan()),
        mode_str,
    ];
    if app.search_active && !app.search.is_empty() {
        title_spans.push(Span::styled(
            format!(" \"{}\"", app.search),
            Style::new().magenta(),
        ));
    }
    if let Some(msg) = &app.status {
        title_spans.push(Span::styled(format!(" ⚠ {msg}"), Style::new().red().bold()));
    }
    let title_left = Line::from(title_spans);
    let hints_right = Line::from(vec![
        " a:Add ".into(),
        "e:Edit ".dim(),
        "d:Delete ".dim(),
        "s:Search ".dim(),
        "↑↓:Nav ".dim(),
        "q:Quit ".dim(),
    ]);
    frame.render_widget(Paragraph::new(title_left), title_area);
    frame.render_widget(Paragraph::new(hints_right).right_aligned(), title_area);

    // ── Dates ──
    let date_block = if app.active_panel == 0 {
        Block::bordered()
            .title(" Dates ")
            .border_style(Style::new().fg(Color::Cyan))
    } else {
        Block::bordered().title(" Dates ")
    };
    // Measure the real interior so scrolling works for any terminal size.
    let date_inner = date_block.inner(date_area);
    app.date_view_h = date_inner.height as usize;
    let start = app.date_scroll.min(app.dates.len());
    let end = (app.date_scroll + app.date_view_h).min(app.dates.len());
    let visible_slice = &app.dates[start..end];
    let date_items: Vec<ListItem> = visible_slice
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let global_idx = start + i;
            let text = format!("  {}", d.format("%Y-%m-%d"));
            if global_idx == app.selected_date_idx {
                ListItem::from(text).style(Style::new().bg(Color::Rgb(40, 40, 50)))
            } else {
                ListItem::from(text)
            }
        })
        .collect();
    frame.render_widget(List::new(date_items).block(date_block), date_area);

    // ── Entries ──
    let entry_block = if app.active_panel == 1 {
        Block::bordered()
            .title(format!(" Entries ({}) ", app.entries.len()))
            .border_style(Style::new().fg(Color::Cyan))
    } else {
        Block::bordered().title(format!(" Entries ({}) ", app.entries.len()))
    };
    let entry_inner = entry_block.inner(entry_area);
    app.entry_view_h = entry_inner.height as usize;
    let entry_text = build_entry_text(app);
    let entry_paragraph = Paragraph::new(entry_text)
        .block(entry_block)
        .wrap(Wrap { trim: false })
        .scroll((app.entry_scroll as u16, 0));
    frame.render_widget(entry_paragraph, entry_area);

    // ── Overlays ──
    match &app.mode {
        Mode::Adding => render_input_popup(frame, area, app, "New Entry"),
        Mode::Editing(_) => render_input_popup(frame, area, app, "Edit Entry"),
        Mode::ConfirmDelete(idx) => render_delete_popup(frame, area, app, *idx),
        _ => {}
    }
}

fn render_input_popup(frame: &mut Frame, area: Rect, app: &App, title: &str) {
    // Popup: 70% width, dynamic height
    let n_lines = app.input_buffer.lines().count().max(1);
    let popup_h = (n_lines as u16 + 4).min(area.height.saturating_sub(4));
    let popup = centered_rect(70, popup_h, area);

    frame.render_widget(Clear, popup);

    let block = Block::bordered()
        .title(format!(" {} ", title))
        .border_style(Style::new().fg(Color::Cyan));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    // Padding inside: 1 line top/bottom padding
    let padded = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .split(inner);
    let text_rect = Layout::horizontal([
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .split(padded[1])[1];
    let hint_rect = padded[2];

    // Show input buffer
    let text = if app.input_buffer.is_empty() {
        Text::from(Line::from("Start typing…".dim()))
    } else {
        let lines: Vec<Line> = app
            .input_buffer
            .lines()
            .map(|l| Line::from(l.to_string()))
            .collect();
        Text::from(lines)
    };
    let scroll = n_lines.saturating_sub(text_rect.height as usize) as u16;
    frame.render_widget(Paragraph::new(text).scroll((scroll, 0)), text_rect);

    frame.render_widget(
        Paragraph::new(" Enter:newline  Enter+Enter:save  Esc:cancel ")
            .dim()
            .centered(),
        hint_rect,
    );
}

fn render_delete_popup(frame: &mut Frame, area: Rect, app: &App, idx: usize) {
    let popup = centered_rect(50, 10, area);
    frame.render_widget(Clear, popup);

    let block = Block::bordered()
        .title(" ⚠ Delete Entry ")
        .border_style(Style::new().fg(Color::Red));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    // Padding: 1 top, fill middle, hint bar at bottom
    let padded = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .split(inner);
    let content_rect = Layout::horizontal([
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .split(padded[1])[1];
    let hint_rect = Layout::horizontal([
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .split(padded[2])[1];

    let Some(entry) = app.entries.get(idx) else {
        return;
    };
    let truncated = entry.body.chars().count() > 100;
    let preview: String = entry.body.chars().take(100).collect();
    let display_body = if truncated {
        format!("{preview}…")
    } else {
        preview
    };

    let mut text_lines: Vec<Line> = vec![
        Line::from(vec![Span::styled(
            entry.date.format("%Y-%m-%d %H:%M").to_string(),
            Style::new().bold(),
        )]),
        Line::from(""),
        Line::from(display_body).italic().dim(),
        Line::from(""),
    ];

    let yes_style = if app.delete_confirm_yes {
        Style::new().white().on_red()
    } else {
        Style::new().white().dim()
    };
    let no_style = if !app.delete_confirm_yes {
        Style::new().white().on_red()
    } else {
        Style::new().white().dim()
    };

    text_lines.push(Line::from(vec![
        Span::styled(" Yes ", yes_style),
        "    ".into(),
        Span::styled(" No ", no_style),
    ]));

    frame.render_widget(
        Paragraph::new(Text::from(text_lines)).centered(),
        content_rect,
    );
    frame.render_widget(
        Paragraph::new("←/→ pick  Enter confirm  Esc cancel")
            .dim()
            .centered(),
        hint_rect,
    );
}

/// Build the case-insensitive highlight spans for one line.
///
/// For each character we remember which byte range of the *original* text it
/// lowered to, so highlighting stays correct even when lowercasing changes
/// the byte length (e.g. `İ` → `i̇`) — and can never slice mid-character.
fn highlight_line(text: &str, query_lower: &str, base_style: Style) -> Line<'static> {
    if query_lower.is_empty() {
        return Line::styled(text.to_owned(), base_style);
    }

    let mut lower = String::with_capacity(text.len());
    let mut orig_range: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (i, ch) in text.char_indices() {
        let before = lower.len();
        lower.extend(ch.to_lowercase());
        for _ in before..lower.len() {
            orig_range.push((i, i + ch.len_utf8()));
        }
    }

    let match_style = base_style.fg(Color::Yellow).add_modifier(Modifier::BOLD);

    let mut spans: Vec<Span> = Vec::new();
    let mut last = 0;
    for (idx, _) in lower.match_indices(query_lower) {
        let (start, _) = orig_range[idx];
        let (_, end) = orig_range[idx + query_lower.len() - 1];
        if start > last {
            spans.push(Span::styled(text[last..start].to_owned(), base_style));
        }
        spans.push(Span::styled(text[start..end].to_owned(), match_style));
        last = end;
    }
    if last < text.len() {
        spans.push(Span::styled(text[last..].to_owned(), base_style));
    }
    Line::from(spans)
}

/// Collect all entries into stylable text for the entry panel.
fn build_entry_text(app: &App) -> Text<'static> {
    let highlight = (!app.search.is_empty()).then(|| app.search.to_lowercase());

    if app.entries.is_empty() {
        if matches!(app.mode, Mode::Searching) {
            Text::from(vec![Line::from(""), Line::from("  Type to search…".dim())])
        } else if app.search_active {
            Text::from(vec![
                Line::from(""),
                Line::from(format!("  No matches for \"{}\".", app.search).dim()),
                Line::from(""),
                Line::from("  Press Esc to leave search.".dim()),
            ])
        } else {
            Text::from(vec![
                Line::from(""),
                Line::from("  No entries for this date.".dim()),
                Line::from(""),
                Line::from("  Press 'a' to add one.".dim()),
            ])
        }
    } else {
        let selected = Style::new().bg(Color::Rgb(50, 50, 40));
        let normal = Style::new();
        let mut lines: Vec<Line> = vec![];

        for (ei, entry) in app.entries.iter().enumerate() {
            let style = if ei == app.selected_entry_idx {
                selected
            } else {
                normal
            };

            lines.push(Line::styled(
                format!(
                    "── {}  {}/{}",
                    entry.date.format("%H:%M"),
                    ei + 1,
                    app.entries.len()
                ),
                style,
            ));

            if let Some(q) = &highlight {
                for body_line in entry.body.lines() {
                    let text = format!("   {}", body_line);
                    lines.push(highlight_line(&text, q, style));
                }
            } else {
                for body_line in entry.body.lines() {
                    lines.push(Line::styled(format!("   {}", body_line), style));
                }
            }
            lines.push(Line::styled("", style));
        }
        Text::from(lines)
    }
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Collect the text of all spans that carry the highlight style.
    fn highlighted(line: &Line) -> String {
        line.spans
            .iter()
            .filter(|s| s.style.fg == Some(Color::Yellow))
            .map(|s| s.content.to_string())
            .collect()
    }

    #[test]
    fn test_highlight_ascii() {
        let line = highlight_line("   Learned Rust today", "rust", Style::new());
        assert_eq!(highlighted(&line), "Rust");
        // The full line is preserved across all spans.
        let joined: String = line.spans.iter().map(|s| s.content.to_string()).collect();
        assert_eq!(joined, "   Learned Rust today");
    }

    #[test]
    fn test_highlight_umlaute() {
        let line = highlight_line(
            "   Café besucht",
            "CAFÉ".to_lowercase().as_str(),
            Style::new(),
        );
        assert_eq!(highlighted(&line), "Café");
    }

    #[test]
    fn test_highlight_multibyte_case_change_no_panic() {
        // `İ` (2 bytes) lowercases to `i̇` (3 bytes); must not panic or cut
        // characters in half.
        let line = highlight_line("İstanbul", "i̇", Style::new());
        let joined: String = line.spans.iter().map(|s| s.content.to_string()).collect();
        assert_eq!(joined, "İstanbul");
        assert_eq!(highlighted(&line), "İ");
    }

    #[test]
    fn test_highlight_no_query_is_plain() {
        let line = highlight_line("Hello", "", Style::new());
        assert!(highlighted(&line).is_empty());
        assert_eq!(line.spans[0].content, "Hello");
    }
}
