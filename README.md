# rterm

A small Windows terminal written in Rust, with tabs and split panes.

- Each pane runs a real shell through Windows ConPTY ([`alacritty_terminal`](https://crates.io/crates/alacritty_terminal) does the VT parsing, grid and scrollback).
- The window, tab bar and rendering use [`egui`/`eframe`](https://crates.io/crates/eframe).
- The default shell is **Nushell** (`nu.exe`). If Nushell isn't installed it falls back to Git Bash, then `cmd.exe`.

## Build and run

```powershell
cargo build --release
.\target\release\rterm.exe
```

Run the tests with `cargo test`.

## Hotkeys

| Action | Keys |
|---|---|
| New tab | `Ctrl+Shift+T` |
| Close pane (closes the tab when it's the last pane) | `Ctrl+Shift+W` |
| Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Go to tab 1–9 | `Ctrl+Alt+1` … `Ctrl+Alt+9` |
| Split side by side | `Alt+Shift+=` |
| Split top / bottom | `Alt+Shift+-` |
| Move focus between panes | `Alt+Arrow` |
| Resize the focused pane | `Alt+Shift+Arrow` |
| Copy selection / paste | `Ctrl+Shift+C` / `Ctrl+Shift+V` (`Ctrl+V` also pastes) |
| Scroll back | `Shift+PgUp` / `Shift+PgDn`, mouse wheel |
| Font size bigger / smaller / reset | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |

Mouse controls:
- Click a pane to focus it.
- Drag to select text. Double-click selects a word.
- Right-click copies the selection, or pastes when nothing is selected.

Typing `exit` in a shell closes its pane.

## Configuration

To configure rterm, put an optional `config.toml` next to `rterm.exe`. Every field is optional:

```toml
shell = 'C:\Program Files\Git\bin\bash.exe'   # default: nu.exe
args = ["--login", "-i"]
font_size = 15.0
font_path = 'C:\Windows\Fonts\consola.ttf'    # default: Cascadia Mono, then Consolas
scrollback = 10000
```

To log the key events rterm receives to stderr, set `RTERM_DEBUG=1`.

## Layout

| File | Purpose |
|---|---|
| `src/main.rs` | Window setup |
| `src/app.rs` | Tab bar, hotkeys, mouse, terminal events |
| `src/layout.rs` | Split-pane tree (split, remove, rects, neighbour, resize) |
| `src/tabs.rs` | Tab list and per-tab focus |
| `src/pane.rs` | ConPTY shell and terminal state for one pane |
| `src/render.rs` | Painting the cell grid, cursor and selection |
| `src/input.rs` | Keys → xterm byte sequences |
| `src/colors.rs` | 256-colour palette |
| `src/config.rs` | `config.toml` and shell discovery |
