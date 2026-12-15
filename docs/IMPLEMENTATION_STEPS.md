# dvlg implementation notes

## Done

- Markdown day files at `YYYY/MM/YYYY-MM-DD.md` in a dedicated notes repo (`src/notes.rs`).
- Central notes repo from config; commands fail with a clear error before `dvlg setup`.
- `setup` creates a private GitHub repo with `gh`, clones an existing remote, or creates a local repo.
- `sync` commits, pulls with rebase and pushes; `*.md merge=union` avoids same-day conflicts.
- `add` (args, stdin or editor), `today`, `show`, `edit`, `list`, `search`, `todo`, `done`, `export`.
- `make install` / `sudo make install` with bash, zsh and fish completions.
- GitHub setup works with fine-grained tokens, SSH keys or no `gh`: browser fallback for repo
  creation, SSH preferred for sync, token-free check that the repo is private.
- Windows support: `install.ps1`, Windows release build, editor via `cmd`, CI on Windows.
- Unit tests plus end-to-end tests in `tests/cli.rs` (two machines syncing through a bare repo).

## Ideas

- `dvlg import-yaml` to convert notes from the old `.dvlg/*.yaml` format.
- Man page via `clap_mangen`.
- `.deb` package via `cargo-deb`; macOS builds.
- Daily template (e.g. a fixed set of headings) for new day files.
