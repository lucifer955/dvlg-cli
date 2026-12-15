//! End-to-end tests that run the dvlg binary with an isolated home directory
//! and a local bare repo standing in for the private GitHub remote.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

struct Machine {
    home: TempDir,
    /// Replacement PATH (used for fake `gh` and `ssh`).
    path: Option<std::ffi::OsString>,
    /// Extra environment variables.
    env: Vec<(String, String)>,
}

impl Machine {
    fn new() -> Self {
        Machine { home: TempDir::new().unwrap(), path: None, env: Vec::new() }
    }

    fn notes(&self) -> PathBuf {
        self.home.path().join("notes")
    }

    fn dvlg(&self, args: &[&str]) -> Output {
        let home = self.home.path();
        let mut command = Command::new(env!("CARGO_BIN_EXE_dvlg"));
        if let Some(path) = &self.path {
            command.env("PATH", path);
        }
        isolate(&mut command, home);
        command.envs(self.env.iter().map(|(k, v)| (k, v)));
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

/// A stand-in for GitHub: fake `gh` and `ssh` commands, local bare repos as
/// the GitHub repos, and a separate folder for the anonymous "is it public?"
/// check. Behaviour is switched with flag files (`logged_out`, `deny_create`,
/// `no_ssh`), and every gh call is logged to `calls`.
#[cfg(unix)]
struct FakeGithub {
    dir: TempDir,
}

#[cfg(unix)]
impl FakeGithub {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let fake = FakeGithub { dir: TempDir::new().unwrap() };
        let root = fake.dir.path();
        for sub in ["bin", "bin-no-gh", "remotes", "anon"] {
            std::fs::create_dir_all(root.join(sub)).unwrap();
        }
        let state = root.display();
        let gh = format!(
            r#"#!/bin/sh
echo "$*" >> "{state}/calls"
case "$1 $2" in
  "--version "*) echo "gh fake" ;;
  "auth status") [ -f "{state}/logged_out" ] && exit 1; exit 0 ;;
  "auth setup-git") exit 0 ;;
  "auth login") exit 1 ;;
  "api user") echo tester ;;
  "repo create")
    if [ -f "{state}/deny_create" ]; then
      echo "GraphQL: Resource not accessible by personal access token (createRepository)" >&2; exit 1
    fi
    git init -q --bare -b main "{state}/remotes/$3.git" ;;
  *) echo "unexpected gh call: $*" >&2; exit 1 ;;
esac
"#
        );
        let ssh = format!(
            r#"#!/bin/sh
if [ -f "{state}/no_ssh" ]; then echo "git@github.com: Permission denied (publickey)." >&2; exit 255; fi
echo "Hi tester! You've successfully authenticated, but GitHub does not provide shell access." >&2
exit 1
"#
        );
        let write = |path: PathBuf, body: &str| {
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        write(root.join("bin/gh"), &gh);
        write(root.join("bin/ssh"), &ssh);
        write(root.join("bin-no-gh/ssh"), &ssh);
        // bin-no-gh is the whole PATH for "no gh installed", so it needs git.
        let git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|dir| dir.join("git"))
            .find(|path| path.is_file())
            .expect("git on PATH");
        std::os::unix::fs::symlink(git, root.join("bin-no-gh/git")).unwrap();
        fake
    }

    /// A machine whose dvlg talks to this fake GitHub.
    fn machine(&self, with_gh: bool) -> Machine {
        let root = self.dir.path();
        let path = if with_gh {
            let mut paths = vec![root.join("bin")];
            paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
            std::env::join_paths(paths).unwrap()
        } else {
            root.join("bin-no-gh").into_os_string()
        };
        let mut machine = Machine::new();
        machine.path = Some(path);
        machine.env = vec![
            ("DVLG_GITHUB_SSH".to_string(), format!("{}/remotes/", root.display())),
            ("DVLG_GITHUB_URL".to_string(), format!("file://{}/anon", root.display())),
        ];
        machine
    }

    fn flag(&self, name: &str) {
        std::fs::write(self.dir.path().join(name), "").unwrap();
    }

    /// Create the "GitHub" repo by hand, as a user would on github.com.
    fn create_repo(&self, full_name: &str) {
        bare_remote_at(&self.dir.path().join(format!("remotes/{full_name}.git")));
    }

    /// Make the repo readable without logging in.
    fn make_public(&self, full_name: &str) {
        bare_remote_at(&self.dir.path().join(format!("anon/{full_name}.git")));
    }

    fn remote_log(&self, full_name: &str) -> String {
        let repo = self.dir.path().join(format!("remotes/{full_name}.git"));
        let output = Command::new("git")
            .arg("--git-dir")
            .arg(repo)
            .args(["log", "--oneline", "main"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("calls")).unwrap_or_default()
    }
}

#[cfg(unix)]
fn bare_remote_at(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let status = Command::new("git")
        .args(["init", "-q", "--bare", "-b", "main"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(unix)]
fn setup_github(machine: &Machine, name: &str) -> Output {
    machine.dvlg(&["setup", "--path", machine.notes().to_str().unwrap(), "--github", name])
}

#[cfg(unix)]
fn assert_not_set_up(machine: &Machine) {
    assert!(!machine.notes().exists());
    assert_eq!(machine.dvlg(&["today"]).status.code(), Some(1));
}

#[cfg(unix)]
fn stdout_of(output: &Output) -> String {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[cfg(unix)]
#[test]
fn github_full_login_creates_then_reuses_repo() {
    let github = FakeGithub::new();

    let laptop = github.machine(true);
    let out = stdout_of(&setup_github(&laptop, "my-notes"));
    assert!(out.contains("Created private GitHub repo tester/my-notes"), "{out}");
    laptop.ok(&["add", "hello from laptop"]);
    laptop.ok(&["sync"]);

    // Second machine: the same name finds the existing repo and downloads the notes.
    let desktop = github.machine(true);
    let out = stdout_of(&setup_github(&desktop, "my-notes"));
    assert!(out.contains("Using existing GitHub repo tester/my-notes"), "{out}");
    assert!(desktop.ok(&["today"]).contains("hello from laptop"));

    let calls = github.calls();
    assert_eq!(calls.matches("repo create").count(), 1, "{calls}");
    assert!(calls.contains("repo create tester/my-notes --private"), "{calls}");
}

#[cfg(unix)]
#[test]
fn github_fine_grained_token_creates_repo_in_browser() {
    let github = FakeGithub::new();
    github.flag("deny_create");
    let machine = github.machine(true);

    // gh may not create repos: setup explains, links the pre-filled page and changes nothing.
    let output = setup_github(&machine, "my-notes");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Resource not accessible by personal access token"), "{stderr}");
    assert!(
        stderr.contains("https://github.com/new?owner=tester&name=my-notes&visibility=private"),
        "{stderr}"
    );
    assert!(stderr.contains("run the same command again"), "{stderr}");
    assert_not_set_up(&machine);

    // The user creates it on github.com; running setup again just works.
    github.create_repo("tester/my-notes");
    let out = stdout_of(&setup_github(&machine, "my-notes"));
    assert!(out.contains("Using existing GitHub repo tester/my-notes"), "{out}");
    machine.ok(&["add", "pushed over ssh"]);
    machine.ok(&["sync"]);
    assert!(github.remote_log("tester/my-notes").contains("note: pushed over ssh"));
}

#[cfg(unix)]
#[test]
fn github_works_with_ssh_key_and_no_gh() {
    let github = FakeGithub::new();
    let machine = github.machine(false);

    // Username comes from the SSH greeting; without gh the repo must be created by hand.
    let output = setup_github(&machine, "my-notes");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("gh is not installed or not logged in"), "{stderr}");
    assert!(stderr.contains("owner=tester&name=my-notes"), "{stderr}");
    assert_not_set_up(&machine);

    github.create_repo("tester/my-notes");
    let out = stdout_of(&setup_github(&machine, "my-notes"));
    assert!(out.contains("Using existing GitHub repo tester/my-notes"), "{out}");
    assert!(out.contains("Synced"), "{out}");
}

#[cfg(unix)]
#[test]
fn github_setup_refuses_public_repo() {
    let github = FakeGithub::new();
    github.create_repo("tester/my-notes");
    github.make_public("tester/my-notes");
    let machine = github.machine(true);

    let output = setup_github(&machine, "my-notes");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("tester/my-notes is a public repo"), "{stderr}");
    assert_not_set_up(&machine);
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
