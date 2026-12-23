---
name: bdvr
description: Run and watch the beads queue; check, group and merge beads tasks via bdvr. Use when the user asks what is running, stuck, finished or next, manages several tasks, or mentions bdvr or a `group:<name>` label.
---

# bdvr

bdvr runs the queue; bd creates, edits and closes tasks. Never run old `bdv`. Flags: `bdvr <command> --help`.

## Which command answers

- State: `bdvr status --json`, all sessions add `--sessions`. Lead with what needs the user; bd status shows no live agent.
- Next: `bdvr next --epic <ID>`, `--group <name>` or `--all`. `▶` is ready, `⊘` waits: never start it before its blockers.
- One task: `bdvr log <ID>`, cost `bdvr spend <ID>`. Night: `bdvr digest`.
- Junk: `bdvr clean`; `--yes` deletes, when asked. Its «Решите сами» and «Устарело» are never deleted by it: show them, the user decides.
- Ready for the queue? `bdvr check --epic <ID>`; fix until no errors.
- Lists: `bd --readonly list --flat --json -n 0` plus `--label group:<name>`, `--parent <ID>` or `--status <status>`. No `--flat`: `--json` ignored; no `-n 0`: silent cut. Ready: `bd --readonly ready --json -n 0`, never `bd list --ready`: it ignores blockers.

## Leading the queue

1. Only when asked: `bdvr run --detach …`.
2. Wait: `bdvr wait` in background, never your own loop. Exit 4 (`--timeout <minutes>` ran out): wait again.
3. Exit 3: show its reason and command, await the user's answer, act, wait again. `bdvr resume` needs `--detach`.
4. Exit 0: report from `bdvr digest`. Exit 1: show the error.

Each request pays for the whole chat: after reporting advise `/clear` or a new session. It starts from `bdvr digest` and `bdvr status`, not your retelling.

## Changing tasks

- First `bd search <words>`; add to an open task: `bd update <ID> --append-notes "…"`.
- Spec: `bdvr spec "<title>" --name <word>`, its tasks: `bd create --parent <ID>`. Never `bd create --id`: silently overwrites that task.
- Non-urgent wish: create, then `bd defer <ID>`; `bd undefer <ID>` returns it.
- Similar small ones: `bdvr merge`, show user `--dry-run` first. Groups: `bdvr group add|remove|delete`.

## What only the user decides

- `bdvr run` spends the user's limit: only when asked.
- `bdvr resume` and `bdvr retry` can mean "I have read the risky code, merge it" or "I accept the removed test"; `--no-review` skips review. When the queue waits, show its reason and run them only after the user answers.
- `bdvr answer` passes the user's words, not yours.
