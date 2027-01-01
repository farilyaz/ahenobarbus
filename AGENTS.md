# Working on aheno

A short guide for AI coding agents. People: see [README.md](README.md) and [docs/details.md](docs/details.md).

## Build and test

- Rust 1.82 or newer. macOS and Linux build the whole tool; Windows builds `src/windows.rs`.
- `cargo test --locked -- --test-threads 2` — the tests use made-up readings and `sleep`, so they never strain the Mac.
- Before a pull request, run what CI runs: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`.
- Scripts in `scripts/` that start real jobs are described in [scripts/README.md](scripts/README.md); `scripts/crash.py` overloads the Mac on purpose. Ask before running any of them.

## Rules the code keeps

- Nothing is ever killed. Jobs are slowed first, paused last, and continue by themselves.
- With little to do, every job runs at full speed.
- Only a person turns protection on: `aheno setup` asks for one click.
- The docs must not promise more than [docs/tests.md](docs/tests.md) proves. Say "early" and link the limits.
- `src/policy.rs` decides and makes no system calls. Keep it that way, so every platform can test it.
- Small, plain-English comments; match the style of the file you are in.

## Where things are

- `src/policy.rs` decides · `src/guard.rs` acts · `src/os.rs` asks the system, `src/mac.rs` and `src/linux.rs` answer · `src/windows.rs` and `src/windows/` are Windows
- `src/balance.rs` recognises heavy commands and handles hooks · `src/ui.rs` and `src/bars.rs` draw the dashboard · `src/history.rs` is the log
- `docs/details.md` how it works · `docs/tests.md` what is proven · `CHANGELOG.md` plain-English changes
- The instructions for AI agents that use aheno are in [site/agents.md](site/agents.md), served at https://www.aheno.xyz/agents.md

## Issues

Issues labelled `good first issue` are meant for newcomers. Leave a comment before starting one, so two people do not do the same.
