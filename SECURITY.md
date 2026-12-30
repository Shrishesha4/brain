# Security

Brain reads your notes, your projects' documents and your agents' sessions, and it can delete files. Problems are taken
seriously.

Please report them privately: open the repository's **Security** tab on GitHub and choose **Report a vulnerability**. Don't
open a public issue. Say what happens and how to repeat it, without real secrets. Only the newest release gets fixes.

These are especially welcome:

- a key or password that isn't masked
- an agent that can read notes from the other area
- the clean-up offering or deleting something it shouldn't
- text in a note, session or project that makes Brain itself do something

## What Brain does

- It opens no network port. It connects to the internet only for the AI features, if you add an OpenRouter key.
- The key is kept in the Mac's Keychain. The window can set or remove it, but never read it back.
- Nothing is encrypted by Brain itself. Notes and index are files in your home folder, so turn on FileVault.
- Work and personal areas keep notes from mixing. They don't stop a program that runs as you from reading the files.
- Masking works by patterns and can miss something.

Releases aren't notarized by Apple. Each one lists the SHA-256 of its download.
