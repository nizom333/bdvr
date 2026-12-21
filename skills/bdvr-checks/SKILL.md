---
name: bdvr-checks
description: Write a task's acceptance checks before its code exists, so the session that builds it is checked by something it did not write.
disable-model-invocation: true
---

# Acceptance checks

Task: $ARGUMENTS

The session that builds a task tests what it understood, so it cannot see its own misreading. You write the checks now, from the task's acceptance criteria, before any code. The queue runs them before the merge.

Skip a task that is `complexity:simple` without `risk:high`, a refactoring covered by existing tests, or something judged by eye (layout, wording). A `risk:high` task gets checks whatever its complexity, and among them the request that must be refused (someone else's token, a repeated payment, a missing sign-in). `bdvr accept --help` is the source of truth for the command.

## 1. Choose what to check

One check per acceptance criterion that a command can decide: usually 3-7 for a task. Cover the main behaviour and the awkward case the criteria name (empty, repeated, someone else's access).

Give each check several inputs, not one: the example from the criterion, a neighbour of it (another wording, another case form, the other language the product speaks), and one input that must not pass. A builder closes a criterion with the single example it was given: in six reviews of finished tasks the test proved one phrase while its neighbours failed ("operator" was recognised and "manager" was not; a laugh counted as "yes").

Use only names the task itself gives: its command, route or public method. A check that needs a name you would have to guess means the criterion is vague: put the name into the task's `Acceptance criteria` first (`bd update`), then check it. The builder reads the criteria, so the two of you agree on what is checked.

## 2. Write each check

A check is an sh script run in the task's folder with the project's own tools:

- exit 0: the behaviour is there; exit 1: it is missing; anything else: the check itself is broken. So guard the setup (`cmd || exit 2`) and end the assertion with `|| { echo "got: $out"; exit 1; }`.
- Print what you got and what you wanted: the builder sees the last lines when it fails.
- Leave nothing behind: temporary files go to `$BDV_TMP`; no changes to the database you did not undo.
- It must run in a fresh worktree of the project, where only committed files exist, and finish within five minutes: a slower check counts as broken.
- Behaviour that needs the project's test helpers: the check writes a test file of the project's framework into the tree, removes it with `trap 'rm -f "$f"' EXIT`, and runs it with the project's command for one test file. Exit 2 when the runner printed no verdict (it did not start), 1 when a test failed.

```sh
bdvr accept add <id> --what "a second use of a coupon is refused" <<'SH'
out=$(php artisan cart:apply SALE10 SALE10 2>&1) || exit 2
echo "$out" | grep -q "already used" || { echo "got: $out"; exit 1; }
SH
```

`add` runs the check at once and keeps it only if it exits with 1. It then prints the end of the check's output: read it and make sure the check failed because the behaviour is missing, not because of its own mistake (a wrong request, data prepared outside the organisation's scope, a typo). Where you can, put into the check one case that already works today: if that case fails too, the check is broken. "Proves nothing": it already passes, so it checks no new behaviour. "Broken": read the output it shows and fix the script; if the project cannot run here at all, say so to the user instead of adding a check that cannot run.

Done when `bdvr accept list <id>` shows a check for every criterion a command can decide.
