# Release guide

This project uses a standard Rust CLI release flow. Follow the steps below for a clean, traceable release.

## 1) Prepare the release

- Ensure the working tree is clean.
- Update the version in `Cargo.toml`.
- Update `docs/README.md` if any user-facing behavior changed.
- Add or update tests for changes.

## 2) Validate locally

- Run the test suite.
- Build a release binary to ensure it compiles.

## 3) Update changelog notes

- Summarize user-facing changes in your release notes.
- Include any new or changed CLI commands and examples.

## 4) Tag the release

- Create a git tag matching the version (for example, `v1.2.3`) and push it:
  `git tag v1.2.3 && git push origin v1.2.3`.
- The Release workflow builds `dvlg-x86_64-linux.tar.gz`, `dvlg-aarch64-linux.tar.gz` and
  `dvlg-x86_64-windows.zip`, each with a `.sha256` file, and attaches them to the GitHub release.
  It uses the built-in workflow token (`permissions: contents: write`); no secret is needed.

## 5) Post-release checks

- The installers always fetch the latest release, so check them on clean machines:
  - Linux: `curl -fsSL https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.sh | sh`
  - Windows: `irm https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.ps1 | iex`
- Run `dvlg --version` and `dvlg setup --local`.
