---
name: bdvr-tickets
description: Split an agreed spec (an epic) into a few tasks, each ready for a fresh agent session.
disable-model-invocation: true
---

# Tickets

Spec: $ARGUMENTS. Not in this conversation yet: `bdvr task show <id>`.

## 1. Cut

- As few as possible, usually 2-5: every task pays for its own start, reading and checks.
- Each works by itself, from the database to the screen, and can be accepted on its own.
- One session's work: at most six acceptance criteria and one module. A title joined with "and" is two tasks.
- Two tasks that touch the same files one after another are one task. An edge (`bdvr task link <task> <blocker>`) only where one cannot start without the other; tasks without edges run in parallel.
- A database schema or a new seam in the architecture is agreed with the user now, before any code: write the decision into the epic. A small task needs no plan beyond its criteria.
- A choice the code does not answer is a question to the user. If it can wait, make it a task labelled `ready-for-human` that blocks the ones that need it. Never write your own pick into a task as if it were decided: the builder cannot tell it from a requirement.

- Describe the result and the rule behind it, not the steps: the builder reads the code and finds the way itself. Name a step only where another way would be wrong, and say why.
- Make the result exact enough to compare with. An endpoint: method, path, request body, status and response body, and one refused request with its answer. A screen: what is on it, what each action does, the empty and the error state; if people will look at it, a second pass: open it, take a screenshot, fix what looks worst, two rounds at most. A command: what is typed and what it prints. Speed: what is slow, how to measure it, the number to reach, and that a change stays only if it is clearly faster. Several sources (a mockup, a document, the code): ask to report where they disagree.

Two labels:

- `complexity:simple`: you can name the files and the change now, and there is an example to follow. `complexity:hard`: the approach has to be found. Everything else is `complexity:medium`. It picks the model, and a failed task does not move to a stronger one: when unsure, rate higher.
- `risk:high`: a mistake could let someone see or do what they must not, lose data, or charge the wrong money. Judge by what the task changes, not by its topic. The queue shows this code to the user before the spec is merged.

Show a table: number, task, what can be shown when it is done, what it waits for, complexity, risk. Create them (`bdvr task new`) once the user agrees.

## 2. Create

Rules for tasks in the project's AGENTS.md win over this file.

```markdown
## What to build
<the result for the user, then the logic: which rule decides the outcome and why, 2-5 sentences; what is out of scope, if someone could expect it>

## Acceptance criteria
- [ ] <behaviour and how it is seen: the command, the route, the status code, the exact text; for speed, size or a limit, the number>
- [ ] <for example: `POST /cart/coupon` with `{"code": "SALE10"}` → 200 `{"total": 900, "discount": 100}`; the same code again → 422 `{"error": "already used"}`>
- [ ] Unchanged: <only what this change could break: a response format, a price, a screen>

## Where to look
- Start with: `<path>`: `<name>`, `<name>` — <what is there>
- Example to follow: `<path>`: `<name>`, its test `<path>`
- To create: `new:<path>`
- Docs: `<file>`, <section>, if the project has them
- Image: `<path>` — <what to take from it; attach a mockup or screenshot instead of describing it>
- Evidence, for a bug: <exact error text, log lines>
- Trap: <what the code does not show at once>
```

`Where to look` saves the next session its search: 3-8 lines, real paths, no line numbers. Names right after `<path>:`, comma-separated, are the functions and types to change: from a file too big to attach, the session gets the pieces around their declarations. Write `new:` before the path of a file the task creates. Look up what is missing now, while you know the code.

## 3. Checks before the code

For every task that is not `complexity:simple`, and every `risk:high` one, read `${CLAUDE_SKILL_DIR}/../bdvr-checks/SKILL.md` and write its acceptance checks; `$ARGUMENTS` there is that task.

Run `bdvr check --epic <spec>` before you show the user the created tasks. For each pair it says is cut too fine, merge it (`bdvr merge <ID> <ID>`, look with `--dry-run` first) or tell the user why the two stay apart.

Done when `bdvr check --epic <spec>` reports no errors and no warnings about the tasks you created, apart from the pairs you explained (fix what it names and run it again), and `bdvr accept list` shows the checks.
