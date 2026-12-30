<p align="center"><img src="assets/icon.png" width="112" alt=""></p>
<h1 align="center">Brain</h1>
<p align="center">One shared memory for all your coding agents, on your Mac.</p>
<p align="center">
  <a href="https://github.com/Shrishesha4/brain/releases"><img alt="Release" src="https://img.shields.io/github/v/release/Shrishesha4/brain?include_prereleases&color=f0a23b&labelColor=17181a"></a>
  <a href="LICENSE"><img alt="MIT licence" src="https://img.shields.io/badge/licence-MIT-f0a23b?labelColor=17181a"></a>
  <img alt="macOS on Apple silicon" src="https://img.shields.io/badge/macOS-Apple%20silicon-f0a23b?labelColor=17181a">
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/project-dark.png">
  <img alt="A project in Brain with its branch, handoffs, notes and recent sessions (sample data)" src="assets/project-light.png">
</picture>

Claude Code doesn't know what Codex did yesterday, and neither knows why you chose that database last month. Brain keeps it
in one place. Agents read a project's state when they start and leave a handoff when they stop.

- **Works with any agent that speaks MCP.** Claude Code, Codex and others share the same six tools.
- **Your notes are plain Markdown** in a folder of yours. Edit them with anything. Old versions are kept.
- **It reads what is already there:** project docs, commits, to-dos, and old Claude Code and Codex sessions.
- **Work and personal stay apart.** An agent in one can't see the other.
- **Keys and passwords are masked** before anything is stored or shown to an agent.
- **Small and local.** A background service in Rust and one search index. No account, no server, no open port.
- **A storage page** shows what fills your disk, and cleans up what can be downloaded or built again.

> [!WARNING]
> This is an early alpha, tested on one Mac. Names and settings can still change. Look at what the storage page selected
> before you press the button, and have a backup.

## Install

You need a Mac with Apple silicon. It is built for macOS 13 and newer, but so far only tested on macOS 27.

With [Homebrew](https://brew.sh), this installs the `brain` command and the app, and starts the service, now and at every login:

    brew install shrishesha4/tap/brain shrishesha4/tap/brain-app
    brew services start shrishesha4/tap/brain

Brain isn't notarized, so Apple hasn't checked it. If macOS stops the app the first time, allow it in System Settings →
Privacy & Security → Open Anyway.

Then tell it where your projects are, unless they are in `~/dev/work` and `~/dev/personal`, and restart the service:

    brain folders work ~/code/acme
    brain folders personal ~/code/mine
    brew services restart shrishesha4/tap/brain

And connect your agents:

    claude mcp add --scope user brain -- "$(brew --prefix)/bin/brain" mcp
    codex mcp add brain -- "$(brew --prefix)/bin/brain" mcp

[Connecting agents](docs/agents.md) has the rest, with a few lines for your `CLAUDE.md` or `AGENTS.md`.

### Without Homebrew

    cd ~/Downloads
    curl -LO https://github.com/Shrishesha4/brain/releases/download/v0.1.0-alpha.1/brain-0.1.0-alpha.1-macos-arm64.zip
    ditto -x -k brain-0.1.0-alpha.1-macos-arm64.zip . && cd brain-0.1.0-alpha.1-macos-arm64
    ./install.sh

This puts `brain` in `~/.local/bin`, the app in `~/Applications`, and starts the service, which also starts at login. It
needs no administrator rights. `./install.sh --remove` takes it off again and leaves your notes alone.

If you download it with a browser, macOS marks it and the installer tells you what to do. In the commands above, `brain` is
then `~/.local/bin/brain`, and the installer prints the ones for your agents.

Use one way or the other. To change to Homebrew, run `./install.sh --remove` first, and connect your agents again. You can also
[build it yourself](CONTRIBUTING.md#build).

## From a terminal

| Command | What it does |
|---|---|
| `brain` | Opens the app |
| `brain search <words>` | Searches everything |
| `brain projects` | Lists your projects |
| `brain clone <url> <work\|personal>` | Clones into the right folder |
| `brain folders` | Shows or changes where things are |
| `brain status` | What is indexed, and whether the service runs |
| `brain storage` | What uses space and what grew |
| `brain storage list` | What could be cleaned. It deletes nothing |
| `brain help` | Everything else |

## Storage

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/storage-dark.png">
  <img alt="The storage page: a bar with what uses space, what grew most, and what can be cleaned (sample data)" src="assets/storage-light.png">
</picture>

Package downloads, build folders, Docker images, temporary files and what coding agents leave behind add up quickly.
[Storage](docs/storage.md) says exactly what is offered, and what never is.

## AI is optional

Search, notes and handoffs need no AI. With your own [OpenRouter](https://openrouter.ai) key, the app can also answer
questions from your notes, draft handoffs from old sessions and suggest tags. The key is kept in the Mac's Keychain, there
is a monthly limit, and work notes are left out until you allow it.

Without a key, Brain sends nothing anywhere. Your agents do send what they read to their own provider, as always.

## More

[Connecting agents](docs/agents.md) · [Notes and folders](docs/notes.md) · [Storage](docs/storage.md) ·
[How it works](docs/architecture.md) · [Contributing](CONTRIBUTING.md) · [Changes](CHANGELOG.md) · [Security](SECURITY.md) ·
[Code of conduct](CODE_OF_CONDUCT.md)

Brain is free software under the [MIT licence](LICENSE).
