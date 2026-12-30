# How it works

    notes folder ─┐
    projects ─────┼─▶ brain serve ─▶ index (SQLite) ◀─ brain mcp ◀─ each agent
    agent logs ───┘                        ▲
                                           └────────── Brain.app

| Part | What it is |
|---|---|
| `crates/core` | The library: notes, projects, masking, index, search, storage, AI |
| `crates/cli` | The `brain` program: commands, the service and the agents' connection |
| `app/src-tauri` | The window's Rust side, with [Tauri](https://tauri.app) |
| `app/src` | The window itself, in Svelte |

**The service** waits for file events and reads only what changed. It opens the index when there is work and closes it
again, so it uses next to nothing while idle.

**The Markdown files are the truth.** The index can be made again from them. The exception is a session whose log was
deleted: the index has the only copy, so a new index format carries the old one over.

**Each reader opens the index itself.** The app and the agents don't talk to the service, so they work when it is stopped.

## The index

Documents are split into passages, and SQLite's full-text search finds them. A passage's id contains its document and puts
notes and docs before sessions, and new sessions before old ones. A search can therefore rank first and read only the
passages it shows. On an M4 with 38,000 passages, that takes 7 to 17 ms.

## Work and personal

`brain mcp` looks at the folder it was started in and decides once which area it belongs to. Every call checks that area
again, so an agent can't ask for the other one by naming it. This keeps notes from mixing. It isn't a wall against a hostile
program: anything that runs as you can read your files.

## Decisions

- **No network port.** Only a program that you start can connect.
- **Text search, no embeddings.** It is fast, needs no model, and finds the exact names that code is full of.
- **Masking on the way in**, so a key never reaches the index.
- **git is only read.** Its hooks and helper programs are switched off, because a cloned repository could name its own.
