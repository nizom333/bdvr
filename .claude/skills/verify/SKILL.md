---
name: verify
description: Check a change to bdvr by running the real program against a stand project. Use after changing src/ or skills/, before committing.
---

# Verify

Tests use a fake `bd` and `claude`; this runs the real ones, without starting any session.

```sh
cargo build --offline 2> target/build.log || tail -n 20 target/build.log
out=$(sh scripts/stand.sh) && dir=$(echo "$out" | sed -n 1p) && epic=$(echo "$out" | sed -n 2p)
b=target/debug/bdvr
```

A task session has `BEADS_DIR` set to the real task base: start every command that uses `$dir` with `unset BEADS_DIR;`.

Go through the part you changed; each line says what a correct run prints:

- order of tasks: `$b -C "$dir" next --epic "$epic"` — three lines starting with `▶`, then `закрыто 0 из 3`;
- launch: `$b -C "$dir" run --epic "$epic" --parallel 2 --dry-run | head -5` — `claude`, `--bg`, `-n` and the first task; nothing is started;
- project check: `$b -C "$dir" setup; echo $?` — findings, exit code 0;
- something that must fail: `$b -C "$dir" next --epic nope; echo $?` — `нет эпика nope`, exit code 1.

When you are done, stop the stand's database server, or it runs until the computer restarts: `sh scripts/stand.sh --stop "$dir"`.

A real queue (`run` without `--dry-run`) starts paid sessions and needs the stand folder trusted in Claude Code, which only the person can confirm. Do not start one: say in your report that it was not run.

Report the commands you ran and the lines you saw.
