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
- The Release workflow builds static Linux binaries (`dvlg-x86_64-linux.tar.gz`,
  `dvlg-aarch64-linux.tar.gz`) with `.sha256` files and attaches them to the GitHub release.
  It needs the `RELEASE_PAT` secret.

## 5) Post-release checks

- `install.sh` always installs the latest release, so check it on a clean machine:
  `curl -fsSL https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.sh | sh`
- Run `dvlg --version` and `dvlg setup --local`.
