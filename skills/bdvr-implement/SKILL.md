---
name: bdvr-implement
description: Do one beads task from start to a checked commit, reading as little code as it needs.
disable-model-invocation: true
---

# Implement

Task: $ARGUMENTS

The session rule (system prompt) says where to work, which tests to run and how to finish: it wins over this file. Under a queue the rule ends your work at a commit and the word READY; the queue then checks, merges and closes. Without a rule: work on the current branch, run the tests of your part, commit, run `bdvr accept run <id>` (the task's acceptance checks; exit code 3: fix and run again, 4: ask the user), then `bd close <id>`.

Everything you print stays in the context and is paid for again on every later request. Read narrowly, and keep command output out of the conversation.

## 1. Find the place

1. `bd show <id>`, then its parent: the decisions and `Notes on the code`.
2. Start from `Where to look`. Open what it names and go outwards only when the work needs it.
3. No such section, or it no longer matches the code: find the place yourself with `grep -n` for a name from the task, then for the callers of what you found. Print match lines, not files: a broad search is paid for on every later request.

Read parts, not files: `grep -n` first, then the lines around the match. A long document: its headings, then one section.

Done when you can name the files you will change and the example you follow.

## 2. Build

Where behaviour changes and the tests may be run: a failing test through the public interface first, with the expected value taken from the task, not from your code; then the code. Follow the example you found.

If the task contradicts the code, trust the code and record the decision.

## 3. Check

Run tests, linters and builds quietly: the full output goes to a file, you see the verdict.

```sh
<command> > "${TMPDIR:-/tmp}/check-<id>.log" 2>&1; echo "exit $?"; tail -n 5 "${TMPDIR:-/tmp}/check-<id>.log"
```

`<id>` is your task: sessions of one queue run side by side and would overwrite a shared log. Only when it failed: `grep -n -E "FAIL|Error|error:" "${TMPDIR:-/tmp}/check-<id>.log" | head -20`, then the lines around the first hit. A passing run needs no reading: its output would be paid for again on every later request.

Only a run you know to be short goes in the foreground: one test file, a linter, a type check. Everything else (a folder of tests, the whole suite, a build) goes to the background, and you wait for it in steps; do not guess its length. Five minutes without a request and the next one pays for the whole context again at full price, while a waiting step only reads it from the cache: in one real task a folder of tests ran 5.5 minutes in the foreground and cost $0.20 of the session's $0.68.

```sh
L="${TMPDIR:-/tmp}/check-<id>.log"; ( <command> > "$L" 2>&1; echo "exit $?" >> "$L" ) > /dev/null 2>&1 &
```

```sh
L="${TMPDIR:-/tmp}/check-<id>.log"; i=0; until grep -q '^exit ' "$L" || [ $i -ge 48 ]; do sleep 5; i=$((i+1)); done; tail -n 5 "$L"
```

Give the second command a Bash timeout of 250000 and repeat it until the log ends with `exit`. Do not end your turn to wait for a notification: that wait is the pause.

Done when, for every acceptance criterion, you can name the command whose output shows it. The criteria name the awkward cases (empty, repeated, someone else's access); those count too.

Something fails: fix it here, in this session, which already holds the code. The task's acceptance checks were written before your code, and you do not read or edit them. Under a queue it runs them after READY and sends a failure back to you; without a queue, run `bdvr accept run <id>` before `bd close` (exit code 3: fix and run again, 4: a person decides). The same thing fails three times: stop guessing, record what you tried as a `QUESTION:` comment.

## 4. Hand over

Only if you met a trap or built something the next task will need: add it to the open task this one blocks (its id is in the `bd show <id>` you already ran): `bd update <that id> --append-notes "Where to look: <1-3 lines>"`.

Then finish as the session rule says: comments and new tasks first, since nothing runs after the report. End with this report and nothing else, one to three lines under each heading, "none" where there is nothing. Under a queue the word READY follows it on a line of its own: the checks, the merge and `bd close` are the queue's, and a failure comes back to you as a message.

```markdown
## Changed
## Verified
<what you ran and saw pass>
## Not verified
<what you could not run or check, and why>
## Needs a decision
<what you decided yourself and the person may want to overrule>
```
