# Connecting agents

Brain speaks [MCP](https://modelcontextprotocol.io) over standard input and output. Each agent starts its own small
`brain mcp`, so there is no port and no password.

With Homebrew, the program is `/opt/homebrew/bin/brain`:

    claude mcp add --scope user brain -- /opt/homebrew/bin/brain mcp
    codex mcp add brain -- /opt/homebrew/bin/brain mcp

If you installed it with `install.sh`, it is `~/.local/bin/brain` instead.

For any other agent, add a server that runs that command with the argument `mcp`. Many of them use a file like this, and need
the full path:

```json
{ "mcpServers": { "brain": { "command": "/opt/homebrew/bin/brain", "args": ["mcp"] } } }
```

Agents that were already open must be restarted.

## The tools

| Tool | What it does |
|---|---|
| `brain_context` | A project's state: languages, branch, recent commits, latest handoffs and a list of its notes |
| `brain_search` | Searches notes, handoffs, memories, docs, commits, to-dos and old sessions |
| `brain_read` | Reads one of them |
| `brain_projects` | Lists the projects visible from here |
| `brain_handoff` | Leaves a handoff for the next agent |
| `brain_save_note` | Saves a lasting fact or decision |

Only the last two write, and only to your notes folder. Replacing a note keeps the old version.

## Which project it is in

Brain goes by the folder the agent was started in. Inside a work project it sees that project, other work projects and your
global notes, but nothing personal, and the other way round. Started anywhere else, the agent has to name the area with
every call.

## Telling agents to use it

They see the tools by themselves. A line in your `CLAUDE.md` or `AGENTS.md` makes it a habit:

```md
Use the shared brain (the `brain` MCP tools). Call `brain_context` before starting work in a project, and `brain_search`
for past decisions. When you finish something substantial or stop partway, leave a `brain_handoff`. Never put keys or
passwords in it.
```
