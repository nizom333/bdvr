# Вместо bdv

`bdv` (`beads-viewer`) больше не развивается; у bdvr своя очередь и свой скилл `bdvr`, который `bdvr setup --skills` ставит в сам проект.
Чем заменить каждую команду `bdv`.
Команды `bd` здесь — для задач в beads; в своём хранилище вместо них `bdvr task` ([таблица](tasks.md#вместо-команд-bd)).

| было | теперь |
| --- | --- |
| `bdv status --json` (агенты и очередь) | `bdvr status --json`; сессии проекта — `bdvr status --sessions --json` |
| `bdv list` с фильтрами | `bd list --flat --json -n 0` с `--label`, `--label-any`, `--parent`, `--status`, `--no-parent` (своё хранилище — `bdvr task list --json` с `--label`, `--epic`, `--status`; остального отбора нет): у `bdvr list` фильтров нет. Готовые к началу — `bdvr next`: `bd ready` предлагает и то, что уже ведёт очередь, а `bd list --ready` не смотрит, ждёт ли задача другую (в своём хранилище `bdvr task list --ready` смотрит) |
| `bdv list --group rel` | `bd list --flat --json -n 0 --label group:rel`; своё хранилище — `bdvr task list --json --label group:rel` |
| `bdv rules show` и `bdv rules set` | нет: правил раскладки bdvr не переносит; `bdvr check` проверяет готовность задач |
| `bdv spec` | `bdvr spec "<название>" --name <слово>` |
| `bdv check` | `bdvr check` |
| `bdv merge`, `bdv merge <главная> <ID>…` | `bdvr merge`, `bdvr merge <главная> <ID>…` |
| `bdv group`, `bdv group add/remove/delete` | `bdvr group`, `bdvr group add/remove/delete` |
| `bdv group show <группа или эпик>` | `bdvr next --group <имя>` или `bdvr next --epic <ID>` |
| `bdv group next <группа>` | первая строка `▶` в `bdvr next --group <имя>` |
| `bdv queue start <ID>…` | `bdvr run <ID>…`: задачи записываются в группу `run-<первая задача>` и идут как группа; целиком — `bdvr run --group <имя>` или `--epic <ID>` |
| `bdv queue pause` и `resume` | `bdvr pause` и `bdvr resume` |
| `bdv queue wait` | `bdvr wait`, со сроком — `bdvr wait --timeout <минуты>` |
| `bdv` (экран) | `bdvr ui` |
