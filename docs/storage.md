# Storage

The storage page measures your disk once a day, shows what grew, and offers to clean up. Nothing is deleted until you press
the button. `brain storage list` shows the same list in a terminal and can't delete anything.

## What it offers

| Group | Examples |
|---|---|
| Downloads | npm, pnpm, Homebrew, Python, Rust, Go, Gradle, Flutter |
| Builds | `node_modules`, `target`, `.next`, `.venv`, Xcode's build files |
| Docker | Build cache, and images no container uses |
| Temporary files | Temporary folders, including the scratch files of coding agents |
| Coding agents | Versions replaced by an update, and old logs |
| Apps | Caches that an app fills again |
| Leftovers | Files in your Library that no installed app owns, and login items whose program is gone |

These are deleted for good, because they can be downloaded or built again. Apps you uninstall here and leftovers go to the
Trash instead.

## What it never offers

- your code, your documents and old chats
- Docker volumes, because databases live there. They are measured, never cleaned
- a build folder that git doesn't ignore, or that holds a file git tracks
- the data of OrbStack and Docker Desktop

## How it avoids mistakes

- Anything in use is locked: files open in a program, caches of a tool that is running, projects where something is
  running, and open Claude Code sessions. If macOS doesn't say what is open, all temporary files count as open.
- Temporary files changed in the last day are locked. They are only selected for you after three days without a change.
- A project's build files are only selected for you after 30 days without work on it.
- Everything is looked up again at the moment you press the button. What is no longer on the list is left alone.
- Links are never followed, and nothing outside your home folder and the temporary folders is deleted.

The sizes are what you would really get back. Copies made by macOS share their space, so a folder can look much bigger in
other tools.

It is still an alpha. Read the list before you press the button, and have a backup.

To measure the data of protected apps, macOS asks for Full Disk Access. The page works without it and says what is missing.
