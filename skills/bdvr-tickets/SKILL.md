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

Show a table: number, task, what can be shown when it is done, what it waits for, complexity, risk.

Complexity decides the model that builds the task, so rate it honestly: `complexity:simple` — you can name the files and the change before you start, and the code has an example to follow; `complexity:hard` — the approach has to be found (a new seam, a migration of live data, concurrency, an API the project has not used, a bug with an unknown cause); the rest is `complexity:medium`. The topic alone does not make a task hard: payment or access code changed by an existing pattern is medium. The queue does not move a failed task to a stronger model: a task rated lower than it is stays on the cheap one and ends up waiting for a person, while one rated higher only costs more. When unsure, rate higher.

Risk is a separate label, whatever the complexity: add `risk:high` when a mistake in the code the task changes can let someone see or do what they must not, lose or damage data, or charge or promise the wrong money. That is sign-in, access rights, tokens and limits against abuse; prices, payments, discounts and totals; migrations of existing data and deleting data; code that runs on someone else's page or answers requests without sign-in. Judge by what the task changes: a text or a layout beside such code is not risky. The queue has a `risk:high` task reviewed by a second model before the merge even when it is simple; in one real epic such reviews found defects in medium tasks that had passed their own tests. No label means "not rated yet", and the queue then rates the task itself.

A choice the spec leaves open and the code cannot settle (what the customer reads, who may do what, what happens to data that already exists) is the user's. Ask it now, with the table. If they will decide later, make the choice a task of its own with the label `ready-for-human`, and make every task that needs the answer wait for it. Never write your own pick into a task as if it were decided: the builder cannot tell it from a requirement, and the user finds out after the merge.

Ask what to merge. Create the tasks once the user agrees.

## 2. Create

The task rules in the project's AGENTS.md, if it has them, win over this file. The body of each task:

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

A criterion names what will be compared: the status code, the route, the exact text the user sees, the order of a list. The checks are written from the criteria by one session and the code by another, and the criteria are all the two share.

`Where to look` is what saves the next session its search: 3-8 lines, names of files and classes, no line numbers. You know the code now; look up what is missing instead of writing "find the right place".

## 3. Checks before the code

You know the code and have not seen the solution: the right moment to say how each task will be accepted. For every task that is not `complexity:simple`, and for every `risk:high` task, read `${CLAUDE_SKILL_DIR}/../bdvr-checks/SKILL.md` and write its acceptance checks; in that file `$ARGUMENTS` is the task you write them for.

Done when every task has acceptance criteria, `Where to look` and its complexity label, and `bdvr accept list` shows the tasks that got checks.
