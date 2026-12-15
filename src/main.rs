mod config;
mod git;
mod github;
mod notes;

use chrono::{Datelike, Duration, Local, NaiveDate};
use clap::{Parser, Subcommand};
use config::{Config, expand_home};
use notes::{Entry, Kind};
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser, Debug)]
#[command(
    name = "dvlg",
    version,
    about = "Daily notes in Markdown, synced to a private Git repo"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Set up notes (asks a few questions; flags skip them)
    #[command(alias = "init")]
    Setup {
        /// Where to keep the notes repo [default: ~/.local/share/dvlg/notes]
        #[arg(long)]
        path: Option<String>,
        /// Git remote URL of an existing (private) repo
        #[arg(long, conflicts_with_all = ["github", "local"])]
        remote: Option<String>,
        /// Use (or create) the private GitHub repo NAME or OWNER/NAME via `gh`
        #[arg(long, value_name = "NAME", conflicts_with = "local")]
        github: Option<String>,
        /// Keep notes on this machine only, without asking questions
        #[arg(long)]
        local: bool,
    },
    /// Add a note (opens your editor when no text is given; reads stdin when piped)
    Add {
        /// Note text; quotes are optional
        text: Vec<String>,
        /// Tag the note (repeatable)
        #[arg(short, long = "tag")]
        tags: Vec<String>,
        /// Kind of note
        #[arg(short, long, value_enum, default_value_t = Kind::Note)]
        kind: Kind,
    },
    /// Show today's notes
    Today,
    /// Show notes for one day: today, yesterday, -N (days ago) or YYYY-MM-DD
    Show {
        #[arg(default_value = "today")]
        date: String,
        /// Print the Markdown file as-is
        #[arg(long)]
        raw: bool,
    },
    /// Open a day's Markdown file in your editor
    Edit {
        #[arg(default_value = "today")]
        date: String,
    },
    /// List notes from recent days [default: last 7 days]
    List {
        #[command(flatten)]
        range: RangeArgs,
        /// Only notes with this tag
        #[arg(short, long)]
        tag: Option<String>,
        /// Only notes of this kind
        #[arg(short, long, value_enum)]
        kind: Option<Kind>,
    },
    /// Search all notes (case-insensitive)
    Search { term: String },
    /// List open todos with their IDs
    Todo,
    /// Mark a todo as done, by the ID shown in `dvlg todo`
    Done { id: String },
    /// Print notes for a period as one Markdown document [default: last 7 days]
    Export {
        #[command(flatten)]
        range: RangeArgs,
    },
    /// Commit local changes, pull and push the notes repo
    #[command(alias = "push")]
    Sync,
    /// Print a shell completion script (bash, zsh, fish, ...)
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Show or change settings
    Config {
        #[command(subcommand)]
        action: ConfigCommand,
    },
}

#[derive(clap::Args, Debug)]
struct RangeArgs {
    /// This calendar week (Monday to today)
    #[arg(long, conflicts_with_all = ["month", "days"])]
    week: bool,
    /// This calendar month
    #[arg(long, conflicts_with = "days")]
    month: bool,
    /// The last N days, including today
    #[arg(long)]
    days: Option<u32>,
}

impl RangeArgs {
    fn start(&self, today: NaiveDate) -> NaiveDate {
        if self.week {
            today - Duration::days(today.weekday().num_days_from_monday() as i64)
        } else if self.month {
            today.with_day(1).unwrap_or(today)
        } else {
            let days = self.days.unwrap_or(7).max(1);
            today - Duration::days(days as i64 - 1)
        }
    }
}

#[derive(Subcommand, Debug)]
enum ConfigCommand {
    /// Print the config file
    Show,
    /// Change settings; pass an empty string to clear a value
    Set {
        #[arg(long)]
        path: Option<String>,
        #[arg(long)]
        remote: Option<String>,
        #[arg(long)]
        auto_commit: Option<bool>,
        #[arg(long)]
        auto_push: Option<bool>,
        #[arg(long)]
        editor: Option<String>,
    },
}

fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli) {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<(), String> {
    // Completions must work even with a broken or missing config.
    let config = if matches!(cli.command, Commands::Completions { .. }) {
        Config::default()
    } else {
        Config::load()?
    };
    let today = Local::now().date_naive();

    match cli.command {
        Commands::Setup { path, remote, github, local } => {
            setup(config, SetupArgs { path, remote, github, local })
        }
        Commands::Add { text, tags, kind } => {
            let root = config.notes_root()?;
            let body = read_note_text(&config, text)?;
            let time = Local::now().format("%H:%M").to_string();
            let entry = notes::render_entry(&time, kind, &tags, &body);
            let path = notes::append_entry(&root, today, &entry)?;
            println!("Added to {}", path.display());
            let first_line = body.lines().next().unwrap_or_default();
            after_change(&config, &root, &format!("note: {first_line}"))
        }
        Commands::Today => show_day(&config.notes_root()?, today, false),
        Commands::Show { date, raw } => {
            show_day(&config.notes_root()?, notes::parse_date(&date, today)?, raw)
        }
        Commands::Edit { date } => {
            let root = config.notes_root()?;
            let date = notes::parse_date(&date, today)?;
            let path = notes::ensure_day_file(&root, date)?;
            open_editor(&config, &path)?;
            after_change(&config, &root, &format!("edit: {date}"))
        }
        Commands::List { range, tag, kind } => {
            let root = config.notes_root()?;
            let start = range.start(today);
            let mut found = false;
            for (date, path) in notes::all_days(&root) {
                if date < start || date > today {
                    continue;
                }
                for entry in load_entries(&path)? {
                    if tag.as_deref().is_some_and(|t| !entry.has_tag(t)) {
                        continue;
                    }
                    if kind.is_some_and(|k| k != entry.kind) {
                        continue;
                    }
                    println!("{date} {}", entry.format_line());
                    found = true;
                }
            }
            if !found {
                println!("No notes found.");
            }
            Ok(())
        }
        Commands::Search { term } => {
            let root = config.notes_root()?;
            let needle = term.to_lowercase();
            let mut found = false;
            for (date, path) in notes::all_days(&root) {
                for entry in load_entries(&path)? {
                    let haystack =
                        format!("{} {} {}", entry.title, entry.body, entry.tags.join(" "));
                    if haystack.to_lowercase().contains(&needle) {
                        println!("{date} {}", entry.format_line());
                        found = true;
                    }
                }
            }
            if !found {
                println!("No matches for '{term}'.");
            }
            Ok(())
        }
        Commands::Todo => {
            let root = config.notes_root()?;
            let mut found = false;
            for (date, path) in notes::all_days(&root) {
                for (index, entry) in load_entries(&path)?.iter().enumerate() {
                    if entry.kind == Kind::Todo {
                        let mut line = format!("{date}:{}  {}", index + 1, entry.summary());
                        for tag in &entry.tags {
                            line.push_str(&format!(" #{tag}"));
                        }
                        println!("{line}");
                        found = true;
                    }
                }
            }
            if !found {
                println!("No open todos.");
            }
            Ok(())
        }
        Commands::Done { id } => {
            let root = config.notes_root()?;
            let (date, index) = parse_todo_id(&id)?;
            let path = notes::day_path(&root, date);
            let contents = fs::read_to_string(&path)
                .map_err(|_| format!("No notes for {date}"))?;
            let entries = notes::parse_day(&contents);
            let entry = index
                .checked_sub(1)
                .and_then(|i| entries.get(i))
                .ok_or_else(|| format!("No entry {id}. Run `dvlg todo` to see IDs."))?;
            let updated = notes::mark_done(&contents, entry.line)?;
            fs::write(&path, updated)
                .map_err(|err| format!("Failed to write {}: {err}", path.display()))?;
            println!("Done: {}", entry.summary());
            after_change(&config, &root, &format!("done: {}", entry.summary()))
        }
        Commands::Export { range } => {
            let root = config.notes_root()?;
            let start = range.start(today);
            let mut first = true;
            for (date, path) in notes::all_days(&root) {
                if date < start || date > today {
                    continue;
                }
                let contents = fs::read_to_string(&path)
                    .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
                if !first {
                    println!();
                }
                print!("{}", contents.trim_end());
                println!();
                first = false;
            }
            if first {
                println!("No notes found.");
            }
            Ok(())
        }
        Commands::Sync => {
            let root = config.notes_root()?;
            git::sync(&root)?;
            println!("Synced {}", root.display());
            Ok(())
        }
        Commands::Completions { shell } => {
            use clap::CommandFactory;
            clap_complete::generate(shell, &mut Cli::command(), "dvlg", &mut std::io::stdout());
            Ok(())
        }
        Commands::Config { action } => match action {
            ConfigCommand::Show => {
                println!("# {}", config::config_path()?.display());
                print!(
                    "{}",
                    serde_yaml::to_string(&config).map_err(|err| err.to_string())?
                );
                Ok(())
            }
            ConfigCommand::Set {
                path,
                remote,
                auto_commit,
                auto_push,
                editor,
            } => {
                let mut config = config;
                if let Some(path) = path {
                    config.notes_path = non_empty(path);
                }
                if let Some(remote) = remote {
                    config.remote = non_empty(remote);
                    if let (Some(url), Ok(root)) = (&config.remote, config.notes_root()) {
                        git::set_remote(&root, url)?;
                    }
                }
                if let Some(value) = auto_commit {
                    config.auto_commit = Some(value);
                }
                if let Some(value) = auto_push {
                    config.auto_push = Some(value);
                }
                if let Some(editor) = editor {
                    config.editor = non_empty(editor);
                }
                let path = config.save()?;
                println!("Updated {}", path.display());
                Ok(())
            }
        },
    }
}

fn non_empty(value: String) -> Option<String> {
    if value.trim().is_empty() { None } else { Some(value) }
}

fn load_entries(path: &Path) -> Result<Vec<Entry>, String> {
    let contents = fs::read_to_string(path)
        .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
    Ok(notes::parse_day(&contents))
}

fn parse_todo_id(id: &str) -> Result<(NaiveDate, usize), String> {
    let invalid = || format!("Invalid todo ID '{id}'. Expected YYYY-MM-DD:N, as shown by `dvlg todo`.");
    let (date, index) = id.rsplit_once(':').ok_or_else(invalid)?;
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| invalid())?;
    let index = index.parse::<usize>().map_err(|_| invalid())?;
    Ok((date, index))
}

fn show_day(root: &Path, date: NaiveDate, raw: bool) -> Result<(), String> {
    let path = notes::day_path(root, date);
    if !path.exists() {
        println!("No notes for {}.", date.format("%Y-%m-%d %A"));
        return Ok(());
    }
    let contents = fs::read_to_string(&path)
        .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
    if raw {
        print!("{contents}");
        return Ok(());
    }
    println!("{}", date.format("%Y-%m-%d %A"));
    for entry in notes::parse_day(&contents) {
        let mut heading = entry.time.clone().unwrap_or_else(|| "--:--".to_string());
        if let Some(marker) = entry.kind.marker() {
            heading.push_str(&format!(" [{marker}]"));
        }
        if !entry.title.is_empty() {
            heading.push_str(&format!(" {}", entry.title));
        }
        for tag in &entry.tags {
            heading.push_str(&format!(" #{tag}"));
        }
        println!("\n{heading}");
        for line in entry.body.lines() {
            println!("  {line}");
        }
    }
    Ok(())
}

/// Commit (and optionally push) after a change, according to the config.
fn after_change(config: &Config, root: &Path, message: &str) -> Result<(), String> {
    if !config.auto_commit() {
        return Ok(());
    }
    git::commit_all(root, message)?;
    if config.auto_push() {
        if let Err(err) = git::sync(root) {
            eprintln!("warning: saved locally but sync failed: {err}");
        }
    }
    Ok(())
}

fn editor_command(config: &Config) -> String {
    let fallback = if cfg!(windows) { "notepad" } else { "nano" };
    config
        .editor
        .clone()
        .or_else(|| std::env::var("VISUAL").ok().filter(|v| !v.is_empty()))
        .or_else(|| std::env::var("EDITOR").ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| fallback.to_string())
}

/// Run the editor through the system shell, so editors with arguments
/// (e.g. "code --wait") work.
#[cfg(not(windows))]
fn editor_process(editor: &str, path: &Path) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(format!("{editor} \"$1\"")).arg("sh").arg(path);
    command
}

#[cfg(windows)]
fn editor_process(editor: &str, path: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    // `cmd /S /C "..."` strips only the outer quotes, so the editor string is
    // used exactly as configured (quote it yourself if its path has spaces).
    let mut command = Command::new("cmd");
    command.raw_arg(format!("/S /C \"{editor} \"{}\"\"", path.display()));
    command
}

fn open_editor(config: &Config, path: &Path) -> Result<(), String> {
    let editor = editor_command(config);
    let status = editor_process(&editor, path)
        .status()
        .map_err(|err| format!("Failed to start editor '{editor}': {err}"))?;
    if !status.success() {
        return Err(format!("Editor '{editor}' exited with {status}"));
    }
    Ok(())
}

fn read_note_text(config: &Config, words: Vec<String>) -> Result<String, String> {
    let text = if !words.is_empty() {
        words.join(" ")
    } else if !std::io::stdin().is_terminal() {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|err| format!("Failed to read stdin: {err}"))?;
        buffer
    } else {
        let path = std::env::temp_dir().join(format!("dvlg-note-{}.md", std::process::id()));
        fs::write(&path, "")
            .map_err(|err| format!("Failed to create {}: {err}", path.display()))?;
        let result = open_editor(config, &path).and_then(|_| {
            fs::read_to_string(&path).map_err(|err| format!("Failed to read note: {err}"))
        });
        let _ = fs::remove_file(&path);
        result?
    };
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("Empty note; nothing added.".to_string());
    }
    Ok(text)
}

struct SetupArgs {
    path: Option<String>,
    remote: Option<String>,
    github: Option<String>,
    local: bool,
}

fn prompt(question: &str, default: &str) -> Result<String, String> {
    use std::io::Write;
    if default.is_empty() {
        print!("{question}: ");
    } else {
        print!("{question} [{default}]: ");
    }
    std::io::stdout().flush().map_err(|err| err.to_string())?;
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|err| format!("Failed to read answer: {err}"))?;
    let answer = answer.trim();
    Ok(if answer.is_empty() { default.to_string() } else { answer.to_string() })
}

fn confirm(question: &str, default_yes: bool) -> Result<bool, String> {
    let answer = prompt(question, if default_yes { "Y/n" } else { "y/N" })?;
    Ok(match answer.to_ascii_lowercase().as_str() {
        "y" | "yes" => true,
        "n" | "no" => false,
        _ => default_yes,
    })
}

fn setup(mut config: Config, args: SetupArgs) -> Result<(), String> {
    let SetupArgs { path, mut remote, mut github, local } = args;
    let interactive = path.is_none()
        && remote.is_none()
        && github.is_none()
        && !local
        && std::io::stdin().is_terminal();

    let root: PathBuf = match path {
        Some(path) => expand_home(&path),
        None if interactive => {
            println!("Setting up dvlg. Press Enter to accept the [default].\n");
            let default_root = config::default_notes_path()?;
            expand_home(&prompt("Where should notes be stored?", &default_root.to_string_lossy())?)
        }
        None => config::default_notes_path()?,
    };
    let root = if root.is_absolute() {
        root
    } else {
        std::env::current_dir().map_err(|err| err.to_string())?.join(root)
    };

    let mut auto_push = None;
    if interactive && confirm("Sync notes to a private GitHub repo?", true)? {
        github = Some(prompt("GitHub repo name", "dvlg-notes")?);
        auto_push = Some(confirm("Push to GitHub automatically after every note?", true)?);
    }

    if let Some(name) = github {
        let repo = github::connect(&name, std::io::stdin().is_terminal())?;
        if repo.created {
            println!("Created private GitHub repo {}", repo.full_name);
        } else {
            println!("Using existing GitHub repo {}", repo.full_name);
        }
        remote = Some(repo.url);
    }

    if root.join(".git").exists() {
        if let Some(url) = &remote {
            git::set_remote(&root, url)?;
        }
        println!("Using existing notes repo at {}", root.display());
    } else {
        let is_empty_dir = fs::read_dir(&root).map(|mut d| d.next().is_none()).unwrap_or(true);
        let remote_has_content = match &remote {
            Some(url) => !git::run("git", &["ls-remote", "--heads", url])?.is_empty(),
            None => false,
        };
        if remote_has_content {
            if !is_empty_dir {
                return Err(format!(
                    "{} is not empty. Pick an empty folder with --path to clone into.",
                    root.display()
                ));
            }
            let url = remote.as_deref().unwrap_or_default();
            git::run("git", &["clone", "-q", url, root.to_string_lossy().as_ref()])?;
            println!("Downloaded your existing notes into {}", root.display());
        } else {
            fs::create_dir_all(&root)
                .map_err(|err| format!("Failed to create {}: {err}", root.display()))?;
            git::git(&root, &["init", "-q", "-b", "main"])?;
            if let Some(url) = &remote {
                git::set_remote(&root, url)?;
            }
            println!("Created notes repo at {}", root.display());
        }
    }

    ensure_gitattributes(&root)?;
    git::commit_all(&root, "dvlg setup")?;

    config.notes_path = Some(root.to_string_lossy().into_owned());
    config.remote = remote;
    if auto_push.is_some() {
        config.auto_push = auto_push;
    }
    let config_file = config.save()?;
    println!("Saved config to {}", config_file.display());

    if config.remote.is_some() {
        match git::sync(&root) {
            Ok(()) => println!("Synced with the remote."),
            Err(err) => eprintln!("warning: first sync failed, run `dvlg sync` to retry: {err}"),
        }
    } else {
        println!("Notes are local only. Connect GitHub later with `dvlg setup --github <name>`.");
    }
    println!("\nYou're ready. Try: dvlg add \"my first note\"");
    Ok(())
}

/// Use git's union merge for notes, so two machines appending to the same
/// day file merge cleanly instead of conflicting.
fn ensure_gitattributes(root: &Path) -> Result<(), String> {
    const RULE: &str = "*.md merge=union";
    let path = root.join(".gitattributes");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    if existing.lines().any(|line| line.trim() == RULE) {
        return Ok(());
    }
    let mut contents = existing;
    if !contents.is_empty() && !contents.ends_with('\n') {
        contents.push('\n');
    }
    contents.push_str(RULE);
    contents.push('\n');
    fs::write(&path, contents).map_err(|err| format!("Failed to write {}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn range_start() {
        let today = date("2026-12-17"); // Thursday
        let range = |week, month, days| RangeArgs { week, month, days };
        assert_eq!(range(false, false, None).start(today), date("2026-12-11"));
        assert_eq!(range(true, false, None).start(today), date("2026-12-14"));
        assert_eq!(range(false, true, None).start(today), date("2026-12-01"));
        assert_eq!(range(false, false, Some(1)).start(today), today);
    }

    #[test]
    fn todo_ids() {
        assert_eq!(parse_todo_id("2026-12-15:2").unwrap(), (date("2026-12-15"), 2));
        assert!(parse_todo_id("2026-12-15").is_err());
        assert!(parse_todo_id("x:1").is_err());
    }
}
