# AGENTS.md — правила для AI-агентов

Этот файл читают все AI-агенты (OpenCode, Claude Code и др.) перед работой с репозиторием.

## О проекте

`agentd` — мини-аналог OpenBot: Rust-демон с агентами, рутинами, заметками-памятью,
подтверждениями действий и веб-UI, плюс Tauri-клиенты для Mac и iPhone.
Движок — `opencode` CLI через ACP (`opencode acp`). Подробнее — в `README.md`.

## Структура

- `crates/agentd-engine` — JSON-RPC клиент к `opencode acp`: сессии, модель, стрим событий, разрешения.
- `crates/agentd-core` — модели и SQLite-хранилище (agents, threads, messages, approvals, notes + FTS5, routines, devices).
- `crates/agentd-server` — axum HTTP API + SSE, менеджер движка, планировщик рутин, пейринг.
- `crates/agentd` — бинарь `agentd serve`.
- `web/` — Svelte 5 + Vite UI.
- `apps/desktop`, `apps/mobile` — Tauri 2 клиенты.

## Обязательные проверки перед PR

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Если менялись файлы в `web/`:

```sh
cd web && npm ci && npm run build
```

Все проверки должны проходить. Форматирование (`cargo fmt --all`) приветствуется,
но не блокирует PR, если весь остальной код уже отформатирован.

## Требования к изменениям

- Делай минимальные изменения строго по задаче. Не рефактори несвязанный код.
- Новое поведение покрывай тестами; исправление бага — регрессионным тестом.
- Тесты должны быть детерминированными: без сети, реального `$HOME` и внешних сервисов.
- Соблюдай существующий стиль и архитектуру (модули, `thiserror`, `anyhow`, axum-роуты и т.д.).
- Секреты и токены не коммить и не логируй.

## Git и pull request

- Ветка: `ai/issue-<номер>-<короткий-kebab-slug>` от `origin/main`.
- Коммиты: Conventional Commits (`feat:`, `fix:`, `test:`, `docs:`, `refactor:`), в теле — `Refs #<номер>`.
- PR: база `main`, в описании — краткое резюме, список изменений, команды и результаты проверок, `Closes #<номер>`.
- Никогда не пушь напрямую в `main`, не мержь PR и не апрувь собственный PR.
- Изменения в `.github/workflows` — только если этого явно требует задача.
