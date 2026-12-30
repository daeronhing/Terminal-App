# rterm

A small Windows terminal written in Rust, with tabs and split panes.

- Each pane runs a real shell through Windows ConPTY ([`alacritty_terminal`](https://crates.io/crates/alacritty_terminal) does the VT parsing, grid and scrollback).
- The window, tab bar and rendering use [`egui`/`eframe`](https://crates.io/crates/eframe).
- The default shell is **Nushell** (`nu.exe`). If Nushell isn't installed it falls back to Git Bash, then `cmd.exe`.

## SSH sessions

Type `ssh` in any rterm tab as usual. rterm adds the following on top:

- **Status:** a badge in the pane's top-right corner shows the connection state, and the tab shows a matching dot.
  - Green: connected, with the session time and latency in ms.
  - Amber: connecting, reconnecting, or not responding (the server has stopped answering).
  - Red: connection lost (with a countdown), or couldn't connect.
- **Latency:** the round trip of ssh's own keep-alive, so it includes any jump hosts. ssh only sends one after 2 seconds without output, so the number doesn't change while output keeps coming. It isn't shown with `ssh -q`.
- **Sounds:** one sound plays when a session connects or reconnects, and another when it ends or the connection drops. Retries and connections that never succeeded are silent.
  - They are the *Device Connect* and *Device Disconnect* sounds of your Windows sound scheme, so you can change them in Windows' Sound settings.
  - Turn them off with **Settings → Play a sound when SSH connects or disconnects**.
- **Auto-reconnect:** if the connection drops, rterm reconnects by itself until you end the session.
  - A dead link shows "Not responding" after about 2 to 4 seconds and is dropped after about 12. To allow longer, for example on a patchy mobile connection, add `-o ServerAliveInterval=10` to your command.
  - Type `exit` on the remote side to end it normally.
  - Press Ctrl+C or click **Stop reconnecting** while it's waiting to give up.
  - rterm doesn't retry a connection that never succeeded, for example a wrong password or an unreachable host.
- **Passwords and passphrases:** rterm asks for each one once, without echoing it, and keeps it only in memory so reconnects are automatic.
  - It's erased when the session ends and gone when the tab or rterm closes.
  - It's never written to disk.
  - One-time codes and host-key questions are asked every time.

Behind the scenes, rterm puts a small helper named `ssh.exe` first on each tab's PATH. The helper runs Windows' built-in OpenSSH with exactly your arguments, so your `~/.ssh/config`, keys and ssh-agent keep working. A remote command (`ssh host uptime`) runs untouched, without status or reconnect. Git Bash puts its own `ssh` first on PATH, so these extras don't apply in Git Bash tabs.

## Make rterm your default terminal

- **Default terminal:** turn on **Settings → Use rterm as the Windows default terminal**, or tick it in the installer. After that, anything that opens a console window opens as a tab in rterm instead: `cmd`, PowerShell, `.bat` files, console apps and the Run dialog.
  - This needs Windows Terminal installed, because rterm uses its console component. It doesn't need to be running.
  - Programs started as administrator still use the classic console, because Windows doesn't hand those off.
  - To undo it, untick the setting or uninstall rterm. Either way the choice goes back to Windows.
- **Open rterm here:** right-click a folder, the empty space inside one, or a drive in Explorer.
- **Ctrl+Alt+T:** opens rterm from anywhere (installer option).
- **Start at sign-in:** installer option.
- **`rterm --dir C:\some\folder`:** opens in that folder.

## Versioning

rterm follows [Semantic Versioning](https://semver.org). The current version appears in **Help → About**, the exe's file properties and the installer's file name. [CHANGELOG.md](CHANGELOG.md) lists what changed in each release, and every release has a matching git tag (`v1.0.0`, …).

## Build and run

```powershell
cargo build --release
.\target\release\rterm.exe
```

Run the tests with `cargo test`.

## Windows installer

Download the latest installer from the [Releases page](https://github.com/daeronhing/Terminal-App/releases/latest). GitHub builds and publishes it whenever a new version reaches `main` (see `.github/workflows/release.yml`).

To build it yourself:

```powershell
winget install JRSoftware.InnoSetup   # one-time
.\build-installer.ps1
```

`build-installer.ps1` builds the release exe and writes `dist\rterm-setup-<version>.exe`, taking the version from `Cargo.toml`. The installer:

- installs for the current user by default, with no admin prompt. You can choose "all users" in the dialog instead.
- adds a Start menu shortcut, plus a desktop shortcut if you tick it.
- offers to install Nushell with winget, but only when Nushell isn't already installed.
- registers an uninstaller in *Settings → Apps*. Uninstalling keeps your settings in `%APPDATA%\rterm`.

It also supports silent installs: `rterm-setup-0.1.0.exe /VERYSILENT /CURRENTUSER`.

The installer script is `installer\rterm.iss`. To regenerate the app icon (`assets\icon.ico` / `icon.png`), run `python tools\make_icon.py`.

## Menu bar

- **File:** new tab, close pane, Settings…, Keybindings…, Exit
- **Edit:** copy, paste
- **View:** splits, tab switching, font size
- **Keys:** a quick list of every current hotkey
- **Help:** About rterm (version, shell, config location)

Each menu item shows its current shortcut.

## Settings (`Ctrl+,`)

Changes apply immediately and are saved to `config.toml` automatically.

- **Font family:** pick any installed font. "Monospace only" hides proportional fonts, which misalign in a terminal. "Built-in (Hack)" uses egui's own font.
- **Font size:** 6–48 pt.
- **Palette:** choose a preset (Campbell, One Half Dark, Solarized Dark, Gruvbox Dark, Tango Light), then adjust the background, text, cursor or any of the 16 ANSI colours. Editing a colour renames the palette to "Custom".
- **Reset to defaults** restores the font and colours.

## Keybindings (`Ctrl+Shift+K`)

Every hotkey below can be changed:
- Click a shortcut and press the new key combination. `Esc` cancels.
- `✕` unbinds an action, and `↺` restores its default.
- If the new combination was already used by another action, that action is unbound and the status line says so.

## Default hotkeys

| Action | Keys |
|---|---|
| New tab | `Ctrl+Shift+T` |
| Close pane (closes the tab when it's the last pane) | `Ctrl+Shift+W` |
| Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Rename tab | `Ctrl+Shift+R` (or double-click the tab) |
| Go to tab 1–9 | `Ctrl+Alt+1` … `Ctrl+Alt+9` |
| Split side by side | `Alt+Shift+=` |
| Split top / bottom | `Alt+Shift+-` |
| Move focus between panes | `Alt+Arrow` |
| Resize the focused pane | `Alt+Shift+Arrow` |
| Copy selection / paste | `Ctrl+Shift+C` / `Ctrl+Shift+V` (`Ctrl+V` also pastes) |
| Scroll back | `Shift+PgUp` / `Shift+PgDn`, mouse wheel |
| Font size bigger / smaller / reset | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |
| Settings / Keybindings | `Ctrl+,` / `Ctrl+Shift+K` |

Mouse controls:
- Click a pane to focus it.
- Drag to select text. Double-click selects a word.
- Right-click a pane to open a menu: Copy, Paste, splits, Rename tab, Close pane. Right-clicking never pastes by itself.
- Double-click a tab to rename it. Enter saves the name, Esc cancels, and an empty name goes back to the shell's own title. Right-clicking a tab offers Rename, Use automatic name and Close.

The Windows title bar takes its colours from the palette's background and text. On a dark palette the minimise, maximise and close buttons turn light so they stay visible. Windows 10 only gets the dark/light switch, because it can't colour the title bar.

Typing `exit` in a shell closes its pane.

## Configuration

Settings live in `%APPDATA%\rterm\config.toml`. If a `config.toml` exists next to `rterm.exe`, rterm uses that file instead (portable mode). The Settings and Keybindings windows write the file, and **Open config folder** in Settings shows you where it is. You can also edit it by hand; every field is optional:

```toml
shell = 'C:\Program Files\Git\bin\bash.exe'   # default: nu.exe
args = ["--login", "-i"]
font_size = 15.0
font_path = 'C:\Windows\Fonts\consola.ttf'    # default: Cascadia Mono, then Consolas; "builtin" = Hack
scrollback = 10000
palette_name = "Gruvbox Dark"
ssh_sounds = true                             # false = no sound when SSH connects or disconnects

[keybindings]          # only bindings that differ from the defaults; "" = unbound
new_tab = "Ctrl+N"
split_down = "Alt+Shift+-"

[palette]
foreground = "#ebdbb2"
background = "#282828"
cursor = "#ebdbb2"
ansi = ["#282828", "#cc241d", ...]   # 16 colours: 8 normal, then 8 bright
```

When you edit the file by hand, restart rterm to apply the changes.

To log the key events rterm receives to stderr, set `RTERM_DEBUG=1`.

## Layout

| File | Purpose |
|---|---|
| `src/main.rs` | Window setup |
| `src/app.rs` | Tab bar, hotkey dispatch, mouse, terminal events |
| `src/settings_ui.rs` | Menu bar, Settings and Keybindings windows, autosave |
| `src/keybinds.rs` | Actions, key chords, default bindings |
| `src/fonts.rs` | Finding installed fonts and loading the chosen one |
| `src/layout.rs` | Split-pane tree (split, remove, rects, neighbour, resize) |
| `src/tabs.rs` | Tab list and per-tab focus |
| `src/pane.rs` | ConPTY shell and terminal state for one pane |
| `src/render.rs` | Painting the cell grid, cursor and selection |
| `src/input.rs` | Keys → xterm byte sequences |
| `src/colors.rs` | Palettes, presets and the 256-colour table |
| `src/config.rs` | `config.toml` and shell discovery |
