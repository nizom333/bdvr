---
name: bdvr-implement
description: Do one beads task from start to a checked commit, reading as little code as it needs.
disable-model-invocation: true
---

# Implement

Task: $ARGUMENTS

The session rule in the system prompt says where to work and how to finish, and wins over this file. No rule there: work on the current branch, commit, run `bdvr accept run <id>` (exit code 3: fix and run again; 4: ask the user), then `bd close <id>`.

1. **Find.** The task, its comments, its epic and the state of its branch are in the attached file (none attached: `bd show <id>`, its parent, `bd comments <id>`). Open what `Where to look` names and is not attached; go outwards only when the work needs it. No such section: `grep -n` a name from the task. Go on when you can name the files you will change and the example you follow.
2. **Build.** Where behaviour changes, first a failing test through the public interface, its expected value taken from the task. If the task contradicts the code, trust the code and record the decision.
   Reuse first: what the project already has, then the standard library and dependencies already in use, then your own code. Add no settings, generality or fallbacks the task does not ask for. Input checks, security, data protection and tests are not cut.
   Comment only where the code does not show why (working around someone's bug, order of steps, a measurement), in one or two lines; do not restate the code. The project's comment rules win.
3. **Check.** Every acceptance criterion needs a command whose output shows it, awkward cases included (empty, repeated, someone else's access). Where the task changes something that runs (a command, a page, an endpoint), run it and look: passing tests are not enough. A test you never saw fail proves nothing: break the code for a moment and watch it fail. Never get to green by weakening a test, a check or a criterion: report what does not hold and why. The same failure three times: stop and ask, as the session rule says. The task's acceptance checks were written before your code: do not read or edit them.
4. **Hand over.** If the next task needs to know something the code does not show: `bd update <next id> --append-notes "Where to look: <1-3 lines>"`. End with the report your session rule asks for, 1-3 short lines per field: what changed, what you ran and saw pass, what you did not verify. No rule: the same as text.

## Running commands

Output stays in the context and is paid for on every later request, so send it to a file and look at the end. `<id>` in its name keeps parallel sessions apart:

```sh
L="${TMPDIR:-/tmp}/check-<id>.log"; <command> > "$L" 2>&1; echo "exit $?"; tail -n 5 "$L"
```

Failed: `grep -n -E "FAIL|[Ee]rror" "$L" | head -20`, then the lines around the first hit.

Anything longer than one test file or a linter goes to the background, because after five silent minutes the whole context is paid for again:

```sh
L="${TMPDIR:-/tmp}/check-<id>.log"; ( <command> > "$L" 2>&1; echo "exit $?" >> "$L" ) > /dev/null 2>&1 &
```

Wait for it with a Bash timeout of 250000, repeated until the log ends with `exit`; do not end your turn to wait:

```sh
L="${TMPDIR:-/tmp}/check-<id>.log"; i=0; until grep -q '^exit ' "$L" || [ $i -ge 48 ]; do sleep 5; i=$((i+1)); done; tail -n 5 "$L"
```
