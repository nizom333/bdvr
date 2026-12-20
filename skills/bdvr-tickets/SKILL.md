---
name: bdvr-tickets
description: Split an agreed spec (a beads epic) into a few large tasks, each ready for a fresh agent session.
disable-model-invocation: true
---

# Tickets

Spec: $ARGUMENTS. Not in this conversation yet: read it with `bd show <id>`.

## 1. Cut

Every task pays for its own start, reading, tests, review and merge. So cut **as few as possible: usually 2-5**.

- Split only where a part can be accepted on its own and the whole does not fit one session (about 150k tokens of context).
- Each task goes through all layers, from the database to the screen, and works by itself. "First all the tables, then the whole API" is not a split.
- A task is one session's work: at most about six acceptance criteria and one module. More than that, or a title that joins several things with "and" or commas, is several tasks: split it along the things it names. An oversized task fills the session's context, which is then compacted and paid for again: the two tasks of this size in one real epic (11 criteria over two modules; "buttons, product cards, photos and phone") were compacted two and three times and cost 2-4 times the others.
- Two tasks that touch the same files one after another are one task.
- An edge (`bd dep add <task> --blocked-by <blocker>`) only where the task cannot start without the other's result. Tasks without edges run in parallel, so they must not edit the same files.

Show a table: number, task, what can be shown when it is done, what it waits for, complexity.

Complexity decides the model that builds the task, so rate it honestly: `complexity:simple` — one place, a clear example to follow, a mistake is seen at once; `complexity:hard` — several parts, money, access rights, a migration or no example; the rest is `complexity:medium`. The queue does not move a failed task to a stronger model: a task rated lower than it is stays on the cheap one and ends up waiting for a person, while one rated higher only costs more. When unsure, rate higher. Ask what to merge. Create the tasks once the user agrees.

## 2. Create

`bdv rules show` first: its layout, steps and complexity labels win over this file. The body of each task:

```markdown
## What to build
<what will work for the user, 1-3 sentences>

## Acceptance criteria
- [ ] <behaviour that can be checked, and through what: a command, an address, a screen; for speed, size or a limit, the number>

## Where to look
- Start with: `<path or class>`: <what is there>
- Example to follow: `<path or class>`, its test `<path>`
- Docs: <file and section>, if the project has them
- Evidence, for a bug: <the exact error text, the log lines or the path of a screenshot>
- Trap: <what the code does not show at once>
```

`Where to look` is what saves the next session its search: 3-8 lines, names of files and classes, no line numbers. You know the code now; look up what is missing instead of writing "find the right place".

## 3. Checks before the code

You know the code and have not seen the solution: the right moment to say how each task will be accepted. For every task that is not `complexity:simple`, read `${CLAUDE_SKILL_DIR}/../bdvr-checks/SKILL.md` and write its acceptance checks; in that file `$ARGUMENTS` is the task you write them for.

Done when `bdv check` exits with code 0, every task has `Where to look`, and `bdv accept list` shows the tasks that got checks.
