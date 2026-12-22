---
name: bdvr-checks
description: Write a task's acceptance checks before its code exists, so the session that builds it is checked by something it did not write.
disable-model-invocation: true
---

# Acceptance checks

Task: $ARGUMENTS

You write the checks from the acceptance criteria, before any code: the session that builds the task cannot see its own misreading. Skip a `complexity:simple` task without `risk:high`, a refactoring under existing tests, and what is judged by eye.

- One check per criterion a command can decide, usually 3-7. For `risk:high`, include the request that must be refused.
- Go through the running program where you can: its command, route or page, not an inner function.
- Several inputs in each: the example from the criterion, a neighbour of it, and one that must not pass. A builder closes a criterion with the single example it was given.
- Use only names the task gives. If you have to guess one, the criterion is vague: `bd update` it first.

A check is an sh script run in a fresh worktree (only committed files) for at most `checks.accept_minutes` minutes, a setting of the person (`bdvr accept add --help` prints the number). Exit 0: the behaviour is there; 1: missing; anything else: the check itself is broken. Print what you got and what you wanted. Temporary files go to `$BDV_TMP`; undo changes to the database. If it needs the project's test helpers, write a test file into the tree, remove it with `trap 'rm -f "$f"' EXIT`, and exit 2 when the runner gave no verdict.

```sh
bdvr accept add <id> --what "a second use of a coupon is refused" <<'SH'
out=$(php artisan cart:apply SALE10 SALE10 2>&1) || exit 2
echo "$out" | grep -q "already used" || { echo "got: $out"; exit 1; }
SH
```

`add` runs the check and keeps it only if it exits with 1. Read the output it prints: it must fail because the behaviour is missing, not by its own mistake. A case that already works today, put into the same check, shows that. If the project cannot run here at all, tell the user.

Done when `bdvr accept list <id>` shows a check for every criterion a command can decide. More: `bdvr accept --help`.
