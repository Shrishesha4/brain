# Contributing to Brain

Bug reports, ideas and pull requests are welcome. For anything bigger than a fix, please open an issue first, so nobody
builds something that doesn't fit.

## What fits

Brain gives coding agents a shared memory and keeps an eye on the disk they fill. It stays local, small, and usable without
AI. The clean-up has one rule above all others: when in doubt, leave it alone.

## Build

You need a Mac with Apple silicon and Apple's command line tools. [mise](https://mise.jdx.dev) brings Rust, Node and pnpm:

    mise install
    cd app && pnpm install && cd ..

    mise run test       # all Rust tests
    mise run check      # lint, and the window's types
    mise run build      # the service and the app, without installing them
    mise run package    # the release package in build/

To work on the window, run `pnpm dev` in `app/` and open <http://localhost:5199>. In a browser it shows sample data and can't
touch your files.

## Never test on real notes

`BRAIN_HOME` replaces the home folder, for everything Brain reads and writes:

    BRAIN_HOME=$(mktemp -d) target/release/brain status

The tests do this too. Please keep it that way, above all for anything that deletes.

## Before you open a pull request

- `mise run test` and `mise run check` pass.
- New behaviour has a test. For the clean-up, also test what must *not* be deleted.
- No real names, paths or keys in tests, samples or pictures.
- One change per pull request, in the style of the code around it.

[How it works](docs/architecture.md) explains the parts. Your contribution is published under the [MIT licence](LICENSE).

## Making a release

1. Set the version in `Cargo.toml` and `app/src-tauri/tauri.conf.json`, run `cargo check`, and update `CHANGELOG.md` and the
   install commands in `README.md`.
2. Run `mise run package`.
3. Tag the commit `v<version>` and attach the zip to a GitHub release. Mark alphas and betas as pre-releases.
4. Run `packaging/homebrew.sh <folder of the Homebrew tap>`, look at what changed there, and push it.
