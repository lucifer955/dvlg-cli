# dvlg 🦀

**Daily notes in Markdown, synced to a private Git repo.**

`dvlg` keeps one Markdown file per day in a Git repository of its own and syncs it to a
private GitHub repo. It works from any folder, offline, and the notes stay readable on github.com.

---

## Install

### Linux

```bash
curl -fsSL https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.sh | sh
```

The script downloads the latest release for your CPU (x86_64 or ARM64) and checks its checksum. It
installs to `/usr/local/bin`, asking for your sudo password if needed. No Rust is required.

Then run `dvlg setup`. You also need `git`, and `gh` if you want GitHub sync:
`sudo apt install git gh`.

<details>
<summary>Other ways to install</summary>

```bash
# A specific version, or a folder that doesn't need sudo
curl -fsSL https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.sh | DVLG_VERSION=v0.3.0 sh
curl -fsSL https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.sh | DVLG_INSTALL_DIR=~/.local/bin sh

# With Rust installed
cargo install --git https://github.com/lucifer955/dvlg-cli

# From a clone (also installs shell completions)
make && sudo make install
```

Update: run the install command again. Uninstall: `sudo rm /usr/local/bin/dvlg`.
</details>

Run `dvlg` itself as your user, never with `sudo`: config and Git credentials are per-user.

### Windows

In PowerShell:

```powershell
irm https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.ps1 | iex
```

It installs `dvlg.exe` to `%LOCALAPPDATA%\Programs\dvlg` and adds that folder to your PATH. No admin
rights are needed. Open a new terminal afterwards, then run `dvlg setup`. You also need git, and gh
for GitHub sync:

```powershell
winget install Git.Git GitHub.cli
```

To update, run the install command again. To uninstall, delete that folder.

---

## Set up the notes repo

Run the guided setup and press Enter to accept the defaults:

```bash
dvlg setup
```

```text
Where should notes be stored? [~/.local/share/dvlg/notes]:
Sync notes to a private GitHub repo? [Y/n]:
GitHub repo name [dvlg-notes]:
Push to GitHub automatically after every note? [Y/n]:
Created private GitHub repo you/dvlg-notes
```

### How dvlg talks to GitHub

You don't need to change your GitHub login for dvlg. It works with whatever you already use:

| You have | What happens |
|---|---|
| `gh` logged in through the browser | Fully automatic: dvlg creates the private repo for you. |
| A fine-grained token (e.g. limited to a few repos) | If the token can't create repos, dvlg opens GitHub's "New repository" page with the name filled in and **Private** selected. Click **Create**, press Enter, and setup continues. Give the token access to the new repo with Contents: Read and write, or use an SSH key. |
| An SSH key on GitHub, with or without `gh` | dvlg pushes and pulls over SSH, so no token is needed for syncing. |
| Neither `gh` nor an SSH key | Create the repo on GitHub yourself; git asks for your login on the first push. |

dvlg uses SSH whenever `ssh -T git@github.com` works. Otherwise it uses HTTPS with your existing git
login.

**Notes only ever go to a private repo.** Before using a repo, dvlg checks whether anyone can read
it without logging in. That check uses no token, so it works however you're logged in. If the repo
is public, setup stops and changes nothing.

**On another machine,** run `dvlg setup` and enter the same repo name. It finds the existing repo
and downloads your notes.

Without the questions (for scripts):

```bash
dvlg setup --github dvlg-notes                         # create or reuse a private GitHub repo
dvlg setup --github my-org/team-notes                  # a repo under another owner
dvlg setup --remote git@gitlab.com:you/notes.git       # any other git remote
dvlg setup --local                                     # this machine only
dvlg setup --path ~/notes --github dvlg-notes          # custom location
```

---

## Daily use

```bash
dvlg add went for a run -t health        # quotes optional
dvlg add -k todo "renew passport"        # kinds: note, todo, idea, til, decision
dvlg add                                 # opens your editor for a longer note
echo "meeting notes..." | dvlg add -t work

dvlg today                               # today's notes
dvlg show yesterday                      # also: -3, 2026-12-01, --raw
dvlg edit                                # open today's file in your editor

dvlg list                                # last 7 days; also --week, --month, --days N
dvlg list --tag work --kind decision
dvlg search passport

dvlg todo                                # open todos with IDs
dvlg done 2026-12-15:2                   # mark one done

dvlg export --month > december.md
dvlg sync                                # commit, pull --rebase, push
```

Every change is committed automatically. To push after every change too:

```bash
dvlg config set --auto-push true
```

---

## Storage format

```text
~/.local/share/dvlg/notes/
├── .gitattributes          # *.md merge=union
└── 2026/
    └── 12/
        └── 2026-12-15.md
```

```markdown
# 2026-12-15 Tuesday

## 09:14 #health

went for a run

## 10:02 [todo] #home

renew passport
```

Each `## HH:MM [kind] #tags` heading starts an entry. You can edit the files by hand. `dvlg`
only appends, and it reads any `## ` heading as an entry. The `.gitattributes` union merge lets two
machines add notes to the same day without merge conflicts.

---

## Configuration

`~/.config/dvlg/config.yaml` on Linux, `%APPDATA%\dvlg\config.yaml` on Windows. Set `DVLG_CONFIG`
to use another file.

```yaml
notes_path: /home/you/.local/share/dvlg/notes
remote: git@github.com:you/my-notes.git
auto_commit: true    # default true
auto_push: false     # default false
editor: null         # falls back to $VISUAL, $EDITOR, then nano (notepad on Windows)
```

```bash
dvlg config show
dvlg config set --editor "code --wait"
dvlg config set --editor ""              # empty string clears a value
```

The old `log_repo_path` and `log_repo_remote` keys are still read.

---

## Shell completions

`sudo make install` installs them. To generate one by hand:

```bash
dvlg completions bash > ~/.local/share/bash-completion/completions/dvlg
```
