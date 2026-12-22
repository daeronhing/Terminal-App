# rterm: project notes for Claude

rterm is a Windows terminal written in Rust with egui/eframe and alacritty_terminal. See README.md for the features and the file layout.

## Branches

Never commit directly to `main`. Each feature or fix gets its own branch, cut from `main` and named `feature/<name>` or `fix/<name>`. Do the work there, including the version bump and the CHANGELOG entry, and commit on that branch. Merge into `main` with `git merge --no-ff` and create the release tag only after the user says to merge.

## Versioning (required for every update)

rterm uses [Semantic Versioning](https://semver.org). The only place the version is stored is `version` in `Cargo.toml`. These all read it from there:
- the About window, through `crate::VERSION`
- the exe's file version, through `build.rs`/winresource
- the installer's name and version, through `build-installer.ps1`

Every change that is committed must also bump the version.

1. Choose the bump:
   - **MAJOR** (`x.0.0`): breaking changes. Examples: an existing `config.toml` stops loading or loses settings, a config key is renamed or removed, a default hotkey is reassigned to a different action, or a feature is removed.
   - **MINOR** (`1.x.0`): new features or new options that stay backwards compatible. Examples: a new menu item, setting, action, hotkey or palette preset.
   - **PATCH** (`1.0.x`): bug fixes and small polish with no new features. This covers docs-only changes too, if they ship.
   - If one change contains several kinds, use the highest bump.
2. Update `version` in `Cargo.toml`, then run `cargo build` so that `Cargo.lock` picks up the new version.
3. Add an entry to `CHANGELOG.md`:
   - Put it under a new `## [x.y.z] - YYYY-MM-DD` heading, below `## [Unreleased]`.
   - Use the Added / Changed / Fixed / Removed sections.
4. Commit on the feature branch. After the user approves the merge into `main`, create an annotated tag on `main`: `git tag -a vX.Y.Z -m "rterm X.Y.Z"`.
5. Rebuild the installer with `.\build-installer.ps1`, which produces `dist\rterm-setup-X.Y.Z.exe`.
6. When the user asks to push, use `git push --follow-tags origin main`. Pushing `main` publishes: `.github/workflows/release.yml` tests, builds the installer and creates the public GitHub release `vX.Y.Z`, using that version's CHANGELOG entry as the notes. It publishes nothing if that version is already released.

When the user asks for several changes before a commit, make one bump that covers all of them.

## Build and test

- `cargo test` runs the unit tests (layout, tabs, keybinds, palette, input).
- `cargo build --release` builds the app. It fails if `rterm.exe` is still running, so close it first.
- `.\build-installer.ps1` builds the installer. It needs Inno Setup 6.
