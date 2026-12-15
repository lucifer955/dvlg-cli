//! GitHub integration through the `gh` CLI.

use crate::git::run;
use std::process::Command;

const INSTALL_HINT: &str = "Install the GitHub CLI first: https://cli.github.com (e.g. `sudo apt install gh`).";

/// Make sure `gh` is installed and logged in. When `interactive`, runs `gh auth login`.
pub fn ensure_login(interactive: bool) -> Result<String, String> {
    if Command::new("gh").arg("--version").output().is_err() {
        return Err(format!("`gh` was not found. {INSTALL_HINT}"));
    }
    if run("gh", &["auth", "status"]).is_err() {
        if !interactive {
            return Err("Not logged in to GitHub. Run `gh auth login`, then try again.".to_string());
        }
        println!("You are not logged in to GitHub. Starting `gh auth login`...");
        let status = Command::new("gh")
            .args(["auth", "login"])
            .status()
            .map_err(|err| format!("Failed to run gh: {err}"))?;
        if !status.success() {
            return Err("GitHub login failed.".to_string());
        }
    }
    run("gh", &["api", "user", "--jq", ".login"])
}

pub struct Repo {
    pub full_name: String,
    pub url: String,
    pub created: bool,
}

/// Find `name` (or `owner/name`) on GitHub, creating it as a private repo if missing.
/// Returns a clone URL that matches the user's `gh` git protocol.
pub fn ensure_repo(login: &str, name: &str) -> Result<Repo, String> {
    let full_name = if name.contains('/') {
        name.to_string()
    } else {
        format!("{login}/{name}")
    };

    let mut created = false;
    let info = match view(&full_name) {
        Ok(info) => info,
        Err(_) => {
            run(
                "gh",
                &["repo", "create", &full_name, "--private", "--description", "dvlg daily notes"],
            )?;
            created = true;
            view(&full_name)?
        }
    };

    let mut fields = info.split_whitespace();
    let (Some(https), Some(ssh), Some(private)) = (fields.next(), fields.next(), fields.next()) else {
        return Err(format!("Unexpected output from `gh repo view`: {info}"));
    };
    if private != "true" {
        return Err(format!(
            "{full_name} is a public repo, so anyone could read your notes. \
             Choose another name, or make it private first: \
             gh repo edit {full_name} --visibility private --accept-visibility-change-consequences"
        ));
    }

    let protocol = run("gh", &["config", "get", "git_protocol"]).unwrap_or_default();
    let url = if protocol.trim() == "ssh" {
        ssh.to_string()
    } else {
        // Let git use the gh login for https pushes.
        run("gh", &["auth", "setup-git"])?;
        format!("{}.git", https.trim_end_matches(".git"))
    };

    Ok(Repo { full_name, url, created })
}

fn view(full_name: &str) -> Result<String, String> {
    run(
        "gh",
        &[
            "repo",
            "view",
            full_name,
            "--json",
            "url,sshUrl,isPrivate",
            "--jq",
            r#".url + " " + .sshUrl + " " + (.isPrivate | tostring)"#,
        ],
    )
}
