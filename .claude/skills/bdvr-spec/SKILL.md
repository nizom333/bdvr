---
name: bdvr-spec
description: Turn an idea into an agreed spec in beads, with notes on the code for the sessions that will build it.
disable-model-invocation: true
---

# Spec

Request: $ARGUMENTS

1. **Learn and ask.** Read the code the request touches. Facts you find yourself; decisions belong to the user, first of all the exact result: what they will see, send and get back. Ask in rounds, numbered, each with the answer you recommend, so that "yes" is enough. Go on when no decision is left that you would make silently.
2. **Choose the size.** Fits one session (under 100k tokens of context with its tests, at most six acceptance criteria): one task by the template in `${CLAUDE_SKILL_DIR}/../bdvr-tickets/SKILL.md`, create it once the user agrees, and stop. Otherwise write a spec.
3. **Write it down.** Show the spec; after a yes, `bdvr spec "<title>" --name <word> --body-file -`:

```markdown
## What will work
<2-3 sentences, as the user will see it, then one example with real values: the request and its response, or what is on the screen>

## Decisions
- <question>: <the user's answer>

## Out of scope
- <what we do not do>

## Careful
- <migrations, money, access rights, other people's systems>

## Notes on the code
Written at commit <sha>.
- Start with: `<path>`: <what is there and why it matters>
- Example to follow: `<path>`
- Trap: <what the code does not show at once>
- How to run and check: <commands, the running program included>
```

   Notes hold only what you had to search for, 5-15 lines: the sessions that build this start empty and would pay to find it again. No line numbers, no secrets.
4. **Split it** in this same session, which already holds the code: read `${CLAUDE_SKILL_DIR}/../bdvr-tickets/SKILL.md` and follow it; `$ARGUMENTS` there is the epic you just created.
