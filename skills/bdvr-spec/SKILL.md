---
name: bdvr-spec
description: Turn an idea into an agreed spec in beads, with notes on the code for the sessions that will build it.
disable-model-invocation: true
---

# Spec

Request: $ARGUMENTS

The sessions that build this start empty. Whatever you learn now and do not write down, each of them pays to find again.

## 1. Learn and ask

Read the code the request touches. Facts (how it works now, what exists) you find yourself; decisions belong to the user. Ask in rounds: every question that can be answered now, numbered, each with the answer you recommend, so that "yes" is enough. A question that depends on another waits for the next round.

Done when no decision is left that you would make for the user silently.

## 2. Choose the size

- **Fits one agent session** (about 150k tokens of context with its tests): one task, no epic. Write it by the task template in `${CLAUDE_SKILL_DIR}/../bdvr-tickets/SKILL.md`, show it, create it once the user agrees, and stop.
- **Does not fit**: a spec. Go on.

## 3. Write the spec

Show it to the user; after a yes, create it with `bdvr spec "<title>" --name <word> --body-file -`.

```markdown
## What will work
<2-3 sentences, as the user will see it>

## Decisions
- <question>: <the user's answer>

## Out of scope
- <what we do not do>

## Careful
- <migrations, money, access rights, other people's systems>

## Notes on the code
Written at commit <sha>.
- Start with: `<path or class>`: <what is there and why it matters>
- Example to follow: `<path or class>`
- Trap: <what the code does not show at once>
- How to run and check: <commands>
```

Notes are 5-15 lines: only what you had to search for. No line numbers (they go stale), no retelling of the code, no passwords or keys.

Then read `${CLAUDE_SKILL_DIR}/../bdvr-tickets/SKILL.md` and split the epic by it in this same session: it already holds the code. You read that file instead of starting it, so nothing is filled in for you: its `$ARGUMENTS` is the epic you just created, and its `${CLAUDE_SKILL_DIR}` is the folder it lies in.
