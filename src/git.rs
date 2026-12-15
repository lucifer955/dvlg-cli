use std::path::Path;
use std::process::Command;

/// Run a command and return trimmed stdout, or stderr as the error.
pub fn run(program: &str, args: &[&str]) -> Result<String, String> {
    run_with_env(program, args, &[])
}

/// Like [`run`], with extra environment variables.
pub fn run_with_env(program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .envs(env.iter().copied())
        .output()
        .map_err(|err| format!("Failed to run {program}: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!("`{program} {}` failed: {detail}", args.join(" ")));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Run git inside `root`.
pub fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let root = root.to_string_lossy();
    let mut full = vec!["-C", root.as_ref()];
    full.extend_from_slice(args);
    run("git", &full)
}

pub fn has_commits(root: &Path) -> bool {
    git(root, &["rev-parse", "--verify", "-q", "HEAD"]).is_ok()
}

pub fn has_remote(root: &Path) -> bool {
    git(root, &["remote", "get-url", "origin"]).is_ok()
}

pub fn current_branch(root: &Path) -> Result<String, String> {
    git(root, &["symbolic-ref", "--short", "HEAD"])
}

/// Point `origin` at `url`, adding it if missing.
pub fn set_remote(root: &Path, url: &str) -> Result<(), String> {
    if has_remote(root) {
        git(root, &["remote", "set-url", "origin", url])?;
    } else {
        git(root, &["remote", "add", "origin", url])?;
    }
    Ok(())
}

/// Stage everything and commit. Returns false if there was nothing to commit.
pub fn commit_all(root: &Path, message: &str) -> Result<bool, String> {
    git(root, &["add", "-A"])?;
    if git(root, &["status", "--porcelain"])?.is_empty() {
        return Ok(false);
    }
    git(root, &["commit", "-q", "-m", message])?;
    Ok(true)
}

/// Commit local changes, rebase onto the remote branch and push.
pub fn sync(root: &Path) -> Result<(), String> {
    commit_all(root, "dvlg sync")?;
    if !has_remote(root) {
        return Err("No remote configured. Run `dvlg setup --remote <url>`.".to_string());
    }
    let branch = current_branch(root)?;
    let remote_has_branch = git(root, &["ls-remote", "--exit-code", "--heads", "origin", &branch]).is_ok();

    if remote_has_branch {
        let pull: &[&str] = if has_commits(root) {
            &["pull", "-q", "--rebase", "origin", &branch]
        } else {
            &["pull", "-q", "origin", &branch]
        };
        git(root, pull).map_err(|err| {
            format!(
                "{err}\nResolve the conflict in {} (git status), then run `dvlg sync` again.",
                root.display()
            )
        })?;
    }

    if has_commits(root) {
        git(root, &["push", "-q", "-u", "origin", &branch])?;
    }
    Ok(())
}
