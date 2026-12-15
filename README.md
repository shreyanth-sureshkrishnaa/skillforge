# skillforge

A compact terminal UI for managing and syncing OpenCode skills between a local skill library and `~/.config/opencode/skills/`.

## Features

- **Three-pane layout**: Browse your Library and Global skills side by side with a scrollable Markdown inspector.
- **Sync state detection**: Content-based directory fingerprinting distinguishes `SYNC`, `DIFF` (with `library newer`, `global newer`, or `diverged` hints), `VAULT` (library only), and `LOCAL` (global only).
- **Copy or symlink**: Toggle between recursive copy and symlink transfers (`m`), with canonical-path guards to prevent self-overwrite.
- **Live search & filtering**: Filter skills in real time (`/`) or cycle state filters (`f`: `all`, `diff`, `unsynced`, `warnings`).
- **Batch operations & safety**: Mark individual skills (`Space`) or all visible skills (`a`), with confirmation prompts before removing from Global or overwriting modified skills.
- **Scaffolding & editing**: Create new skill templates (`n`) or open `SKILL.md` directly in `$VISUAL` / `$EDITOR` (`e`).
- **First-run onboarding**: Scans common skill directories (`~/skills`, `~/.agents/skills`, `~/.claude/skills`, etc.) or accepts a custom path.

## Installation

Requires Rust (edition 2024).

```bash
cargo build --release
```

Run directly with:

```bash
cargo run
```

Or install the binary to `~/.cargo/bin`:

```bash
cargo install --path .
```

## Configuration

Settings are saved to `~/.config/skillforge/config.toml`:

```toml
global_skills_dir = "/home/user/.config/opencode/skills"
collection_dir = "/home/user/skills"
transfer_mode = "copy" # or "symlink"
```

## Keybindings

| Key | Action |
| --- | --- |
| `Tab` / `h` / `l` | Cycle focus: Library -> Global -> Inspector |
| `j` / `k` / `Up` / `Down` | Move selection (or scroll when Inspector is focused) |
| `J` / `K` / `PgDn` / `PgUp` | Scroll Inspector preview from any pane |
| `Space` / `a` | Mark item / toggle mark all in active pane |
| `Enter` / `d` | Deploy selected to Global |
| `Enter` / `p` | Pull selected to Library |
| `x` | Remove selected from Global (with confirmation) |
| `e` | Open `SKILL.md` in `$VISUAL` / `$EDITOR` |
| `/` | Live search by skill name or description |
| `f` | Cycle filter (`all` -> `diff` -> `unsynced` -> `warnings`) |
| `m` | Toggle transfer mode (`copy` <-> `symlink`) |
| `n` | Scaffold a new skill in Library |
| `c` | Change Library directory path |
| `r` | Refresh skill scan |
| `Esc` | Clear active selection, search, or filter |
| `?` | Toggle keyboard shortcuts modal |
| `q` | Quit |
