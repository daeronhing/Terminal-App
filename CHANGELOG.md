# Changelog

All notable changes to rterm are recorded here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and rterm uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.1.1] - 2026-12-18

### Changed
- The window title is always "Terminal App". It no longer follows the focused pane's title or working directory. Tab labels still do.

## [1.1.0] - 2026-12-18

### Added
- **Default terminal:** rterm can be the Windows default terminal. Console programs (cmd, PowerShell, `.bat` files, console apps) then open as tabs in rterm, and a program that starts while rterm is open lands in the same window.
  - Turn it on or off under **Settings → Use rterm as the Windows default terminal**, or with the installer option.
  - Needs Windows Terminal installed, because rterm uses its console component. Programs run as administrator still open in the classic console.
  - Uninstalling rterm hands the choice back to Windows.
- **"Open rterm here":** an Explorer right-click item on folders, folder backgrounds and drives (installer option).
- **Ctrl+Alt+T** opens rterm from anywhere (installer option, through the Start menu shortcut).
- **Start at sign-in:** an optional installer task.
- **Command line:** `rterm --dir <folder>` starts in a given folder. `--set-default` and `--unset-default` switch the default terminal.

## [1.0.0] - 2026-12-18

First versioned release.

### Added
- **Window and shells:** a native Windows terminal window. Each pane runs a real shell through ConPTY, with 256-colour and truecolour support.
- **Default shell:** Nushell, falling back to Git Bash and then `cmd.exe`.
- **Tabs:** create, close and switch tabs, including `Ctrl+Alt+1…9` to jump to a tab.
- **Tab names:** rename a tab by double-clicking it, from its right-click menu, or with `Ctrl+Shift+R`.
- **Split panes:** split side by side (`Alt+Shift+=`) or top/bottom (`Alt+Shift+-`). `Alt+Arrow` moves focus and `Alt+Shift+Arrow` resizes.
- **Mouse:** select text by dragging or double-clicking, scroll back with the wheel or `Shift+PgUp/PgDn`, and copy/paste with `Ctrl+Shift+C/V`.
- **Right-click menus:** right-clicking a pane opens a menu (copy, paste, split, rename, close). Right-clicking never pastes on its own.
- **Menu bar:** File, Edit, View, Keys and Help menus. Each item shows its shortcut.
- **Keybindings window (`Ctrl+Shift+K`):** change any hotkey. Conflicting bindings are removed automatically, and each hotkey can be reset to its default.
- **Settings window (`Ctrl+,`):**
  - font family, chosen from installed fonts, and font size
  - palette presets: Campbell, One Half Dark, Solarized Dark, Gruvbox Dark and Tango Light
  - colour pickers for the background, text, cursor and the 16 ANSI colours
- **Saving settings:** settings apply immediately and are saved to `%APPDATA%\rterm\config.toml`. A `config.toml` next to the exe takes priority, for portable use.
- **Title bar:** the Windows title bar follows the palette, so the minimise, maximise and close buttons stay visible.
- **About window:** Help → About shows the version, the shell in use and where the config file is.
- **Installer:** `build-installer.ps1` builds an Inno Setup installer that:
  - installs per user by default
  - adds Start menu and desktop shortcuts
  - registers an uninstaller
  - offers to install Nushell when it's missing
- **App icon:** shown on the exe, the window and the shortcuts.
