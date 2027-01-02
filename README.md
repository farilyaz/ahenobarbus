<div align="center">

# aheno

**A load balancer for AI agents.**

Several Claude Code or Codex agents, and your computer lags, freezes or runs hot?<br>
aheno makes them share.

[![CI](https://github.com/farilyaz/ahenobarbus/actions/workflows/ci.yml/badge.svg)](https://github.com/farilyaz/ahenobarbus/actions/workflows/ci.yml)
[![Latest version](https://img.shields.io/github/v/release/farilyaz/ahenobarbus?label=version&color=lightgrey)](https://github.com/farilyaz/ahenobarbus/releases/latest)
[![MIT license](https://img.shields.io/badge/license-MIT-lightgrey)](LICENSE)

<img src="assets/demo.gif" width="480" alt="The live dashboard: six agents in three apps share a Mac. As it heats up, new jobs wait and the newest are slowed">

</div>

## Install

**Mac and Linux**

```sh
curl -fsSL https://aheno.xyz/install.sh | sh
```

One download of less than 1 MB, and one question. Or with Homebrew:

```sh
brew trust farilyaz/tap && brew install farilyaz/tap/aheno && aheno setup
```

Or with Cargo, if you have Rust:

```sh
cargo install aheno && aheno setup
```

Then forget about it: it works in the background, starts at login, and uses less than 1% of one core. No account, no admin password, no kernel extension. It only goes online when you run `aheno update`, and `aheno uninstall` turns everything off.

**Windows** (experimental), in PowerShell

```powershell
irm https://aheno.xyz/install.ps1 | iex
aheno run cargo test
```

| | Mac | Linux | Windows |
| --- | :---: | :---: | :---: |
| Heavy commands take turns, with `aheno run` | ✓ | ✓ | ✓ |
| Agents' commands wait by themselves when there is no room | ✓ | ✓ | up to 30 seconds |
| Works in the background against heat, full memory and lag | ✓ | ✓ | not yet |
| Agents can ask if there is room, with `aheno check` | ✓ | ✓ | memory only |
| The live dashboard | ✓ | ✓ | not yet |
| The log, and which jobs belong to which agent | ✓ | ✓ | ✓ |

Linux is new: it is tested on computers of GitHub, and not yet by many people. More about [Linux](docs/details.md#linux) and [Windows](docs/details.md#windows-experimental). Want to help? [These parts are open](https://github.com/farilyaz/ahenobarbus/issues?q=is%3Aissue+is%3Aopen+label%3Awindows).

## What it does

This is all of it, as it works on Mac and Linux. Every agent starts its own builds, tests and scripts, and none of them knows about the others. aheno does, and takes the gentlest step that helps:

| | When | What happens |
| --- | --- | --- |
| **Full&nbsp;speed** | Your computer is fine | Nothing. Jobs may use all of the CPU |
| **Wait** | Enough heavy jobs are running | The next build or test of Claude Code, Codex or Cursor waits for its turn |
| **Slow&nbsp;down** | It gets hot, memory gets tight, or your apps need room | Agents' jobs move to the slower, cooler cores, or on Linux to fewer cores, usually the newest first. If it stays hot, jobs that still heat it, such as training on the graphics chip, rest for a few seconds in between |
| **Pause** | Urgent: memory is almost gone, for example | The newest jobs stop for a moment, then continue where they were |

- **Nothing is ever killed.** Jobs get their full speed back when the trouble is over.
- **You come first.** The app you are using gets the fast cores, and agents get them back when you leave.
- **It is fair.** When several agents fill your computer, the greedy one gives way, not the small one.
- **It is quiet.** You only get a notification when it really needs you, such as when storage is almost full.
- **It lets go.** If aheno itself crashes, a small helper gives every job its full speed back.

## For agents

An agent can ask what is wrong, what is being done about it, and what to do next:

```console
$ aheno check
careful: the computer is overheating. Start one heavy job at a time, with: aheno run <command>
handling: aheno slowed 2 jobs. They continue by themselves, so do not kill or restart them.
  slowed for 79 s: train.py (pid 2992): the computer is overheating
  slowed for 12 s: cargo (pid 31019, started by you): the computer is overheating
```

"You" is the agent that asks, so it knows why its build is slow and does not start it again.

On Mac and Linux it can also ask about one command, before it starts it:

```console
$ aheno check cargo test
go: fine. Start heavy work with: aheno run <command>
cargo test: usually takes about 4 minutes and 2.1 GB here. Start it with a time limit of 8 minutes.
workers: 3, with: CARGO_BUILD_JOBS=3
```

And aheno speaks up when an agent cannot know it:

| | What the agent hears |
| --- | --- |
| **Too little time** | This usually takes 6 minutes, and your limit is 2. Start it in the background |
| **Stuck or slow?** | This has done nothing for 10 minutes. It may wait for an answer |
| **Why did it die?** | The memory was full. Start it again with fewer workers |
| **One agent got too big** | This session has grown to 9 GB. Continue it with `claude --continue` |

The exit code is 0 to go ahead and 75 to wait, and `--json` gives the same to scripts.

`aheno setup` connects Claude Code (`~/.claude/settings.json`), Codex (`~/.codex/hooks.json`) and Cursor (`~/.cursor/hooks.json`), so heavy commands can wait for room. [Cursor jobs may go uncounted after launch](docs/details.md#cursor). It gives Gemini CLI and OpenCode short instructions.

**Your agent can install it too.** Tell it:

> My computer freezes when my agents work. Install github.com/farilyaz/ahenobarbus and set it up.

A window then asks you for one click, because only a person should turn this on. In Claude Code, this skill tells it what to do when your computer struggles:

```
/plugin install aheno --marketplace farilyaz/ahenobarbus
```

<sub>The smaller **Aheno** plugin in the [Claude plugin directory](https://claude.com/plugins) also works in Cowork and the Claude apps. It helps Claude find out why your Mac struggles, but does not install this tool.</sub>

## Commands

On Mac and Linux you need none of these day to day. For Windows, see [supported commands](docs/details.md#windows-experimental).

```sh
aheno              # how your computer is doing, live
aheno volcano      # your agents as a volcano. The more that work, the more it erupts
aheno log          # what it did, and why. --today sums it up
aheno check        # for agents: is there room, and what is going on?
aheno check <cmd>  # how long it usually takes, and what it needs
aheno run <cmd>    # run something heavy when it is its turn
aheno mode strict  # extra careful: one heavy job at a time
aheno update       # get the newest version
```

On Mac and Linux, [`aheno log --json`](docs/details.md#log-json) gives scripts the latest events. Add `--today` for today’s totals or `--share` for numbers only across both log files.

## Does it work?

14 pretend agents, each with a job growing to 400 MB, on an 8 GB MacBook Air:

| | Longest hang | Least memory free |
| --- | --- | --- |
| without | **10.4 s** | 10% |
| with | **0.02 s** | 26% |

That is one run each, on one Mac. [All tests, and what is not proven](docs/tests.md)

**What it cannot do:** slowed jobs take longer, and it cannot help when your browser or another app uses all the memory. It is still early, and we cannot promise that it prevents every crash. On Intel Macs, which have no slower cores, busy jobs rest for a few seconds in between when it gets warm. On Linux it cannot always see [heat, or what you do in other windows](docs/details.md#linux).

## How it compares

| | What it does | Where aheno differs |
| --- | --- | --- |
| Fewer agents, or doing nothing | Free, and often enough | aheno does it for you, across every agent on the computer |
| `taskpolicy -b` or `nice` | Lowers the priority of one command you name | aheno finds the heavy commands of every connected agent, and gives their speed back afterwards |
| `cpulimit`, `cputhrottle` | Caps the CPU of one process | aheno slows or pauses whole jobs, and on Mac and Linux also looks at memory and heat |
| App Tamer and similar Mac apps | Throttles or pauses the apps you choose | aheno is a command-line tool for the builds and tests that agents start, with hooks and `aheno check` |
| Queue tools such as Turnstile or heavyq | Make heavy commands take turns | aheno also slows and pauses jobs when the computer gets warm or runs short of memory |
| [RoboSled](https://github.com/robosled/robosled) | Starts builds and tests only when enough memory is free, also on Linux. In danger it stops the newest command that may be restarted, and runs it again later | aheno pauses jobs and continues them where they were, and also looks at heat |
| [Agent Task Queue](https://github.com/block/agent-task-queue) by Block | An MCP server that runs expensive builds one at a time, on Mac and Linux | aheno uses hooks, so agents do not have to choose a special tool, and also acts on jobs that already run |
| A bigger Mac | More memory and more cores | aheno is free, and it does not make one build faster; the two go well together |

## Questions

**Why does my Mac freeze when I run several AI agents?**
Each agent starts its own builds and tests and none of them knows about the others. Four agents can start four full builds in the same second, fill the memory, and make macOS swap to disk while everything waits.

**My Mac says "Your system has run out of application memory" while Claude Code works. Does it help?**
If several builds and tests fill the memory together, yes: they wait, or the newest pause. If one `claude` process has grown to many GB, restart that session instead. [How to tell which one it is](https://www.aheno.xyz/out-of-application-memory-claude-code)

**Linux kills my builds when several agents work. Does it help?**
It is made for that: builds take turns, and the newest pause when memory gets short, before the out-of-memory killer has to choose. It cannot promise that none is ever killed. [What else you can do](https://www.aheno.xyz/linux-out-of-memory-ai-agents)

**Is there a tool that limits the CPU and memory of AI coding agents?**
There are several, and they work differently. aheno makes the builds and tests of all agents take turns, and slows or pauses them when the computer struggles. [A fair comparison](https://www.aheno.xyz/alternatives), also with RoboSled, Agent Task Queue and DeployOnTime.

**Does it stop or kill my agents?**
No. The agents keep running. Only the heavy jobs they start wait, slow down or pause, and a paused job continues by itself.

**How many Claude Code or Codex sessions can I run at once?**
Count heavy jobs, not sessions. aheno allows one build or test run per 8 GB of memory or per 4 cores, whichever is more. On Windows it is one per 8 GB, unless you change it with `--slots`.

**Does it fix high memory use of Claude Code itself?**
No. If one `claude` process alone uses many GB, restart that session and run `claude --continue`. aheno helps when the builds, tests and scripts of several agents fill the memory together.

**Does it work on Linux?**
Yes: the guard, the dashboard, the hooks and the log. It is one file that needs no other library, and it runs as a systemd service of your user, without root. It is new, so please [say how it goes](https://github.com/farilyaz/ahenobarbus/issues/new?template=how-it-went.yml).

**Does it work on Windows?**
Early and experimental. `aheno run` makes heavy commands take turns, hooks let Claude Code, Codex and Cursor wait up to 30 seconds for room, and `aheno check` looks at memory. Nothing runs in the background and nothing looks at heat yet.

**Does it prevent my Mac from crashing?**
It is too early to promise that. The numbers are from one 8 GB MacBook Air, and [docs/tests.md](docs/tests.md) lists what is not proven.

**Does it make my builds faster?**
No. When several want to run, some wait, and long ones may be slowed to keep it cool. What you get is a computer you can keep using meanwhile.

**How do I remove it?**
On Mac and Linux, `aheno uninstall` turns everything off and undoes its settings. On Windows, run `aheno uninstall claude` for each agent you connected, then delete `%LOCALAPPDATA%\Programs\aheno`.

## More

[Website](https://aheno.xyz) · [How it works](docs/details.md) · [Changelog](CHANGELOG.md) · [Issues](https://github.com/farilyaz/ahenobarbus/issues) · [For AI assistants](https://www.aheno.xyz/agents.md)

**Tried it?** `aheno log --share` prints how it went, without any names. [Tell me](https://github.com/farilyaz/ahenobarbus/issues/new?template=how-it-went.yml), also if it did not help.

The name is short for Ahenobarbus, Latin for "bronze beard". It was the name of Nero's family.

**If aheno helped you, a [star on GitHub](https://github.com/farilyaz/ahenobarbus) helps others find it.**

<sub>Named after the "bronze beards", the family of Nero, who is said to have played music while Rome burned. This one watches the heat.</sub>
