use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// User configuration stored at `~/.config/dvlg/config.yaml`.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Config {
    /// Local clone of the notes repository.
    #[serde(alias = "log_repo_path")]
    pub notes_path: Option<String>,
    /// Git remote URL of the notes repository (e.g. a private GitHub repo).
    #[serde(alias = "log_repo_remote")]
    pub remote: Option<String>,
    /// Commit after every change (default: true).
    pub auto_commit: Option<bool>,
    /// Push after every commit (default: false).
    pub auto_push: Option<bool>,
    /// Editor command; falls back to $VISUAL, $EDITOR, then `nano` (`notepad` on Windows).
    pub editor: Option<String>,
}

/// The config file: `$DVLG_CONFIG` if set, else `~/.config/dvlg/config.yaml`
/// (`%APPDATA%\\dvlg\\config.yaml` on Windows).
pub fn config_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("DVLG_CONFIG").filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    dirs::config_dir()
        .map(|base| base.join("dvlg").join("config.yaml"))
        .ok_or_else(|| "Could not resolve the config directory".to_string())
}

/// Default location for the notes repo: `~/.local/share/dvlg/notes`.
pub fn default_notes_path() -> Result<PathBuf, String> {
    dirs::data_dir()
        .map(|base| base.join("dvlg").join("notes"))
        .ok_or_else(|| "Could not resolve the data directory".to_string())
}

/// Expand a leading `~` to the home directory.
pub fn expand_home(path: &str) -> PathBuf {
    if path == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(path));
    }
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(path)
}

impl Config {
    pub fn load() -> Result<Config, String> {
        let path = config_path()?;
        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(err) => return Err(format!("Failed to read {}: {err}", path.display())),
        };
        if contents.trim().is_empty() {
            return Ok(Config::default());
        }
        serde_yaml::from_str(&contents)
            .map_err(|err| format!("Invalid config file {}: {err}", path.display()))
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = config_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Failed to create {}: {err}", parent.display()))?;
        }
        let yaml = serde_yaml::to_string(self)
            .map_err(|err| format!("Failed to serialize config: {err}"))?;
        fs::write(&path, yaml)
            .map_err(|err| format!("Failed to write {}: {err}", path.display()))?;
        Ok(path)
    }

    /// The notes repo root. Errors if dvlg has not been set up.
    pub fn notes_root(&self) -> Result<PathBuf, String> {
        let path = self
            .notes_path
            .as_deref()
            .ok_or_else(|| "No notes repo configured. Run `dvlg setup` first.".to_string())?;
        let root = expand_home(path);
        if !root.join(".git").exists() {
            return Err(format!(
                "{} is not a git repository. Run `dvlg setup` to create it.",
                root.display()
            ));
        }
        Ok(root)
    }

    pub fn auto_commit(&self) -> bool {
        self.auto_commit.unwrap_or(true)
    }

    pub fn auto_push(&self) -> bool {
        self.auto_push.unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_legacy_keys() {
        let yaml = "log_repo_path: /tmp/notes\nlog_repo_remote: git@example.com:me/notes.git\ndefault_project: null\n";
        let config: Config = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(config.notes_path.as_deref(), Some("/tmp/notes"));
        assert_eq!(config.remote.as_deref(), Some("git@example.com:me/notes.git"));
        assert!(config.auto_commit());
        assert!(!config.auto_push());
    }

    #[test]
    fn expands_home() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(expand_home("~/notes"), home.join("notes"));
        assert_eq!(expand_home("/abs"), PathBuf::from("/abs"));
    }
}
