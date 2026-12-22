---
name: bdvr
description: What is running now (queue, agents, their tasks), what is waiting for the user, what comes next, task layout check, task groups, merging similar tasks, and filtered task lists over beads (bd) via the bdvr CLI. Use when the user asks which tasks or agents are running, waiting, stuck or finished, how the queue is going or what comes next; when creating or rearranging several beads tasks, grouping tasks, listing or filtering them by group, epic or readiness, picking the next task of a group or epic, merging similar or duplicate tasks, or when the user mentions bdvr or a `group:<name>` label. This replaces the old bdv tool in projects that use bdvr.
---

# bdvr

bdvr runs the beads queue (one fresh Claude Code session per task) and answers questions about it. bd stays the tool for creating, editing and closing tasks. This skill replaces the old `bdv` tool: use `bdvr` for everything below and do not run `bdv`.

`bdvr <command> --help` is the source of truth for flags. Read it before the first call of a command in a session.

## Commands

- `bdvr status [--json]`: the queue and what needs the user: waiting questions, failed checks, a paused queue, errors. Lead the answer with what needs the user.
- `bdvr status --sessions [--json]`: every Claude session of the project, and tasks that are in progress without a session. Use it to answer "what is running now?".
- `bdvr next --epic <ID>`, `bdvr next --group <name>`, `bdvr next --all`: the tasks in execution order. A `▶` line is ready; a `⊘` line says what it waits for. The first `▶` line is the next task to take.
- `bdvr check --epic <ID>|--group <name>|--all [--json]`: whether tasks are ready for the queue; it changes nothing. Exit code 0: no errors; 1: errors; 2: bad arguments. Fix what it prints and run it again.
- `bdvr merge`: pairs of small similar tasks worth one task, with the reason. `bdvr merge <main> <ID>... [--dry-run]` merges them into `<main>`; the others close as duplicates. Use `--dry-run` first and show the user the result.
- `bdvr group [--json]`: the groups. `bdvr group add <name> <ID>...`, `bdvr group remove <name> <ID>...`, `bdvr group delete <name>`: change membership. Short IDs (`12` for `prefix-12`) are accepted; an unknown task stops the command before any change.
- `bdvr spec "<title>" --name <word> [bd create flags]`: creates a spec (a top-level epic) and prints its ID. Its tasks come from `bd create --parent <ID>`.
- `bdvr retry <ID>`, `bdvr drop <ID>`, `bdvr answer <ID> "<text>"`, `bdvr log <ID>`: act on one task. `bdvr pause` and `bdvr resume` stop and continue the queue.

Starting work with `bdvr run` starts sessions that spend money. Run it only when the user asks for it, and show `bdvr run ... --dry-run` first when unsure.

## Lists with filters: `bd list`

bdvr has no list command. Use `bd list`; always pass `--flat` with `--json`: without `--flat`, bd prints a tree as text and ignores `--json`. Always pass `-n 0` too: by default bd returns at most 50 tasks, silently. An empty result prints `[]`.

- Tasks of a group: `bd --readonly list --flat --json -n 0 --label group:<name>`. Example for group `rel`: `bd --readonly list --flat --json -n 0 --label group:rel`. `--label` requires all the labels given; `--label-any` requires one of them.
- Children of an epic: `bd --readonly list --flat --json -n 0 --parent <epic-ID>`.
- Open tasks ready to start: `bd --readonly list --flat --json -n 0 --ready`. Add `--label group:<name>` or `--parent <epic-ID>` to narrow it.
- By status: `bd --readonly list --flat --json -n 0 --status open|in_progress|blocked|deferred|closed`.
- Top-level tasks only: `bd --readonly list --flat --json -n 0 --no-parent`.

To see the groups and their tasks in execution order, use `bdvr next --group <name>` instead of `bd list`.

## Rules

- In a project that runs bdvr, answer "what is running?" from `bdvr status --json` or `bdvr status --sessions --json`. A bd status alone does not say whether an agent is alive.
- Before creating a task, look for an open one about the same thing (`bd search <words>`) and add to it with `bd update <id> --append-notes "…"`. To merge tasks that already exist, use `bdvr merge`, never by hand.
- A new wish goes to the backlog unless the user calls it urgent: run `bd defer <id>` right after `bd create`.
- Never start a task whose blockers are open: `bdvr next` shows them on the `⊘` line. Take a ready blocker first.
- Group names use letters, digits and `- _ . /`, and must not start with `-`.
