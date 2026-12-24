# Set up this project for task sessions

`bdvr` starts one session per beads task, with nobody watching. What is loaded at the start of a session is paid for on every request, and each session starts empty. Make that start small, and make sure a session can check its own work.

You have a budget of {budget} US dollars and no shell: you read and edit files. Read the build files, the head of the README and the existing instructions, not the code base.

## 1. `CLAUDE.md`

One file at the project root, in the language of the project's documents, at most 60 lines with everything it imports. Only what a session cannot see from the code:

- the exact commands for the tests of one part, the linter and the type check;
- what a finished task looks like here (tests, docs, migrations);
- traps: a service that must be running, a generated file, a slow suite;
- which document explains a part: its path and section, never a copy.

Add these three rules, one short line each, unless the file already says the same:

- do only the task; list what else you noticed at the end of the report and leave it alone;
- no benchmarks and no re-runs of tests that already passed, unless asked; for a migration or a hard bug check as much as needed;
- check the findings of reviews and other agents yourself; do not fix a wrong one, explain why.

Leave out what the code shows: folders, stack, modules. Write each rule as a plain sentence that says when it applies and why, without capitals for emphasis. A rule that must never be broken belongs in a linter, a hook or the merge check: name it in your answer.

If `AGENTS.md` already is such a file, keep it and write no `CLAUDE.md`: Claude Code reads it when there is no `CLAUDE.md`. If you write both, import it with `@AGENTS.md`. Remove what repeats and the generic tracker manual (`Why bd?`, issue types, priorities): `bdvr` gives the session its task and the tracker rule.

## 2. What is needed only sometimes

- A rule for part of the code: a rule file with `paths:` in the frontmatter.
- A procedure (release, migration): a skill, with `disable-model-invocation: true` when only a person starts it.
- What a script can do, a script does: the instruction is one line naming it.

You cannot write inside `.claude/`. Put new rules in `.bdvr/setup/rules/<name>.md` and new skills in `.bdvr/setup/skills/<name>/SKILL.md`: the person moves them with `bdvr setup --accept`. A change to a file already in `.claude/` you describe in your answer.

## 3. How work is checked

Write what is missing; do not change what exists, say in your answer what it lacks.

A file in `.bdv/`, the former name of the folder, is that same file and counts as existing: do not write its copy in `.bdvr/`, which would replace it once committed. This holds for checks, settings and the drafts in `.bdv/setup/`.

- `.bdvr/check` runs before every merge of a task: a `sh` script with the linter, the type check and the fast tests. Exit code 0 means passed, any other failed. It prints a short list of what failed with the path of the log; the full output goes to a file that git ignores.
- `.bdvr/final` runs once, when all tasks of a spec are merged: the same rules, but the whole test suite and, where the project can be started by a script, a pass through the running program from start to end.
- The skill `verify` (`.bdvr/setup/skills/verify/SKILL.md`): how to check a change by running the project the way someone uses it. The exact commands to start it and get test data in, then go through the changed part and try something that should fail. Mark every command you could not confirm.

If the linter allows its own rules, their messages say how to fix the problem, not only what is wrong: the message is the first thing a session reads.

## 4. Finish

Done when the findings below are fixed, or you can say why a remaining one is right here. A finding about the old folder `.bdv/` or a file in both folders is not yours to fix: the person moves it, not you, so only repeat it in your answer. Do not commit: the person reads the diff first.

Answer in a few lines: what you wrote, what you moved and where, what you could not confirm.
