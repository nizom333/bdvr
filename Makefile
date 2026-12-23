# Команды проекта. Проверки идут тихо: полный вывод в target/check.log, на экран — итог
# и хвост лога при провале. Так их читает и человек, и сессия Claude Code.

PREFIX ?= $(HOME)/.local
LOG := target/check.log

.PHONY: help check test fmt install start

help: ## Показать команды
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F ':.*## ' '{printf "  make %-10s %s\n", $$1, $$2}'

# Какие тесты: all — все, none — ни одного, иначе параметры cargo test от scripts/parts.sh.
PARTS ?= all
TESTS = $(if $(filter all,$(PARTS)),cargo test --offline,$(if $(filter none,$(PARTS)),true,cargo test --offline $(PARTS)))

check: ## Перед коммитом: формат, линтер, все тесты
	@mkdir -p target
	@{ cargo fmt --check && cargo clippy --offline --all-targets -- -D warnings && $(TESTS); } > $(LOG) 2>&1 \
		&& echo "ok: формат, линтер, тесты ($$(grep -c '\.\.\. ok$$' $(LOG)) тестов, части: $(PARTS))" \
		|| { echo "провал, лог: $(LOG)"; grep -n -E '^(error|warning)|FAILED|panicked|^Diff in' $(LOG) | head -20; exit 1; }

test: ## Одна часть: make test T=engine (имя из tests/; программа: cli — с очередью, cli_short — без)
	@test -n "$(T)" || { echo "назовите часть: make test T=engine"; exit 2; }
	@mkdir -p target
	@cargo test --offline --test $(T) > $(LOG) 2>&1 \
		&& grep -E '^test result' $(LOG) \
		|| { echo "провал, лог: $(LOG)"; grep -n -E 'FAILED|panicked|^error' -A6 $(LOG) | head -40; exit 1; }

fmt: ## Поправить формат
	@cargo fmt

install: ## Собрать и поставить bdvr в $(PREFIX)/bin
	@mkdir -p target
	@cargo install --path . --offline --locked --root $(PREFIX) > target/install.log 2>&1 \
		|| { echo "провал, лог: target/install.log"; grep -n -E "^error" target/install.log | head -n 10; exit 1; }
	@$(PREFIX)/bin/bdvr --version

start: ## Измерить в токенах старт обычной сессии в проекте: make start P=папка-проекта
	@test -n "$(P)" || { echo "назовите проект: make start P=~/проект"; exit 2; }
	@cd $(P) && claude -p "Reply with the single word OK." --model claude-haiku-5-5 --output-format json \
		--no-session-persistence --strict-mcp-config </dev/null \
		| python3 -I -c 'import json,sys; d=json.load(sys.stdin); d=d if isinstance(d,dict) else [x for x in d if x.get("type")=="result"][-1]; u=d["usage"]; print("старт:", u["input_tokens"]+u["cache_creation_input_tokens"]+u["cache_read_input_tokens"], "токенов; из кеша", u["cache_read_input_tokens"])'
