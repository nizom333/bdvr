---
name: bdvr-implement
description: Do one beads task from start to merge, reading as little code as it needs.
disable-model-invocation: true
---

# Implement

Task: $ARGUMENTS

The session rule (system prompt) says where to work, which tests to run and how to merge and close: it wins over this file. Without one: work on the current branch, run the tests of your part, commit, run `bdv accept run <id>` (the task's acceptance checks; exit code 3: fix and run again, 4: ask the user), then `bd close <id>`.

Everything you print stays in the context and is paid for again on every later request. Read narrowly, and keep command output out of the conversation.

## 1. Find the place

1. `bd show <id>`, then its parent: the decisions and `Notes on the code`.
2. Start from `Where to look`. Open what it names and go outwards only when the work needs it.
3. No such section, or it no longer matches the code: send **one** `Explore` subagent with the question "which files and classes does this task change, what is the closest example and its test, what is the trap", and ask for at most 15 lines. Its search stays out of your context.

Read parts, not files: `grep -n` first, then the lines around the match. A long document: its headings, then one section.

Done when you can name the files you will change and the example you follow.

## 2. Build

Where behaviour changes and the tests may be run: a failing test through the public interface first, with the expected value taken from the task, not from your code; then the code. Follow the example you found.

If the task contradicts the code, trust the code and record the decision.

## 3. Check

Run tests, linters and builds quietly: the full output goes to a file, you see the verdict.

```sh
<command> > "$TMPDIR/check.log" 2>&1; echo "exit $?"; tail -n 5 "$TMPDIR/check.log"
```

Only when it failed: `grep -n -E "FAIL|Error|error:" "$TMPDIR/check.log" | head -20`, then the lines around the first hit. Never print a passing run.

Read your whole diff once, as a reviewer: does it meet every acceptance criterion, what breaks at the edges (empty, repeated, someone else's access), what is left over.

Something fails: fix it here, in this session, which already holds the code. The task's acceptance checks run when you merge: they were written before your code, and you do not read or edit them. The same thing fails three times: stop guessing, record what you tried as a `QUESTION:` comment.

## 4. Hand over

Only if you met a trap or built something the next task will need: add it to the open task this one blocks (its id is in the `bd show <id>` you already ran): `bd update <that id> --append-notes "Where to look: <1-3 lines>"`.

Then merge and close as the session rule says. End with this report and nothing else, one to three lines under each heading, "none" where there is nothing:

```markdown
## Changed
## Verified
<what you ran and saw pass>
## Not verified
<what you could not run or check, and why>
## Needs a decision
<what you decided yourself and the person may want to overrule>
```
