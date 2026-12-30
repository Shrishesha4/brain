# Notes and folders

## Where things are

| | Normal place | Change it with |
|---|---|---|
| Notes | `~/dev/.brain` | `brain folders notes <folder>` |
| Work projects | `~/dev/work` | `brain folders work <folder>` |
| Personal projects | `~/dev/personal` | `brain folders personal <folder>` |

Every folder directly inside the work or personal folder is a project. The three can't be inside one another. Changing one
moves nothing on disk. Restart the service and your agents afterwards:

    launchctl kickstart -k gui/$(id -u)/fyi.shesha.brain

The setting is in `~/Library/Application Support/brain/folders.json`. If that file is damaged, Brain stops and says so. It
doesn't fall back to other folders.

## The notes folder

    ~/dev/.brain/
      RULES.md                      your rules for every agent
      global/                       notes that every project sees
      work/<project>/notes/         facts and decisions
      work/<project>/handoffs/      where an agent stopped
      work/<project>/memory/        memories brought in from other tools
      work/<project>/sessions/      old sessions brought in from elsewhere
      work/_shared/notes/           notes for all work projects
      personal/…                    the same for personal projects
      .history/                     earlier versions of changed and deleted notes

These are ordinary Markdown files. Edit them in the app or any editor, and put the folder in git if you like. It is what
matters: back it up.

## What is read

- your notes
- Markdown files in projects that git tracks, or would track. Files git ignores are left out
- the last 300 commit messages of each project, and its `TODO`, `FIXME` and `HACK` lines
- Claude Code sessions in `~/.claude/projects` and Codex sessions in `~/.codex/sessions`, if they were started inside your
  work or personal folder

A project has to be a git repository for its docs, commits and to-dos to be read. Brain never changes your projects.

The index is in `~/Library/Application Support/brain`. If you delete it, it is made again, except for sessions whose log is
gone by then.

## Keys and passwords

Before anything is stored, indexed or given to an agent, Brain replaces what looks like a credential with `[REDACTED]`:
known key formats, private keys, passwords in addresses, `password = …` and long random text. The files it reads stay as
they are.

This is a safety net and can miss something. Don't write secrets into notes.
