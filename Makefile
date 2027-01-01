# Команды проекта. Проверки идут тихо: полный вывод в target/check.log, на экран — итог
# и хвост лога при провале. Так их читает и человек, и сессия Claude Code.

PREFIX ?= $(HOME)/.local
APPS ?= $(HOME)/Applications
LOG := target/check.log

.PHONY: help check test fmt install start native native-app native-cost window window-build window-cost window-install

help: ## Показать команды
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F ':.*## ' '{printf "  make %-10s %s\n", $$1, $$2}'

# Какие тесты: all — все, none — ни одного, иначе параметры cargo test от scripts/parts.sh.
PARTS ?= all
EVERY = --lib --bins $(patsubst tests/%.rs,--test=%,$(wildcard tests/*.rs))
PICK = $(if $(filter all,$(PARTS)),$(EVERY),$(filter-out none,$(PARTS)))
QUEUE = $(filter --test=cli,$(PICK))
REST = $(filter-out --test=cli,$(PICK))
RUN = cargo test --offline
# Тестов с очередью разом вдвое больше, чем ядер: они в основном ждут. Столько же мест — в tests/common/mod.rs.
THREADS = -- --test-threads=$(shell echo $$((2 * $$(getconf _NPROCESSORS_ONLN))))
CLI = $(RUN) $(QUEUE) $(THREADS)
# Тесты с очередью (cli) в основном ждут, остальные считают, поэтому идут рядом: вместе они занимают
# время одной cli, а не сумму [замер 24.12.2026, docs/RESEARCH.md]. Сборка — одна и заранее: две сразу
# ждали бы друг друга. Ctrl+C до фоновой части сам не доходит, отсюда trap.
# Здесь, а не в scripts/: Makefile задача без спроса не меняет.
BESIDE = $(RUN) --no-run $(PICK) && ( trap 'trap - TERM; kill 0' INT HUP; \
	$(CLI) > target/check-cli.log 2>&1 & \
	$(RUN) $(REST) $(if $(filter all,$(PARTS)),&& $(RUN) --doc); code=$$?; \
	wait $$! || code=1; cat target/check-cli.log; exit $$code )
TESTS = $(if $(QUEUE),$(if $(REST),$(BESIDE),$(CLI)),$(if $(REST),$(RUN) $(REST),true))

check: ## Перед коммитом: формат, линтер, все тесты
	@mkdir -p target
	@{ cargo fmt --check && cargo clippy --offline --all-targets -- -D warnings && $(TESTS); } > $(LOG) 2>&1 \
		&& echo "ok: формат, линтер, тесты ($$(grep -c '\.\.\. ok$$' $(LOG)) тестов, части: $(PARTS))" \
		|| { echo "провал, лог: $(LOG)"; grep -n -E '^(error|warning)|FAILED|panicked|^Diff in' $(LOG) | head -20; exit 1; }

test: ## Одна часть: make test T=engine (имя из tests/; программа: cli — с очередью, cli_short — без)
	@test -n "$(T)" || { echo "назовите часть: make test T=engine"; exit 2; }
	@mkdir -p target
	@$(RUN) --test $(T) $(if $(filter cli,$(T)),$(THREADS)) > $(LOG) 2>&1 \
		&& grep -E '^test result' $(LOG) \
		|| { echo "провал, лог: $(LOG)"; grep -n -E 'FAILED|panicked|^error' -A6 $(LOG) | head -40; exit 1; }

fmt: ## Поправить формат
	@cargo fmt

install: ## Собрать и поставить bdvr в $(PREFIX)/bin
	@# Рабочая копия задачи — связанное дерево git (git worktree): у него git-dir не совпадает с общим.
	@if [ "$$(git rev-parse --git-dir 2>/dev/null)" != "$$(git rev-parse --git-common-dir 2>/dev/null)" ]; then echo "make install не ставит программу из рабочей копии задачи: ставит ведущая сессия или человек после слияния. Проверить можно сборкой: cargo build --offline, запуск target/debug/bdvr"; exit 1; fi
	@mkdir -p target
	@cargo install --path . --offline --locked --root $(PREFIX) > target/install.log 2>&1 \
		|| { echo "провал, лог: target/install.log"; grep -n -E "^error" target/install.log | head -n 10; exit 1; }
	@$(PREFIX)/bin/bdvr --version

window: ## Собрать окно и проверить его: формат, линтер, тесты
	@mkdir -p target
	@[ -d window/node_modules ] || { echo "нет window/node_modules: один раз с интернетом выполните npm --prefix window ci --ignore-scripts"; exit 1; }
	@{ npm --prefix window run check && npm --prefix window test && npm --prefix window run build \
		&& cargo fmt -p bdvr-window --check && cargo clippy --offline -p bdvr-window --all-targets -- -D warnings \
		&& cargo test --offline -p bdvr-window && cargo build --offline -p bdvr-window; } > target/window.log 2>&1 \
		|| { echo "провал, лог: target/window.log"; grep -n -E '^(error|warning)|error TS|FAIL|panicked|^Diff in' target/window.log | head -20; exit 1; }
	@# Данные макета живут в window/ui/demo и открываются только из scripts/window-look.sh.
	@! grep -rqE 'shop|Оплата картой' window/dist || { echo "провал: в window/dist попали данные макета из window/ui/demo"; exit 1; }
	@echo "ok: окно"

window-build: ## Только собрать старое окно: его тесты и страницы — в .bdvr/final
	@# Tauri не собирается без папки страниц, а для проверки кода хватает пустой: страницы строит `make window`.
	@mkdir -p target window/dist
	@cargo check --offline -p bdvr-window > target/window.log 2>&1 \
		|| { echo "провал, лог: target/window.log"; grep -n -E '^(error|warning)' target/window.log | head -20; exit 1; }
	@echo "ok: старое окно собирается"

window-install: ## Собрать bdvr.app и положить в $(APPS), прежнюю заменить
	@mkdir -p target "$(APPS)"
	@[ -d window/node_modules ] || { echo "нет window/node_modules: один раз с интернетом выполните npm --prefix window ci --ignore-scripts"; exit 1; }
	@cargo tauri --version > /dev/null 2>&1 || { echo "нет cargo tauri: один раз с интернетом выполните cargo install tauri-cli --locked"; exit 1; }
	@# cargo tauri сам переписывает window/Cargo.toml (а за ним и Cargo.lock): копии возвращают всё как было.
	@# Программе из Finder система даёт короткий PATH без claude и bd: в неё пишется нынешний,
	@# а правка Info.plist требует подписать программу заново.
	@# Прежняя программа не стирается, а уходит во временную папку: её чистит сама система.
	@keep=$$(mktemp -d) && cp window/Cargo.toml "$$keep/Cargo.toml" && cp Cargo.lock "$$keep/Cargo.lock" \
		&& trap 'cp "$$keep/Cargo.toml" window/Cargo.toml; cp "$$keep/Cargo.lock" Cargo.lock' EXIT \
		&& trap 'exit 130' INT TERM HUP \
		&& app="$${CARGO_TARGET_DIR:-$$PWD/target}/release/bundle/macos/bdvr.app" \
		&& { npm --prefix window run build && ( cd window && cargo tauri build --bundles app -- --offline ) \
			&& plutil -replace LSEnvironment -dictionary "$$app/Contents/Info.plist" \
			&& plutil -replace LSEnvironment.PATH -string "$$PATH" "$$app/Contents/Info.plist" \
			&& codesign --force --sign - "$$app" \
			&& { [ ! -e "$(APPS)/bdvr.app" ] || mv "$(APPS)/bdvr.app" "$$keep/previous.app"; } \
			&& ditto "$$app" "$(APPS)/bdvr.app"; } > target/window-install.log 2>&1 \
		|| { echo "провал, лог: target/window-install.log"; grep -n -E -i '^ *error' target/window-install.log | head -n 10; exit 1; }
	@echo "ok: $(APPS)/bdvr.app"

window-cost: window ## Открыть окно и измерить его память и процессор в покое
	@sh scripts/window-cost.sh

# Общая часть двух окон: появится с bdvr-native.3.
DESK = $(if $(wildcard desk/Cargo.toml),-p bdvr-desk)
# Какие тесты окна: all — все, none — ни одного, иначе параметры cargo test от `scripts/parts.sh native`.
NPARTS ?= all
NATIVE_TESTS = $(if $(filter-out none,$(NPARTS)),$(RUN) -p bdvr-native $(DESK) $(filter-out all none,$(NPARTS)),true)
native: ## Собрать окно на GPUI и проверить его: формат, линтер, тесты
	@mkdir -p target
	@{ cargo fmt -p bdvr-native $(DESK) --check && cargo clippy --offline -p bdvr-native $(DESK) --all-targets -- -D warnings \
		&& $(NATIVE_TESTS) && cargo build --offline -p bdvr-native; } > target/native.log 2>&1 \
		|| { echo "провал, лог: target/native.log"; grep -n -E '^(error|warning)|FAILED|panicked|^Diff in' target/native.log | head -20; exit 1; }
	@echo "ok: окно на GPUI (части: $(NPARTS))"

native-cost: native ## Открыть окно на GPUI с настройками и измерить память и процессор в покое
	@# Меряется сборка --release: её человек и запускает (make native-app). На спокойном компьютере 01.01.2027, подряд:
	@# --release — 1,4% ядра и 120 МБ, отладочная — 3,8% и 123 МБ, то есть за пределом 2% была только отладочная.
	@out="$${CARGO_TARGET_DIR:-$$PWD/target}"; \
	cargo build --release --offline -p bdvr-native > target/native-cost.log 2>&1 \
		|| { echo "провал, лог: target/native-cost.log"; grep -n -E '^ *error' target/native-cost.log | head -10; exit 1; }; \
	MEMORY=150 sh scripts/window-cost.sh "$$out/release/bdvr-native" --settings

native-app: ## Собрать bdvr.app с новым окном в target: в «Программы» не ставит, прежнее не заменяет
	@mkdir -p target
	@# Программе из Finder система даёт короткий PATH без claude и bd: в неё пишется нынешний.
	@# Подпись — для этого компьютера, без сертификата, и ставится последней: она считает и Info.plist, и значок.
	@out="$${CARGO_TARGET_DIR:-$$PWD/target}" && app="$$out/native-app/bdvr.app" \
		&& { cargo build --offline --release -p bdvr-native \
			&& mkdir -p "$$app/Contents/MacOS" "$$app/Contents/Resources" \
			&& cp native/icon/Info.plist "$$app/Contents/Info.plist" \
			&& plutil -replace CFBundleShortVersionString -string "$$(sed -n 's/^version = "\(.*\)"/\1/p' native/Cargo.toml | head -1)" "$$app/Contents/Info.plist" \
			&& plutil -replace LSEnvironment.PATH -string "$$PATH" "$$app/Contents/Info.plist" \
			&& cp native/icon/bdvr.icns "$$app/Contents/Resources/bdvr.icns" \
			&& ditto "$$out/release/bdvr-native" "$$app/Contents/MacOS/bdvr" \
			&& codesign --force --sign - "$$app" && codesign --verify --strict "$$app"; } > target/native-app.log 2>&1 \
		|| { echo "провал, лог: target/native-app.log"; grep -n -i -E '^ *error|invalid|denied' target/native-app.log | head -10; exit 1; }; \
	echo "ok: $$app"

start: ## Измерить в токенах старт обычной сессии в проекте: make start P=папка-проекта
	@test -n "$(P)" || { echo "назовите проект: make start P=~/проект"; exit 2; }
	@cd $(P) && claude -p "Reply with the single word OK." --model claude-haiku-5-5 --output-format json \
		--no-session-persistence --strict-mcp-config </dev/null \
		| python3 -I -c 'import json,sys; d=json.load(sys.stdin); d=d if isinstance(d,dict) else [x for x in d if x.get("type")=="result"][-1]; u=d["usage"]; print("старт:", u["input_tokens"]+u["cache_creation_input_tokens"]+u["cache_read_input_tokens"], "токенов; из кеша", u["cache_read_input_tokens"])'
