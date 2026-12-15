//! Markdown note storage.
//!
//! Each day is one file at `YYYY/MM/YYYY-MM-DD.md` inside the notes repo:
//!
//! ```markdown
//! # 2026-12-15 Tuesday
//!
//! ## 09:14 #work
//!
//! Investigated retry behaviour.
//!
//! ## 10:02 [todo] #home
//!
//! Call the dentist.
//! ```
//!
//! Entries are only ever appended, so hand edits made with `dvlg edit` are kept.

use chrono::{Datelike, Duration, NaiveDate};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Kind {
    Note,
    Todo,
    Done,
    Idea,
    Til,
    Decision,
}

impl Kind {
    pub fn marker(self) -> Option<&'static str> {
        match self {
            Kind::Note => None,
            Kind::Todo => Some("todo"),
            Kind::Done => Some("done"),
            Kind::Idea => Some("idea"),
            Kind::Til => Some("til"),
            Kind::Decision => Some("decision"),
        }
    }

    pub fn from_marker(marker: &str) -> Option<Kind> {
        match marker.to_ascii_lowercase().as_str() {
            "todo" => Some(Kind::Todo),
            "done" => Some(Kind::Done),
            "idea" => Some(Kind::Idea),
            "til" => Some(Kind::Til),
            "decision" => Some(Kind::Decision),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub time: Option<String>,
    pub kind: Kind,
    pub tags: Vec<String>,
    /// Heading words that are not a time, kind or tag.
    pub title: String,
    pub body: String,
    /// 0-based line index of the entry's `## ` heading.
    pub line: usize,
}

impl Entry {
    /// Title and body joined into one line, for compact listings.
    pub fn summary(&self) -> String {
        let text = [self.title.as_str(), self.body.as_str()]
            .iter()
            .filter(|part| !part.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        let tag = tag.trim_start_matches('#');
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    pub fn format_line(&self) -> String {
        let mut out = self.time.clone().unwrap_or_else(|| "--:--".to_string());
        if let Some(marker) = self.kind.marker() {
            out.push_str(&format!(" [{marker}]"));
        }
        out.push(' ');
        out.push_str(&self.summary());
        for tag in &self.tags {
            out.push_str(&format!(" #{tag}"));
        }
        out
    }
}

pub fn day_path(root: &Path, date: NaiveDate) -> PathBuf {
    root.join(format!("{:04}", date.year()))
        .join(format!("{:02}", date.month()))
        .join(format!("{}.md", date.format("%Y-%m-%d")))
}

pub fn day_header(date: NaiveDate) -> String {
    format!("# {}\n", date.format("%Y-%m-%d %A"))
}

/// Make sure the day file exists, creating it with a header if needed.
pub fn ensure_day_file(root: &Path, date: NaiveDate) -> Result<PathBuf, String> {
    let path = day_path(root, date);
    if !path.exists() {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Failed to create {}: {err}", parent.display()))?;
        }
        fs::write(&path, day_header(date))
            .map_err(|err| format!("Failed to write {}: {err}", path.display()))?;
    }
    Ok(path)
}

pub fn normalize_tag(tag: &str) -> String {
    tag.trim().trim_start_matches('#').replace(char::is_whitespace, "-")
}

pub fn render_entry(time: &str, kind: Kind, tags: &[String], body: &str) -> String {
    let mut heading = format!("## {time}");
    if let Some(marker) = kind.marker() {
        heading.push_str(&format!(" [{marker}]"));
    }
    for tag in tags {
        let tag = normalize_tag(tag);
        if !tag.is_empty() {
            heading.push_str(&format!(" #{tag}"));
        }
    }
    format!("{heading}\n\n{}\n", body.trim())
}

/// Append an entry to the day's file. Returns the file path.
pub fn append_entry(root: &Path, date: NaiveDate, entry: &str) -> Result<PathBuf, String> {
    let path = ensure_day_file(root, date)?;
    let mut contents = fs::read_to_string(&path)
        .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
    if !contents.ends_with('\n') {
        contents.push('\n');
    }
    contents.push('\n');
    contents.push_str(entry);
    fs::write(&path, contents)
        .map_err(|err| format!("Failed to write {}: {err}", path.display()))?;
    Ok(path)
}

fn is_time(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && bytes[..2].iter().all(u8::is_ascii_digit)
        && bytes[3..].iter().all(u8::is_ascii_digit)
}

fn parse_heading(text: &str, line: usize) -> Entry {
    let mut entry = Entry {
        time: None,
        kind: Kind::Note,
        tags: Vec::new(),
        title: String::new(),
        body: String::new(),
        line,
    };
    let mut title = Vec::new();
    for (index, token) in text.split_whitespace().enumerate() {
        if index == 0 && is_time(token) {
            entry.time = Some(token.to_string());
            continue;
        }
        if entry.kind == Kind::Note {
            if let Some(kind) = token
                .strip_prefix('[')
                .and_then(|t| t.strip_suffix(']'))
                .and_then(Kind::from_marker)
            {
                entry.kind = kind;
                continue;
            }
        }
        if token.len() > 1 && token.starts_with('#') {
            entry.tags.push(token[1..].to_string());
            continue;
        }
        title.push(token);
    }
    entry.title = title.join(" ");
    entry
}

/// Parse the entries of one day file. Text before the first `## ` heading is ignored.
pub fn parse_day(contents: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut body: Vec<&str> = Vec::new();
    let mut in_fence = false;

    let flush = |entries: &mut Vec<Entry>, body: &mut Vec<&str>| {
        if let Some(last) = entries.last_mut() {
            last.body = body.join("\n").trim().to_string();
        }
        body.clear();
    };

    for (index, line) in contents.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence {
            if let Some(rest) = line.strip_prefix("## ") {
                flush(&mut entries, &mut body);
                entries.push(parse_heading(rest, index));
                continue;
            }
        }
        body.push(line);
    }
    flush(&mut entries, &mut body);
    entries
}

/// Change `[todo]` to `[done]` on the heading at `line`.
pub fn mark_done(contents: &str, line: usize) -> Result<String, String> {
    let mut lines: Vec<String> = contents.lines().map(str::to_string).collect();
    let heading = lines
        .get_mut(line)
        .ok_or_else(|| "Entry not found".to_string())?;
    if !heading.contains("[todo]") {
        return Err("That entry is not an open todo".to_string());
    }
    *heading = heading.replacen("[todo]", "[done]", 1);
    let mut out = lines.join("\n");
    if contents.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// All day files in the repo, sorted by date.
pub fn all_days(root: &Path) -> Vec<(NaiveDate, PathBuf)> {
    let mut days: Vec<(NaiveDate, PathBuf)> = WalkDir::new(root)
        .into_iter()
        .filter_entry(|entry| entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('.'))
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            let path = entry.into_path();
            if path.extension()? != "md" {
                return None;
            }
            let date = NaiveDate::parse_from_str(path.file_stem()?.to_str()?, "%Y-%m-%d").ok()?;
            Some((date, path))
        })
        .collect();
    days.sort();
    days
}

/// Parse `today`, `yesterday`, `-N` (N days ago) or `YYYY-MM-DD`.
pub fn parse_date(input: &str, today: NaiveDate) -> Result<NaiveDate, String> {
    match input.trim().to_ascii_lowercase().as_str() {
        "today" => return Ok(today),
        "yesterday" => return Ok(today - Duration::days(1)),
        _ => {}
    }
    if let Some(days) = input.strip_prefix('-').and_then(|n| n.parse::<i64>().ok()) {
        return Ok(today - Duration::days(days));
    }
    NaiveDate::parse_from_str(input.trim(), "%Y-%m-%d").map_err(|_| {
        format!("Invalid date '{input}'. Use today, yesterday, -N (days ago) or YYYY-MM-DD.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# 2026-12-15 Tuesday\n\n## 09:14 #work #azure\n\nInvestigated retry behaviour.\nSecond line.\n\n## 10:02 [todo] #home\n\nCall the dentist.\n\n## Hand-written heading\n\n```\n## not a heading\n```\n";

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn parses_entries() {
        let entries = parse_day(SAMPLE);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].time.as_deref(), Some("09:14"));
        assert_eq!(entries[0].tags, vec!["work", "azure"]);
        assert_eq!(entries[0].body, "Investigated retry behaviour.\nSecond line.");
        assert_eq!(entries[1].kind, Kind::Todo);
        assert!(entries[1].has_tag("#HOME"));
        assert_eq!(entries[2].time, None);
        assert_eq!(entries[2].title, "Hand-written heading");
        assert!(entries[2].body.contains("## not a heading"));
    }

    #[test]
    fn renders_and_round_trips() {
        let text = render_entry("08:00", Kind::Idea, &["#side project".to_string()], "  Build a thing  ");
        assert_eq!(text, "## 08:00 [idea] #side-project\n\nBuild a thing\n");
        let parsed = parse_day(&text);
        assert_eq!(parsed[0].kind, Kind::Idea);
        assert_eq!(parsed[0].tags, vec!["side-project"]);
        assert_eq!(parsed[0].body, "Build a thing");
    }

    #[test]
    fn marks_todo_done() {
        let entries = parse_day(SAMPLE);
        let updated = mark_done(SAMPLE, entries[1].line).unwrap();
        assert_eq!(parse_day(&updated)[1].kind, Kind::Done);
        assert!(mark_done(&updated, entries[1].line).is_err());
        assert!(updated.ends_with('\n'));
    }

    #[test]
    fn appends_to_day_file() {
        let temp = tempfile::TempDir::new().unwrap();
        let day = date("2026-12-15");
        append_entry(temp.path(), day, &render_entry("09:00", Kind::Note, &[], "one")).unwrap();
        let path = append_entry(temp.path(), day, &render_entry("10:00", Kind::Note, &[], "two")).unwrap();
        assert!(path.ends_with("2026/12/2026-12-15.md"));
        let contents = fs::read_to_string(&path).unwrap();
        assert!(contents.starts_with("# 2026-12-15 Tuesday\n\n## 09:00"));
        assert_eq!(parse_day(&contents).len(), 2);
        assert_eq!(all_days(temp.path()), vec![(day, path)]);
    }

    #[test]
    fn parses_dates() {
        let today = date("2026-12-15");
        assert_eq!(parse_date("today", today).unwrap(), today);
        assert_eq!(parse_date("yesterday", today).unwrap(), date("2026-12-14"));
        assert_eq!(parse_date("-7", today).unwrap(), date("2026-12-08"));
        assert_eq!(parse_date("2026-01-02", today).unwrap(), date("2026-01-02"));
        assert!(parse_date("tomorrowish", today).is_err());
    }
}
