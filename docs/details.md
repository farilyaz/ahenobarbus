# How aheno works

The short version is in the [README](../README.md). Every setting is in `aheno help options`.

This page describes the Mac version, which does all of it. Linux does the same, apart from [these differences](#linux). On Windows, commands can [take turns and wait for memory](#windows-experimental) so far, and nothing is slowed or paused.

## When it steps in

On a small Mac, macOS can report a memory "warning" while everything feels fine, so that warning alone is ignored. aheno waits for a real sign:

| Sign | What it does |
| --- | --- |
| The Mac is full and struggles while you are using it | Moves busy agent jobs to the slower cores at once, all but the oldest. That one follows after 4 seconds if the fast cores are still full |
| The fast cores were busy for long (about 20 seconds or more) | Moves busy agent jobs to the efficient cores, newest first, one every 5 seconds or so. Gives them back one by one after a rest |
| macOS reports extra heat | Moves every busy agent job except the oldest to the slower, cooler cores |
| macOS reports that it is hot | Moves the oldest there too. Only on Intel Macs, which have no cooler cores, or when a Mac is close to shutting down from heat, it then pauses the newest, one at a time |
| Still hot, with nothing left to hold back | Writes in the log which app uses the most CPU |
| Less than 25% of memory is free | Slows the newest busy job, so that older ones can finish and free theirs |
| 15% or less of memory is free | Pauses the newest job |
| Swap grows by 768 MB in about 10 seconds | Slows the newest big job. Pauses it only if the Mac lags |
| More than about 30 MB per second moves between memory and disk for several seconds, even if macOS says that memory is free | Slows the newest big job. Pauses it only if the Mac lags, which means it reacts more than 0.1 seconds late, twice in 10 seconds |
| macOS reports critical memory pressure | Pauses the newest job |
| More agents work at once than `--max-agents`, and CPU is over your cap | Slows the newest busy jobs |

When memory runs out it looks four times a second, otherwise once. If memory is running out it pauses half of the agent jobs at once, because a swarm can fill it within seconds. It also acts when it notices that your Mac is stalling. Otherwise it waits about 3 seconds between steps to see the effect. It undoes a step once things have been calm for 10 seconds.

### You first

An app you are looking at needs a fast core for a few milliseconds, many times a second. macOS is good at that, even with ten busy jobs. It fails when memory is short as well: then your app waits for memory and for the cores.

So while you are at the Mac, and it is full, and it struggles, agents' jobs work on the slower cores. Struggling means that memory keeps moving to the disk, that it runs out, or that aheno itself wakes up late. The jobs get everything back after 15 seconds with room, or when you have not touched the keyboard, mouse or trackpad for 5 minutes. aheno only asks macOS how long ago that was, never what you typed or clicked.

There is no kernel extension, which would need weaker security settings and could itself crash a Mac. It uses the controls that macOS gives every program, and the kernel does the rest. That also means that it cannot speed up an app. It can only keep others out of its way. Moved jobs take longer: of six busy ones, with one left on a fast core, all together got 52% of the work done. Intel Macs have no slower cores, so there it only lowers the priority of these jobs.

Jobs that nobody waits for, because their agent has ended and they have no terminal, count as agents' jobs. If memory is short they may pause for up to 7.5 minutes instead of 90 seconds, because changing turns often moves gigabytes to the disk and back.

A paused job comes back when there is room for the memory it needs back, or when its time is up. Big ones come back one after the other, 10 seconds apart. While nobody uses the Mac, one big job always keeps running, so that something finishes. While you use it and memory is short, even that one makes room. It gets a turn every 90 seconds, or every 7.5 minutes if nobody waits for it or it has run for ten minutes already, and goes on when you have been away for two minutes.

If a Mac stays hot for a minute while you use it, the slower cores also have to do less: every 15 seconds one more job rests, until it gets better or one is left.

### A fair share for every agent

When two or more agents fill the Mac while you use it, each one gets a share. It aims to keep 20% free, what your own apps use is taken off, and the rest is divided. With 20% in other apps and five busy agents that is 12% each. An agent that needs less leaves the rest to the others, and an agent may always keep one core busy.

macOS has no way to give a program a fixed percentage. So when an agent takes clearly more than its share, some of its jobs move to the slower cores, only as many as it takes. They come back when the others are done or there is room. An agent that uses less than half of an even share is never moved, unless the Mac is close to shutting down from heat. One agent alone may use the whole Mac, until that would make it warm.

### Staying cool

macOS only says that a Mac is warm once it already is. So aheno watches the fast cores, which make nearly all of the heat. Short bursts are free. If they stay busy, it eases jobs until they are not.

How much a Mac can take depends on the Mac, so it learns. It starts at 75% of the fast cores. Every time macOS reports heat it allows 20 points less, and 10 less for each half minute that lasts, down to 35%. One steady job on one core is about 25%, so that always has full speed. Every 30 minutes of hard work without heat it allows 5 more, up to 100%, which means no limit. `aheno mode` shows the number. It is in `~/.aheno/budget`; delete the file to start again.

It cannot promise that your Mac never gets warm: your own apps, charging and a hot room count too, and it leaves your apps alone.

### Cooling

A program cannot make a Mac lose heat faster, only make it produce less. The efficient cores do that best. With one busy worker per core on an M2 MacBook Air, `scripts/heat.py` measured:

| | Power | Work per second | Work per joule |
| --- | --- | --- | --- |
| all cores | 13.2 and 14.1 W | 26,508 and 28,910 | 2,010 and 2,051 |
| only the efficient cores | **0.5 and 0.4 W** | 3,132 and 2,946 | **6,392 and 6,715** |

So a job there is about 9 times slower while it lasts, but does the same work with a third of the energy. This is the power of those workers as macOS counts it, not a temperature. Intel Macs have no such cores.

### Strict mode

`aheno mode strict` changes this:

- Every agent job, and every build of yours, moves to the efficient cores as soon as it is noticed. On an M2 those are 4 of 8, so such jobs together cannot fill the CPU. Intel Macs have no such cores, so there only pausing helps.
- From 85% CPU it pauses every busy agent job, even the oldest, for as long as it takes. Your own builds follow if that is not enough. They go on once CPU is below 70%.
- As soon as macOS reports any extra heat, all busy jobs pause until it is gone.
- A heavy command starts only when no other one runs, CPU is below 60%, the Mac is cool and at least 25% of memory is free. After 4 minutes without room it is refused, and the agent is told to try again later. The same goes for new subagents, after 20 seconds. `aheno run` keeps waiting.

A new job that did not wait in line can still fill the CPU for about a second before it is noticed, and your own apps always can. Agents may give up on a command that is paused for long.

### Who goes first

The order is always the same: agent jobs, newest first. Then builds and scripts you started in a terminal yourself. Then apps you allowed with `aheno apps allow <name>`, never the one in front. If memory is still short, it tells you which app to close.

While memory is almost out, a connected agent cannot start more subagents. It is told why, and to try again later.

## What it will and won't touch

It slows or pauses heavy work that an agent started through a shell or installed as a background service, or that you started with `aheno run`. When that is not enough and memory is running out, it also pauses builds and scripts you started in a terminal. Your shell may then say `suspended`; the job still continues by itself, in the background. Turn this off with `--agents-only`.

It never touches:

- the agents themselves, so their connections stay open
- your apps, unless you allowed it
- MCP servers, dev servers and databases it recognizes
- jobs that another tool has already paused
- anything you list in `~/.aheno/protect`, one name per line, such as `server.py`, with everything it started and the job that started it
- the oldest heavy job, so work always moves forward. It is never paused, only moved to the cooler cores while the Mac is hot

Nothing is ever killed. A paused job continues exactly where it stopped. No job that someone waits for is paused for more than 90 seconds at once, plus 10 for each big job that comes back before it, unless you change that or use strict mode. A slowed job that gets almost nothing done for 15 seconds, because other programs fill the slower cores, goes back to full speed for at least 30.

**If aheno crashes, your jobs resume.** A small helper process watches the guard. If the guard dies, even from `kill -9`, the helper undoes everything. The tests check this.

## Reading the dashboard

Every line is a name, a graph and a value.

- **cpu:** the last 52 readings, one per second. Old ones fade, and whatever is over your cap is red.
- **memory:** how full it is. It turns amber, then red, as it runs out.
- **heat:** empty while all is well. Then a fuse burns towards the bomb as macOS reports more heat.
- **Apps:** one square per agent. Working ones are bright and pulse, and "2 of 5 busy" says the same. An agent that waits for an answer, or for a command to finish, is not busy itself. Codex runs several agents in one program, so aheno counts its open conversation files. It never reads them.
- **Jobs:** every job is a train. More CPU makes it longer, slowed ones crawl, waiting ones stand still. The number is its share of the whole Mac. Only the five biggest are listed, and paused ones are only counted. Jobs that use little CPU and memory are left out.

**The same as a volcano.** `aheno volcano` shows less, but is nicer to leave open. Every agent that works is a stream of lava, up to eight. The fire grows with the number of agents, the CPU and the heat that macOS reports, so a hot Mac erupts even without agents. With nothing to do, the mountain sleeps. It needs about 2 to 4% of one core on an M2, plus what your terminal needs to draw it. `aheno volcano demo` shows it with made-up data. A terminal with 24-bit colour looks best.

## Agents

`aheno check` answers `go`, `careful` (it is hot, or memory is getting low) or `wait` (memory is almost out). The exit code is 0 for the first two and 75 for `wait`. It also says what is wrong and what aheno does about it: every job that is slowed or paused, for how long, why, and whether the agent that asks has started it. When memory is short it names the biggest apps. `--json` gives the same for programs, with free memory and heat.

With a command behind it, as in `aheno check cargo test`, it adds what it has learned about that command in this folder: the usual time and memory. It learns this from every run that the guard or `aheno run` has seen, keeps the last 200 in `~/.aheno`, and never sends it anywhere. If the command needed more last time than is free now, the answer is `careful`.

The number of workers is a rule of thumb: one for each free GB above the reserve of 15%, never more than there are free cores, and half of the cores when the computer struggles.

Jobs that the asking agent started at least a minute ago are listed as well. One "may be stuck" if it runs twice as long as usual and used no CPU while aheno looked, for 0.4 seconds. That is a hint to look, and not proof. `aheno run` is stricter and only speaks after ten minutes of silence. A server is quiet too, so both only say it about builds, tests and other commands that aheno knows.

An agent counts as too big when its own process, without its jobs, uses more than a sixth of the memory and at least 3 GB.

If a job started with `aheno run` is paused, the agent sees `aheno: paused to protect this Mac` and is told not to kill or restart it. A paused job that was started any other way gets no message.

`aheno setup` adds the rules to the instruction files of Gemini CLI and OpenCode, if you have them. It shows you which files it will change before it asks. To turn on protection and connect nothing, use `aheno install`. `aheno help agents` prints them.

**You decide what runs in the background.** When an agent runs `aheno setup`, `aheno install`, `aheno mode` or `aheno apps allow`, a window on your Mac asks you, and nothing changes until you click yes. Return means "Not now". After a no, agents cannot ask again for 10 minutes. Without a screen, for example over ssh, it refuses. This prevents accidents; it is not a security barrier.

The skill in `skills/mac-freezing` tells agents when to suggest this tool and how to install it. It is also a Claude Code plugin: `/plugin install aheno --marketplace farilyaz/ahenobarbus`. The folder `plugin/` holds a smaller one for Anthropic's directory. It installs nothing and uses only what comes with macOS.

## Taking turns

`aheno setup` adds a hook to Claude Code (`~/.claude/settings.json`), Codex (`~/.codex/hooks.json`) and Cursor (`~/.cursor/hooks.json`). The agent then runs `aheno hook` before each shell command:

- Light commands go straight through.
- Builds, tests, linters, type checks and training scripts wait until there is room. The command itself is never changed, and your permission rules still apply.
- Waiting does not use up the command's own time limit, and the agent is told why it waited. For Cursor, the wait reason appears in `aheno log`.
- After 4 to 5 minutes the command starts anyway, and never at the same moment as another. If the hook ever fails, the command also just runs.

A calm Mac runs one heavy job per 8 GB of memory or per 4 cores, whichever is more. A strained one runs one per 8 GB. While the Mac is calm and has CPU to spare, a job that uses about one core counts as half, and a paused or idle one not at all. Waiting commands show up in `aheno`.

A command that ran here before starts when the memory it usually needs is free. The guard measures the most each heavy command used, per folder, in `~/.aheno/sizes`. That file never leaves your Mac. If no other heavy job runs, waiting would free nothing, so it starts anyway.

Codex asks you to approve the hook once, with `/hooks`. Heavy commands are recognized by name, so an unusual build script is not held back at the start. Add its name to `~/.aheno/heavy`, one per line. The guard can slow or pause it either way. An agent it does not know goes into `~/.aheno/agents`.

Waiting makes the whole batch take longer. `scripts/compare.py` measures both sides with six parallel jobs: on an 8 GB MacBook Air, peak memory fell from 817 to 143 MB, and the batch took 29 s instead of 14 s.

By default `aheno run` allows one heavy job at a time for every 8 GB of memory. Change it with `--slots`.

### Cursor

For local Cursor sessions, setup adds a [beforeShellExecution hook](https://cursor.com/docs/agent/hooks) to `~/.cursor/hooks.json`. A new file looks like this.

```json
{
  "version": 1,
  "hooks": {
    "beforeShellExecution": [{ "command": "'/path/to/aheno' hook", "timeout": 330 }]
  }
}
```

Cursor sends JSON on standard input before running a shell command. This example omits unrelated fields.

```json
{ "hook_event_name": "beforeShellExecution", "command": "cargo test", "cwd": "/project", "sandbox": false }
```

The hook returns `{"permission":"allow"}` immediately for light commands or after a heavy command gets its turn. A strict-mode refusal looks like this.

```json
{ "permission": "deny", "user_message": "No room for cargo test", "agent_message": "No room for cargo test" }
```

The hook can wait for jobs aheno already tracks. The process tracker recognizes `cursor-agent`, so commands launched directly by the editor without that ancestor may go uncounted once running. Cloud agents do not read this local file.

## Log JSON

`aheno log --json` prints one array, newest first in log order. It reads up to 30
timestamped entries from the current log. An empty log gives `[]`. This is local
history and **can include private names, paths and command text**.

```json
[{"time":1577836800,"event":"paused","message":"paused make (pid 42, 300 MB): hot","job":"make","pid":42,"reason":"hot"}]
```

- `time` is Unix seconds. The log stores local time without a zone. The reader uses the
  Mac's current time zone, so times around clock changes can be ambiguous.
- `event` is `waited`, `slowed`, `moved`, `paused`, `resumed`, `restored`, `refused`,
  `warm`, `trouble` or `other`. `message` is the logged text. New or unfamiliar
  messages still appear as `other`. Lines without a valid timestamp are skipped.
- When recorded, `command` or `job` names the work, `pid` is the process number,
  `reason` explains the decision and `seconds` is the logged duration.

`aheno log --today --json` prints one object of numbers for the current local day,
including lines from the previous log file. `waited`, `slowed`, `moved`, `paused`,
`refused` and `trouble` count events in the same way as the text summary.
`wait_seconds` adds up command waits and `warm_seconds` adds up warm spells.

`aheno log --share --json` covers both files and adds `days`, the number of distinct
dates logged. It takes precedence over `--today`. This mode prints only those numeric
totals, even when a log message contains private text. Nothing is sent.

## Linux

The guard, the dashboard, the hooks, `aheno check`, `aheno run` and the log are the same program as on a Mac. It is one file that needs no library of the system, for x86_64 and ARM. `aheno setup` starts it as a systemd service of your user, `~/.config/systemd/user/aheno.service`, and nothing needs root. What differs:

| | On Linux |
| --- | --- |
| Slowing a job | It may use only part of the cores: the small ones if your processor has them, otherwise half. Lowering its priority would be simpler, but without root nobody can raise it again, and a job must always get its full speed back. Programs that chose their cores themselves are left alone |
| Short of memory | 15% free as on a Mac, or 3 GB on a bigger computer. Also when programs stood still for a fifth of the last ten seconds because of memory, which Linux calls pressure stall information. In a container its own limit counts |
| Heat | The sensor of the processor: 8 degrees below its limit is warm, and 2 degrees below is hot. AMD processors work at 95 degrees on purpose, so there it starts at 96. Many virtual machines have no sensor, and then heat is never a reason |
| Are you there? | It knows when you last typed in a terminal, but not what you do in other windows. So it can take longer to notice that you are back |
| The graphics chip | Not seen yet |
| Notifications | With `notify-send`, if that is installed |
| An agent asks to turn it on | A window asks you, if `zenity` is installed. Otherwise the agent asks you to run `aheno setup` yourself |

Without systemd, for example in a container, `aheno guard --enforce` does the same for as long as it runs. On a server the service ends when you log out, unless you run `loginctl enable-linger` once.

## Windows (experimental)

Install it in PowerShell, without admin rights, and queue commands by hand:

```powershell
irm https://aheno.xyz/install.ps1 | iex
aheno run cargo test
```

By default one job runs per 8 GB of physical memory, with at least one slot.
Use `run --slots 1` in both terminals to make a second build wait for the first.
To let two run at once, use `run --slots 2` in both terminals. The queue works only while
the wrapper is running. When there is no matching executable, aheno also checks
PATH for extensions in PATHEXT, so `aheno run npm test` finds `npm.cmd`.

Run `aheno log` to see the last 30 waits, newest first. Each entry gives the wrapper PID,
the total wait and the last reason (queue or low memory). The log omits command names,
paths and arguments. It keeps one previous file when it rotates at 256 KiB.

`aheno status` lists the agents at work and the programs they started, with the CPU time and
memory of each. It only looks. An agent that runs inside `node.exe` or `python.exe` may be missing.

With 15% or less of the memory free, the next job waits for up to 60 seconds. Change that with
`--max-wait`. Agents can ask first with `aheno check`, or `aheno check --json`: the exit code is
0 to go ahead and 75 to wait, as on a Mac. It only looks at memory, and says so.

To check before builds and tests, run `aheno setup claude`, `aheno setup codex` or
`aheno setup cursor`. Confirm in the Windows dialog, then start a new session.
Review the hook in `/hooks` in Claude Code or Codex. It applies across projects.
Use `aheno uninstall codex` (or the other agent name) before moving aheno.exe.

The hook waits up to 30 seconds while memory is low or every slot of `aheno run` is
busy. It recognizes common builds in cmd and PowerShell, but can miss scripts
and aliases. Hooks do not reserve slots. For strict ordering use `aheno run --slots 1`
for both jobs. There is no background guard on Windows yet.

## Pausing a job yourself

While protection is on, pick a job in `aheno` with the arrow keys and press `p`. It stays paused until you press `p` again, whatever the Mac is doing. If the guard ever stops, the job continues like all others. An agent that waits for the job may give up on it.

## Notifications

Slowing and pausing jobs happens in silence. You only hear about what aheno cannot solve alone, and it names the apps that use the most.

**Your Mac is overloaded.** You are using it, and for about two minutes it really lagged or had 15% or less of its memory free, although jobs were held back already. A busy disk alone, or a job that is paused already, is no reason. Once, until that is over, and at most every three hours.

**Storage is almost full.** Once below 10 GB, once below 5 and once below 2. After that it is silent until 15 GB are free again. It has to stay low for a minute, as builds need a lot for a moment.

**Your Mac is about to crash.** At most once a day, when one of these lasts for 10 seconds:

- 4% or less of memory is free, or 10% or less while macOS reports critical memory pressure
- swap is about to fill the disk
- the Mac froze for two seconds or more, three times within half a minute
- macOS reports that the Mac is close to shutting down from heat

Everything else is in `aheno log`, also when CPU stays over your cap. The cap never holds anything back, because a healthy build may use the whole CPU.

```sh
aheno notify                  # try one
aheno install --cpu-cap 85    # the default is 75
aheno install --no-notify     # stay silent
```

## Limits

- Pausing stops a job from growing. It does not hand its memory back at once; macOS moves it out as needed.
- On a very busy Mac, a slowed job can almost stop.
- An agent may give up on a command that is held back past the agent's own time limit.
- It cannot help when apps outside its reach, such as a browser, use all the memory.
- It recognizes Claude Code, Codex, Cursor's CLI, Gemini CLI, OpenCode, Aider, Goose and Amp by process name. An agent that runs under another name is missed.
- On Windows only [part of this](#windows-experimental) works so far, and nothing runs in the background. On Linux there are [these limits](#linux).

## Develop

```sh
cargo test
```

The tests rehearse emergencies with made-up readings and `sleep` commands, so they never strain your Mac. To try the guard on real memory with small, capped dummy jobs:

```sh
cargo build --release && scripts/trial.py
```

To compare a swarm of six growing jobs with and without the guard, on your Mac's real numbers:

```sh
cargo build --release && scripts/swarm.py
```

To watch the real guard hold back three small real jobs, and nothing else, for about a minute:

```sh
cargo build --release && scripts/live.py
```

`src/policy.rs` holds the decisions, `src/jobs.rs` finds the work, `src/guard.rs` acts on them, `src/fair.rs` gives every agent its share, `src/handover.rs` keeps jobs paused during an update, `src/agents.rs` counts agents per app, `src/login.rs` starts it at login, `src/alert.rs` notifies, `src/ui.rs` and `src/bars.rs` draw the dashboard, `src/volcano.rs` draws `aheno volcano`, `src/keeper.rs` is the safety net, `src/balance.rs` makes agents' heavy commands wait for room, `src/sizes.rs` remembers how much memory and time they need, `src/connect.rs` connects it to agents, `src/queue.rs` handles `aheno run`, `src/check.rs` answers agents, `src/setup.rs` asks you what to turn on, and `src/os.rs` asks the system, which `src/mac.rs` and `src/linux.rs` answer.

## Removing it

`aheno uninstall` turns everything off and disconnects your agents. Then delete the program, which `which aheno` finds, and the folder `~/.aheno`. If the installer added its folder to your PATH, that is one line in `~/.zprofile`, or on Linux in `~/.bashrc` or `~/.zshrc`, that ends with `# added by aheno`. Keep that line if other programs live in the same folder. With Homebrew, run `brew uninstall aheno` instead of deleting the program.
