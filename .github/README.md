<h1 align="center">hr2d2</h1>

**hr2d2 is my personal fork of [herdr](https://github.com/herdrdev/herdr)**, the terminal runtime for coding agents.

It adds one feature to herdr: **user-defined, collapsible space groups in the sidebar**.

- Based on herdr **v0.9.5**.
- Not affiliated with or endorsed by the herdr project.
- The binary is still called `herdr`: everything else (commands, config, docs) works like upstream.

## What it adds: space groups

Group the spaces of the sidebar under named, collapsible titles.

https://github.com/user-attachments/assets/d4783c78-d607-4c07-8e18-627e96dd0d7d

**Display**

- Spaces without a group stay on top, as before.
- An expanded group shows `▾ name`, with its spaces indented below.
- A collapsed group shows `▸ name (3)`, with the status icon of its most urgent agent on the right.
- A collapsed group hides its spaces, except the active one.

**Mouse**

- Click a group title to collapse or expand it.
- Right-click a space: `Move to group...` (pick a group or `+ New group...`) and `Remove from group`.
- Right-click a group title: `Rename group`, `Collapse` / `Expand`, `Move group up`, `Move group down`, `Delete group`.
- Drag a space onto a group title to add it to that group, or between two rows to move it there.
- `Delete group` never closes spaces: they just go back to having no group.

**Behavior**

- Keyboard navigation (up/down, `previous_workspace` / `next_workspace`, `switch_workspace`) follows the displayed order and skips hidden spaces.
- A new space joins the group of the space that was active just before.
- A linked worktree always stays under its parent space and follows the parent's group.

**Storage**

Groups are client-side only. They are saved in the client preferences of each local session, so every herdr session has its own groups. There is no CLI command or API method for them.

**Limits**

- The multi-machine sidebar, the compact sidebar and the mobile layout keep the flat list.
- Running an upstream herdr binary as a client can drop the saved groups when it rewrites the client preferences.

## Install

Requirements: a Rust toolchain and **Zig 0.16.0** (used to build the vendored libghostty-vt).

```bash
git clone https://github.com/WhiteMuush/hr2d2
cd hr2d2
cargo build --release --locked
cp target/release/herdr ~/.local/bin/herdr.new
mv ~/.local/bin/herdr.new ~/.local/bin/herdr
```

The `mv` swap is atomic: a running herdr server keeps working. Detach (`ctrl+b q`) and run `herdr` again to use the new client.

**Never run `herdr update`**: it downloads the upstream release and replaces this fork. Turn the update check off in `~/.config/herdr/config.toml`:

```toml
[update]
version_check = false
```

## Staying up to date with herdr

This branch is rebased on each new stable herdr tag, then rebuilt and checked with `just check`.

## Documentation

Everything except space groups is documented by upstream: [herdr.dev/docs](https://herdr.dev/docs/) and the [original README](../README.md).

## License

herdr is licensed under the [Apache License 2.0](../LICENSE), and so is this fork.

Changes from upstream: every file modified or added by this fork is listed in the [comparison with herdr v0.9.5](https://github.com/WhiteMuush/hr2d2/compare/v0.9.5...hr2d2).
