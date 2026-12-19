# Set up this project for task sessions

Task sessions here are started by `bdvr`, one beads task per session. Everything loaded at the start of a session is paid for again on every request of every session. Your job: make that start small and sufficient, so a session can do a task without exploring the project first.

Read narrowly yourself: list directories, read the build files and the head of the README, `grep -n` before opening a file.

## 1. Study

Find out, and keep only what you verified in the files:

- what the project is and its stack, in one or two sentences;
- where code, tests, migrations and configuration live;
- the exact command that runs the tests of one part, the linter and the type check;
- what a finished task looks like here (tests, docs, migrations);
- traps a newcomer hits (generated files, required services, slow suites).

## 2. Write the map: `CLAUDE.md`

One file at the project root, at most 60 lines, in the language the project's documents use.

- Sections: what it is, where things live, commands, what counts as done.
- A table "part → what is in it → where its document is" replaces prose about modules. Point to documents by path and section; do not copy them.
- Every line must hold for every task. If a line matters for one part of the code or one step of the work, it does not belong here.
- If `AGENTS.md` exists for other tools, keep it and import it from `CLAUDE.md` with `@AGENTS.md`; remove from it what repeats `CLAUDE.md`.
- Remove generic tracker manuals (`Why bd?`, issue types, priorities): the session gets its task and the tracker rule from `bdvr`.

## 3. Move the rest to where it is needed

- A rule for part of the code: `.claude/rules/<name>.md` with `paths:` in the frontmatter, so it loads only when those files are opened.
- A procedure (release, migration, live run with real models): a skill in `.claude/skills/<name>/SKILL.md` with `disable-model-invocation: true` unless the model must pick it itself.
- Anything a script can do, a script does: the instruction then is one line naming the script.

## 4. The merge check: `.bdv/check`

If it is missing, write it: an executable script that runs the linter and the tests the merge needs. It prints one line (`ok` or what failed and the path of the log) and writes the full output to a file. A session never needs the log unless the check failed.

## 5. Verify

Run `bdvr setup` again. Done when it reports no `Stop` and no `Fix`, or you can say why a remaining one is right for this project.

Answer in a few lines: what you wrote, what you moved and where, what you left and why. Do not commit: the person reads the diff first.
