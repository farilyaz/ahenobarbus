# Scripts

This folder holds the experiment scripts used to measure aheno on a real Mac, plus two release scripts for the maintainer. All of them are **macOS-only**.

For the automatic tests (`cargo test`), which use made-up readings and `sleep` commands and never strain your Mac, see [`docs/details.md#develop`](../docs/details.md#develop).

> **Warning: `crash.py` can hang your Mac and require a forced restart.**
> It intentionally starts growing memory-heavy dummy jobs until the machine struggles (even without protection). Save your work and close your apps before running it.

## Experiment scripts

Run these from the repository root. Scripts that need `cargo build --release` invoke `target/release/aheno` (or take its path as an argument).

| Script | What it measures | Rough duration | Needs `cargo build --release`? | OS | Machine strain | Published results |
| --- | --- | --- | --- | --- | --- | --- |
| `trial.py` | Compares dummy jobs that allocate, hold, and release memory with and without the guard, swapping order each round | ~30–60 s (2 rounds × 3 jobs, configurable; 40 s safety cap per run) | Yes | macOS | Moderate (default: 3 × 500 MB, stops early if free memory drops below `--stop-below` 22%) | [`docs/details.md#develop`](../docs/details.md#develop) (usage only) |
| `live.py` | Runs three small real jobs with the guard targeting only those jobs and opens the live `aheno top` dashboard | ~1 min (jobs run 54–60 s) | Yes | macOS | Light–moderate (3 jobs capped at 150 MB each; exits early if free memory < 25%) | [`docs/details.md#develop`](../docs/details.md#develop) (usage only) |
| `swarm.py` | Tests six pretend agents launching growing 200 MB jobs at once without queuing, with and without the guard | ~1–2 min (150 s safety cap per run) | Yes | macOS | Moderate–high (6 × 200 MB + 1 busy core each; exits early if free memory < 35%) | [`docs/tests.md#growing-jobs`](../docs/tests.md#growing-jobs) |
| `compare.py` | Measures how queuing via `aheno hook` changes peak memory, process count, and `/usr/bin/true` launch latency for six parallel 120 MB jobs | ~1 min (two runs back to back) | Yes | macOS | Moderate (6 × 120 MB, 4 processes each, ~3 s CPU per process) | [`docs/details.md#taking-turns`](../docs/details.md#taking-turns), [`docs/tests.md#taking-turns`](../docs/tests.md#taking-turns) |
| `ease.py` | Checks whether the guard keeps a sustained CPU load cool by measuring macOS per-process energy (watts) and work done for two agents × 4 busy workers | 80 s per mode (`without` / `safe`) | Yes (passed as argv) | macOS | High (8 busy workers for 80 s; warms up the Mac) | [`docs/tests.md#heat`](../docs/tests.md#heat) |
| `heat.py` | Compares power draw, work per second, and work per joule with one busy worker per core on all cores vs. efficient cores only (no password needed) | ~50 s (4 rounds × 10 s + waits) | No | macOS (13+) | High (saturates all cores for 10 s per round) | [`docs/details.md#cooling`](../docs/details.md#cooling) |
| `smooth.c` | Moves six busy jobs between fast and slower cores across 32 windows while timing a pretend foreground app (3 ms/frame; late ≥ 8 ms) | ~1 min (compile + 32 windows) | No (compile with `cc -O1 -o /tmp/smooth scripts/smooth.c`) | macOS | High (6 busy CPU loops; 90 s `alarm` cap) | [`docs/tests.md#smooth-or-not`](../docs/tests.md#smooth-or-not) |
| **`crash.py`** | **Overloads the Mac with one new growing job every 2 s (up to 400–500 MB each) to test worst-case hang time and free memory** | Up to ~75–105 s per run (75 s job `alarm` + watchdog) | Yes (passed as argv) | macOS | **Very high — can hang the Mac and need a forced restart** | [`docs/tests.md#overload`](../docs/tests.md#overload) |

Notes:
- `trial.py`, `live.py`, `swarm.py`, `ease.py`, and `crash.py` isolate the guard to the dummy jobs they start (`--only` or `AHENO_TEST_AGENTS`) rather than touching your own apps.
- `crash.py` includes three safety stops (script thresholds, a detached watchdog `pkill`, and a per-job `signal.alarm`), but `without` mode can still freeze the machine before they fire.
- The `docs/tests.md` sections for CPU in strict mode and real Claude Code / Codex runs were measured manually rather than by a standalone script in this folder.

## Maintainer release scripts

These are for cutting releases on the maintainer's Mac (not for general benchmarking or local testing):

- `package.sh` — builds locked release binaries for `aarch64-apple-darwin` and `x86_64-apple-darwin`, ad-hoc signs them, checks that `$HOME` does not appear in the binary strings, and writes archives, SHA-256 checksums, and `dist/aheno.rb`.
- `package-linux.sh` — builds and packs the Linux program for one chip. CI runs it.
- `formula.sh` — writes the Homebrew formula from the packed files
- `release.sh` — checks git state, `CHANGELOG.md`, and `.claude-plugin/marketplace.json` versions, runs `cargo test --locked` and `scripts/package.sh`, waits for the GitHub Actions Windows build, smoke-tests `install.sh`, creates the GitHub release, and optionally updates the sibling site repo (`AHENO_SITE`, default `../site`).
