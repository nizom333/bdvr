---
name: bdvr
description: What the beads queue is doing, what waits for the user and what comes next; checking, grouping and merging beads tasks via bdvr. Use when the user asks what is running, stuck, finished or next, manages several beads tasks, or mentions bdvr or a `group:<name>` label. Replaces the old bdv.
---

# bdvr

bdvr runs the queue, one fresh Claude Code session per task; bd creates, edits and closes tasks. Never run the old `bdv`. Flags: `bdvr <command> --help`.

## Which command answers

- What is running, what needs the user: `bdvr status --json`, all sessions `bdvr status --sessions --json`. Lead with what needs the user; a bd status does not show a live agent.
- Waiting for the queue: `bdvr wait --timeout <minutes>`, never your own loop. Exits: 0 ended, 3 needs the user, 4 time is up. Over 10 minutes: run in background.
- What comes next: `bdvr next --epic <ID>`, `--group <name>` or `--all`. `▶` is ready, `⊘` waits: never start it before its blockers.
- One task: `bdvr log <ID>`, its cost `bdvr spend <ID>`. The night: `bdvr digest`.
- Ready for the queue? `bdvr check --epic <ID>`; fix until no errors.
- Lists: `bd --readonly list --flat --json -n 0` with `--label group:<name>`, `--parent <ID>` or `--status <status>`. Without `--flat` bd ignores `--json`; without `-n 0` it cuts the list silently. Ready tasks: `bd --readonly ready --json -n 0`, never `bd list --ready`: it ignores blockers.

## Changing tasks

- First find an open task about it (`bd search <words>`) and add: `bd update <ID> --append-notes "…"`.
- A spec: `bdvr spec "<title>" --name <word>`, its tasks: `bd create --parent <ID>`. Never `bd create --id`: it silently overwrites a task that has this ID.
- A new wish that is not urgent: `bd defer <ID>` right after creating it; `bd undefer <ID>` brings it back.
- Similar small tasks: `bdvr merge`, `--dry-run` to the user first. Groups: `bdvr group add|remove|delete`.

## What only the user decides

- `bdvr run` spends the user's limit: only when asked.
- `bdvr resume` and `bdvr retry` can mean "I have read the risky code, merge it" or "I accept the removed test"; `--no-review` skips the review. When the queue waits, show its reason and run them only after the user answers.
- `bdvr answer` passes on the user's words, not yours.
