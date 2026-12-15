//! GitHub integration.
//!
//! Works with a full `gh` login, a fine-grained token limited to a few repos,
//! an SSH key, or no `gh` at all:
//!
//! - **Push/pull** use SSH when an SSH key is set up for GitHub, otherwise
//!   HTTPS with whatever git credentials the user already has.
//! - **Creating the repo** uses `gh repo create` when allowed. Otherwise the
//!   user creates it on github.com (page pre-filled, private) and setup
//!   continues once git can reach it.
//! - **The private check** asks GitHub anonymously, so it needs no token:
//!   a repo anyone can read without logging in is public and refused.

use crate::git::{run, run_with_env};
use std::process::{Command, Stdio};

pub struct Repo {
    pub full_name: String,
    pub url: String,
    pub created: bool,
}

/// Where GitHub lives. Overridable through environment variables for tests.
struct Endpoints {
    /// HTTPS base, e.g. `https://github.com` (`DVLG_GITHUB_URL`).
    https: String,
    /// SSH prefix, e.g. `git@github.com:` (`DVLG_GITHUB_SSH`).
    ssh: String,
}

impl Endpoints {
    fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        Endpoints {
            https: var("DVLG_GITHUB_URL")
                .unwrap_or_else(|| "https://github.com".to_string())
                .trim_end_matches('/')
                .to_string(),
            ssh: var("DVLG_GITHUB_SSH").unwrap_or_else(|| "git@github.com:".to_string()),
        }
    }

    fn https_url(&self, full_name: &str) -> String {
        format!("{}/{full_name}.git", self.https)
    }

    fn ssh_url(&self, full_name: &str) -> String {
        format!("{}{full_name}.git", self.ssh)
    }

    fn ssh_host(&self) -> &str {
        self.ssh.trim_end_matches(':')
    }
}

#[derive(Debug, PartialEq)]
enum Gh {
    Missing,
    LoggedOut,
    LoggedIn,
}

fn gh_state() -> Gh {
    if Command::new("gh").arg("--version").output().is_err() {
        Gh::Missing
    } else if run("gh", &["auth", "status"]).is_ok() {
        Gh::LoggedIn
    } else {
        Gh::LoggedOut
    }
}

/// The GitHub username for the user's SSH key, if one is set up.
fn ssh_user(host: &str) -> Option<String> {
    let output = Command::new("ssh")
        .args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "StrictHostKeyChecking=accept-new",
            host,
        ])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    parse_ssh_greeting(&text)
}

/// Parse `Hi <user>! You've successfully authenticated, ...` from `ssh -T git@github.com`.
fn parse_ssh_greeting(text: &str) -> Option<String> {
    let rest = text.split("Hi ").nth(1)?;
    let (user, after) = rest.split_once('!')?;
    let valid = !user.is_empty() && !user.contains(char::is_whitespace);
    (valid && after.contains("successfully authenticated")).then(|| user.to_string())
}

/// Whether git can reach `url` with the user's own credentials, without prompting.
fn reachable(url: &str) -> bool {
    run_with_env("git", &["ls-remote", url], &[("GIT_TERMINAL_PROMPT", "0")]).is_ok()
}

/// Whether anyone can read the repo without logging in, i.e. it is public.
/// Private and missing repos both fail, because no credentials are offered.
fn publicly_readable(url: &str) -> bool {
    run_with_env(
        "git",
        &["-c", "credential.helper=", "-c", "core.askPass=", "ls-remote", url],
        &[("GIT_TERMINAL_PROMPT", "0"), ("GIT_ASKPASS", ""), ("SSH_ASKPASS", "")],
    )
    .is_ok()
}

fn new_repo_page(owner: &str, name: &str) -> String {
    format!(
        "https://github.com/new?owner={owner}&name={name}&visibility=private&description=dvlg+daily+notes"
    )
}

fn open_browser(url: &str) {
    let mut command = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    let _ = command.stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Find the user's GitHub username.
fn find_owner(gh: &Gh, ssh_login: Option<&str>, can_prompt: bool) -> Result<String, String> {
    if *gh == Gh::LoggedIn {
        if let Ok(login) = run("gh", &["api", "user", "--jq", ".login"]) {
            if !login.is_empty() {
                return Ok(login);
            }
        }
    }
    if let Some(login) = ssh_login {
        return Ok(login.to_string());
    }
    if can_prompt {
        let login = crate::prompt("Your GitHub username", "")?;
        if !login.is_empty() {
            return Ok(login);
        }
    }
    Err("Could not find your GitHub username. Use --github OWNER/NAME.".to_string())
}

/// Find or create the private repo `name` (or `owner/name`) and return a URL
/// git can push to. `can_prompt` allows questions and the browser step.
pub fn connect(name: &str, can_prompt: bool) -> Result<Repo, String> {
    let endpoints = Endpoints::from_env();
    let mut gh = gh_state();
    let ssh_login = ssh_user(endpoints.ssh_host());

    if gh == Gh::LoggedOut && ssh_login.is_none() && can_prompt {
        println!("You are not logged in to GitHub and no SSH key was found. Starting `gh auth login`...");
        let ok = Command::new("gh").args(["auth", "login"]).status().is_ok_and(|s| s.success());
        if ok {
            gh = Gh::LoggedIn;
        }
    }

    let (owner, repo_name) = match name.split_once('/') {
        Some((owner, repo)) => (owner.to_string(), repo.to_string()),
        None => (find_owner(&gh, ssh_login.as_deref(), can_prompt)?, name.to_string()),
    };
    let full_name = format!("{owner}/{repo_name}");

    let url = if ssh_login.is_some() {
        endpoints.ssh_url(&full_name)
    } else {
        if gh == Gh::LoggedIn {
            // Let git use the gh login for HTTPS; harmless if it lacks access.
            let _ = run("gh", &["auth", "setup-git"]);
        }
        endpoints.https_url(&full_name)
    };

    let mut created = false;
    if !reachable(&url) {
        let attempt = if gh == Gh::LoggedIn {
            run("gh", &["repo", "create", &full_name, "--private", "--description", "dvlg daily notes"])
        } else {
            Err("gh is not installed or not logged in".to_string())
        };
        if let Err(err) = attempt {
            let reason = err.rsplit("failed: ").next().unwrap_or(&err).trim().to_string();
            create_in_browser(&owner, &repo_name, &url, &reason, can_prompt)?;
        }
        created = true;
    }

    if publicly_readable(&endpoints.https_url(&full_name)) {
        return Err(format!(
            "{full_name} is a public repo, so anyone could read your notes. \
             Choose another name, or make it private first \
             (GitHub: Settings → General → Danger Zone → Change visibility)."
        ));
    }

    Ok(Repo { full_name, url, created })
}

/// Ask the user to create the repo on github.com, then wait until git can reach it.
fn create_in_browser(
    owner: &str,
    name: &str,
    url: &str,
    reason: &str,
    can_prompt: bool,
) -> Result<(), String> {
    let page = new_repo_page(owner, name);
    let help = format!(
        "Could not create {owner}/{name} automatically ({reason}).\n\
         Create it on GitHub as a PRIVATE repo:\n  {page}\n\
         If it already exists, make sure git can access it: add it to your fine-grained \
         token with Contents: Read and write, or add an SSH key to GitHub."
    );
    if !can_prompt {
        return Err(format!("{help}\nThen run the same command again."));
    }

    println!("{help}");
    open_browser(&page);
    loop {
        let answer = crate::prompt("Press Enter once the repo exists (q to cancel)", "")?;
        if answer.eq_ignore_ascii_case("q") {
            return Err("Setup cancelled.".to_string());
        }
        if reachable(url) {
            return Ok(());
        }
        println!(
            "Still can't reach {url}. Check that the repo exists and that your token or SSH key can access it."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssh_greeting() {
        let ok = "Hi lucifer955! You've successfully authenticated, but GitHub does not provide shell access.";
        assert_eq!(parse_ssh_greeting(ok).as_deref(), Some("lucifer955"));
        assert_eq!(parse_ssh_greeting("git@github.com: Permission denied (publickey)."), None);
        assert_eq!(parse_ssh_greeting("Hi there! Welcome"), None);
    }

    #[test]
    fn builds_urls() {
        let endpoints = Endpoints {
            https: "https://github.com".to_string(),
            ssh: "git@github.com:".to_string(),
        };
        assert_eq!(endpoints.https_url("me/notes"), "https://github.com/me/notes.git");
        assert_eq!(endpoints.ssh_url("me/notes"), "git@github.com:me/notes.git");
        assert_eq!(endpoints.ssh_host(), "git@github.com");
        assert_eq!(
            new_repo_page("me", "notes"),
            "https://github.com/new?owner=me&name=notes&visibility=private&description=dvlg+daily+notes"
        );
    }

    #[test]
    fn missing_repo_is_not_public() {
        let temp = tempfile::TempDir::new().unwrap();
        let url = format!("file://{}/nope.git", temp.path().display());
        assert!(!publicly_readable(&url));
        assert!(!reachable(&url));
    }
}
