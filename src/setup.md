# Set up this project for task sessions

Task sessions here are started by `bdvr`, one beads task per session, with nobody watching. Everything loaded at the start of a session is paid for again on every request of every session, and each session starts empty. Your job: make that start small, and make sure a session can check its own work.

You have a budget of {budget} US dollars for this whole job and no shell: you read and edit files. Spend it on reading the build files, the head of the README and the existing instructions, not on the code base.

## 1. The instructions: `CLAUDE.md`

One file at the project root, in the language the project's documents use. With everything it imports it is at most 60 lines: an imported file is loaded whole. It holds only what a session cannot see from the code:

- the exact command for the tests of one part, the linter and the type check;
- what a finished task looks like here (tests, docs, migrations);
- traps: a service that must be running, a generated file, a slow suite, a rule from outside the code;
- which document explains a part, when the project has such documents: a pointer to the path and section, never a copy.

Leave out what the code shows: the folder structure, the stack, the list of modules. A session reads the code anyway, and a description goes stale. Where to start for a given task is written in the task itself (`Where to look`), by the session that knew the code when it created the task.

For every rule you keep, say when it applies and why, in a plain sentence without capitals for emphasis: "use the auth helper in API routes, because it refreshes expired tokens" also tells a session where the helper is not needed. A rule that must never be broken is not a sentence: name it in your answer as a candidate for a deny rule, a hook or the merge check.

If `AGENTS.md` exists for other tools and already is such a file, keep it and write no `CLAUDE.md`: Claude Code reads it by itself when there is no `CLAUDE.md`. If you write `CLAUDE.md` next to it, import it with `@AGENTS.md`. Either way remove from it what repeats `CLAUDE.md` and the generic tracker manual (`Why bd?`, issue types, priorities): the session gets its task and the tracker rule from `bdvr`.

## 2. What is needed only sometimes

- A rule for part of the code: a rule file with `paths:` in the frontmatter, so it loads only when those files are opened.
- A real procedure (release, migration, live run with real models): a skill, with `disable-model-invocation: true` when only a person starts it.
- Anything a script can do, a script does: the instruction is then one line naming the script.

Claude Code does not let you write inside `.claude/` without a person. Write a new rule as `.bdv/setup/rules/<name>.md` and a new skill as `.bdv/setup/skills/<name>/SKILL.md`: the person reads them and moves them into `.claude/` with `bdvr setup --accept`. A change to a file that already exists in `.claude/` you describe in your answer.

## 3. How a session checks its work

- `.bdv/check`, the merge check. If it is missing, write it: a `sh` script that runs every check the merge needs, stays fast and prints a short list of what failed with the path of the log. It exits with 0 when everything passed and with another code otherwise: the merge goes by the exit code, not by the text. The full output goes to a file that git ignores: a session reads it only after a failure. `bdvr` makes the script executable after you; the person commits it, because the merge takes it from the shared branch. If it exists, do not change it; say in your answer what it lacks.
- The skill `verify` (`.bdv/setup/skills/verify/SKILL.md` if the project has none), how to check a change by really running the project the way someone uses it: the exact commands to start it and get test data in, then go through the part that changed and try something that should fail. If it is missing, write it from what the README and the build files say, and mark every command you could not confirm.

## 4. Finish

Done when the findings below are fixed, or you can say why a remaining one is right for this project. You cannot run `bdvr setup` yourself: the person runs it after you.

Answer in a few lines: what you wrote, what you moved and where, what you left and why, what you could not confirm. Do not commit: the person reads the diff first.
