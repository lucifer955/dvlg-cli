//! End-to-end tests that run the dvlg binary with an isolated home directory
//! and a local bare repo standing in for the private GitHub remote.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

struct Machine {
    home: TempDir,
    /// Directory prepended to PATH (used for a fake `gh`).
    bin: Option<PathBuf>,
}

impl Machine {
    fn new() -> Self {
        Machine { home: TempDir::new().unwrap(), bin: None }
    }

    #[cfg(unix)]
    fn with_bin(bin: &Path) -> Self {
        Machine { home: TempDir::new().unwrap(), bin: Some(bin.to_path_buf()) }
    }

    fn notes(&self) -> PathBuf {
        self.home.path().join("notes")
    }

    fn dvlg(&self, args: &[&str]) -> Output {
        let home = self.home.path();
        let mut command = Command::new(env!("CARGO_BIN_EXE_dvlg"));
        if let Some(bin) = &self.bin {
            let mut paths = vec![bin.clone()];
            paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
            command.env("PATH", std::env::join_paths(paths).unwrap());
        }
        isolate(&mut command, home);
        command
            .args(args)
            .current_dir(home)
            .output()
            .unwrap()
    }

    /// Run dvlg, assert success and return stdout.
    fn ok(&self, args: &[&str]) -> String {
        let output = self.dvlg(args);
        assert!(
            output.status.success(),
            "dvlg {args:?} failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

/// Keep dvlg and git away from the real user's config and identity.
fn isolate(command: &mut Command, home: &Path) {
    let git_config = home.join(".gitconfig-test");
    if !git_config.exists() {
        std::fs::write(&git_config, "").unwrap();
    }
    command
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("DVLG_CONFIG", home.join("dvlg-config.yaml"))
        .env("GIT_CONFIG_GLOBAL", &git_config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("EDITOR", "false")
        .env_remove("VISUAL");
}

fn bare_remote(dir: &Path) -> String {
    let path = dir.join("remote.git");
    let status = Command::new("git")
        .args(["init", "-q", "--bare", "-b", "main"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path.to_string_lossy().into_owned()
}

#[test]
fn commands_fail_before_setup() {
    let machine = Machine::new();
    let output = machine.dvlg(&["add", "hello"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("dvlg setup"));
}

#[test]
fn add_show_todo_done_and_search() {
    let machine = Machine::new();
    let notes = machine.notes();
    machine.ok(&["setup", "--path", notes.to_str().unwrap()]);

    machine.ok(&["add", "went", "for", "a", "run", "-t", "health"]);
    machine.ok(&["add", "-k", "todo", "renew passport"]);

    let today = machine.ok(&["today"]);
    assert!(today.contains("went for a run"), "{today}");
    assert!(today.contains("[todo]"), "{today}");

    let todos = machine.ok(&["todo"]);
    assert!(todos.contains("renew passport"), "{todos}");
    let id = todos.split_whitespace().next().unwrap().to_string();
    machine.ok(&["done", &id]);
    assert!(machine.ok(&["todo"]).contains("No open todos"));

    assert!(machine.ok(&["search", "PASSPORT"]).contains("[done]"));
    assert!(machine.ok(&["list", "--tag", "health"]).contains("went for a run"));
    assert!(!machine.ok(&["list", "--kind", "done"]).contains("went for a run"));

    // Every change was committed.
    let log = Command::new("git")
        .args(["-C", notes.to_str().unwrap(), "log", "--oneline"])
        .output()
        .unwrap();
    // setup + 2 adds + done.
    assert_eq!(String::from_utf8_lossy(&log.stdout).lines().count(), 4);
}

#[test]
fn reads_note_from_stdin() {
    use std::io::Write;
    let machine = Machine::new();
    machine.ok(&["setup", "--path", machine.notes().to_str().unwrap()]);

    let mut command = Command::new(env!("CARGO_BIN_EXE_dvlg"));
    isolate(&mut command, machine.home.path());
    let mut child = command
        .args(["add"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"line one\nline two\n").unwrap();
    assert!(child.wait().unwrap().success());

    assert!(machine.ok(&["show", "--raw"]).contains("line one\nline two\n"));
}

#[test]
fn syncs_between_two_machines() {
    let shared = TempDir::new().unwrap();
    let remote = bare_remote(shared.path());

    let laptop = Machine::new();
    laptop.ok(&["setup", "--path", laptop.notes().to_str().unwrap(), "--remote", &remote]);
    laptop.ok(&["add", "from laptop"]);
    laptop.ok(&["sync"]);

    // The second machine clones the existing notes.
    let desktop = Machine::new();
    desktop.ok(&["setup", "--path", desktop.notes().to_str().unwrap(), "--remote", &remote]);
    assert!(desktop.ok(&["today"]).contains("from laptop"));

    // Both append to the same day file; union merge must combine them.
    desktop.ok(&["add", "from desktop"]);
    desktop.ok(&["sync"]);
    laptop.ok(&["add", "-t", "later", "laptop again"]);
    laptop.ok(&["sync"]);
    desktop.ok(&["sync"]);
    for machine in [&laptop, &desktop] {
        let today = machine.ok(&["today"]);
        for text in ["from laptop", "from desktop", "laptop again"] {
            assert!(today.contains(text), "missing {text}:\n{today}");
        }
    }
}

#[cfg(unix)]
/// A stand-in for the GitHub CLI: `repo create` marks the repo as existing,
/// and every call is logged so the test can check what dvlg asked for.
fn fake_gh(dir: &Path, remote: &str) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = format!(
        r#"#!/bin/sh
echo "$*" >> "{state}/calls"
case "$1 $2" in
  "--version "*) echo "gh fake" ;;
  "auth status") exit 0 ;;
  "auth setup-git") exit 0 ;;
  "api user") echo tester ;;
  "config get") echo https ;;
  "repo view") [ -f "{state}/created" ] || exit 1
               if [ -f "{state}/public" ]; then echo "{remote} {remote} false"; else echo "{remote} {remote} true"; fi ;;
  "repo create") touch "{state}/created"; echo "https://github.com/$3" ;;
  *) echo "unexpected gh call: $*" >&2; exit 1 ;;
esac
"#,
        state = dir.display(),
    );
    let path = bin.join("gh");
    std::fs::write(&path, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

#[cfg(unix)]
#[test]
fn github_setup_creates_then_reuses_repo() {
    let shared = TempDir::new().unwrap();
    let remote = bare_remote(shared.path());
    let bin = fake_gh(shared.path(), &remote);

    let laptop = Machine::with_bin(&bin);
    let out = laptop.ok(&["setup", "--path", laptop.notes().to_str().unwrap(), "--github", "my-notes"]);
    assert!(out.contains("Created private GitHub repo tester/my-notes"), "{out}");
    laptop.ok(&["add", "hello from laptop"]);
    laptop.ok(&["sync"]);

    // Second machine: same name finds the existing repo and downloads the notes.
    let desktop = Machine::with_bin(&bin);
    let out = desktop.ok(&["setup", "--path", desktop.notes().to_str().unwrap(), "--github", "my-notes"]);
    assert!(out.contains("Using existing GitHub repo tester/my-notes"), "{out}");
    assert!(desktop.ok(&["today"]).contains("hello from laptop"));

    let calls = std::fs::read_to_string(shared.path().join("calls")).unwrap();
    assert_eq!(calls.matches("repo create").count(), 1, "{calls}");
    assert!(calls.contains("repo create tester/my-notes --private"), "{calls}");
}

#[cfg(unix)]
#[test]
fn github_setup_refuses_public_repo() {
    let shared = TempDir::new().unwrap();
    let remote = bare_remote(shared.path());
    let bin = fake_gh(shared.path(), &remote);
    std::fs::write(shared.path().join("created"), "").unwrap();
    std::fs::write(shared.path().join("public"), "").unwrap();

    let machine = Machine::with_bin(&bin);
    let output = machine.dvlg(&["setup", "--path", machine.notes().to_str().unwrap(), "--github", "my-notes"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("tester/my-notes is a public repo"), "{stderr}");

    // Nothing was set up: no notes repo and no config pointing at it.
    assert!(!machine.notes().exists());
    assert!(machine.dvlg(&["today"]).status.code() == Some(1));
}

#[test]
fn edit_runs_configured_editor() {
    let machine = Machine::new();
    machine.ok(&["setup", "--path", machine.notes().to_str().unwrap()]);
    machine.ok(&["add", "before edit"]);

    // An "editor" that appends a line to the file it is given: exercises the
    // shell invocation (sh on Unix, cmd on Windows) and the path quoting.
    machine.ok(&["config", "set", "--editor", "echo from-editor >>"]);
    machine.ok(&["edit"]);

    let raw = machine.ok(&["show", "--raw"]);
    assert!(raw.contains("before edit") && raw.contains("from-editor"), "{raw}");
}
