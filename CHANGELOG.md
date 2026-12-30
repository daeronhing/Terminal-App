# Changelog

All notable changes to rterm are recorded here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and rterm uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.4.0] - 2026-12-30

### Added
- A sound plays when an SSH session connects, and another when it disconnects or the connection drops. They are Windows' own Device Connect and Device Disconnect sounds. Turn them off with **Settings → Play a sound when SSH connects or disconnects**.

## [1.3.1] - 2026-12-22

### Changed
- Installers are now published automatically on the [Releases page](https://github.com/daeronhing/Terminal-App/releases). The app itself is unchanged.

## [1.3.0] - 2026-12-22

### Added
- The SSH badge shows the connection's latency in milliseconds. It's the round trip of ssh's own keep-alive, measured every 2 seconds while the server is quiet.
- The SSH badge turns amber and says "Not responding" when the server stops answering, before the connection is given up.

### Changed
- A dead SSH connection is noticed much sooner: "Not responding" after about 2 to 4 seconds, and reconnecting after about 12 seconds instead of 30 to 40. To allow longer, pass your own `-o ServerAliveInterval=` and `-o ServerAliveCountMax=`.

### Fixed
- Selecting text with the mouse starts at the character where you pressed the button, instead of a few characters further on.

## [1.2.2] - 2026-12-22

### Fixed
- Win+Shift+Arrow now moves the window fully onto the other monitor when the monitors use different display scaling. It used to stop halfway across, at the wrong size.

## [1.2.1] - 2026-12-22

### Fixed
- Dragging the window between monitors with different display scaling no longer sticks at the boundary or changes the window's size.

## [1.2.0] - 2026-12-18

### Added
- **SSH sessions:** typing `ssh user@host` in an rterm tab now shows the connection's status and reconnects by itself.
  - **Status:** a badge in the pane's corner shows connecting, connected (with a timer), connection lost (with a countdown) or couldn't connect. The tab shows a matching dot.
  - **Auto-reconnect:** if a connected session drops, rterm reconnects with back-off (1, 2, 4, 8, 15, then every 30 seconds) until you leave on purpose. Typing `exit` on the remote side ends it. Ctrl+C or **Stop reconnecting** stops a reconnect.
  - **Credentials stay in memory:** passwords and key passphrases are asked once and kept only in the helper's memory, so reconnects need no typing. They're erased when the session ends and gone when the tab or rterm closes. Nothing is saved to disk, and one-time codes are never kept.
  - **How it works:** a small helper (`shim\ssh.exe`) runs Windows' own OpenSSH with your exact arguments, so `~/.ssh/config`, keys, ssh-agent and known_hosts work as before. `ssh host command` and other non-interactive uses run unchanged.
  - **Troubleshooting:** set `RTERM_SSH_LOG` to a file path to log what the helper decides. Passwords are never logged.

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
