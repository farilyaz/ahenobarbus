---
name: mac-freezing
description: Fix a Mac or Linux computer that freezes, stalls, swaps, runs out of memory or gets hot while AI agents, builds or tests run. Use when the user says their computer hangs, lags or overheats with Claude Code, Codex or several agents in parallel, when builds get killed by the out-of-memory killer, when a command seems stuck or runs into its time limit, when they ask to run more agents at once safely, or when your own builds and tests make this computer struggle.
---

# Keep a computer responsive while agents work

You only see this computer while you run a command. Between your turns nobody watches it, and other agents do not know about your builds. `aheno` is a small free command-line tool that watches all the time. It makes heavy commands take turns, and slows or pauses the newest heavy jobs before the computer gets too full or hot. It never kills anything.

## 1. Check that it fits

- `uname -s` must say `Darwin` or `Linux`. Linux is new: say so. On Windows only `aheno run <command>` and `aheno check` work so far, so that heavy commands take turns and wait for memory; these steps are for Mac and Linux.
- `command -v aheno` tells you if it is there already. If so, go to step 3.
- Look at the cause first: on a Mac `sysctl -n kern.memorystatus_level` is the percentage of memory that is free, on Linux `free -h` shows it, and `ps -axo rss,pcpu,comm | sort -rn | head` lists the biggest programs on both. If one program alone uses most of the memory, closing or restarting that one is the fix. Say so instead.

## 2. Install, once the user agrees

If the user asked you to fix this or to install it, that is a yes. Otherwise say in one or two sentences what it does and ask. It needs no admin password.

    brew trust farilyaz/tap && brew install farilyaz/tap/aheno

If `brew` is missing but `cargo` is there, `cargo install aheno` works too. Do not install Homebrew or Rust for this. With neither, give the user this link, so they can install `aheno` themselves: https://github.com/farilyaz/ahenobarbus#install

## 3. Turn on the guard

    aheno setup

Tell the user first that a window opens and asks for one click, within 90 seconds. On Linux that needs `zenity`; without it, or over ssh, ask them to run `aheno setup` in their own terminal. That click is theirs: never answer it for them. It turns protection on, also after a restart, and connects Claude Code, Codex and Cursor. If they say not now, leave it and do not ask again.

Check with `aheno status`. The last line says whether the guard is on.

## 4. While you work

- Connected agents need nothing else: heavy commands wait by themselves.
- Otherwise start builds, tests and training with `aheno run <command>`. It keeps the output and the exit code.
- `aheno check <command>` says how long a command usually takes here, how to start it and how many workers fit. Use that for its time limit.
- `aheno check --json` answers `go`, `careful` or `wait`. On `wait`, do something light and ask again in a minute.
- `aheno: … has done nothing for` means the command may be stuck: look at its output before you wait longer.
- `aheno: paused` means the job is safe and continues by itself. Do not kill or restart it.
- `aheno log --today` sums up what it did, if the user asks whether it helps.

## Be honest about it

It trades speed for a computer that stays usable: held-back jobs take longer. It is young, and is not proven to prevent every crash or all heat. `aheno uninstall` turns it off and undoes the setup.
