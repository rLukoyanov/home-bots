# agentd

Свой мини-аналог OpenBot: Rust-демон с агентами, рутинами, заметками-памятью, подтверждениями действий и веб-UI, плюс Tauri-клиенты для Mac и iPhone. Движок — `opencode` CLI через ACP (`opencode acp`), поэтому подписка Claude не нужна: используются ваши credentials OpenCode (`opencode auth login`).

## Состав

- `crates/agentd-engine` — JSON-RPC клиент к `opencode acp`: сессии, выбор модели, стрим текста/рассуждений/инструментов, запросы разрешений. Окружение движка ограничено allow-list'ом, запись и bash требуют `ask`/`deny`.
- `crates/agentd-core` — модели и SQLite-хранилище (agents, threads, messages, approvals, notes + FTS5, routines, routine_runs, devices, pairing_codes).
- `crates/agentd-server` — axum HTTP API + SSE, менеджер движка, планировщик рутин (cron), пейринг устройств по одноразовому коду.
- `crates/agentd` — бинарь `agentd serve`.
- `web/` — Svelte 5 + Vite UI: Chat, Agents, Notes, Routines, Pair.
- `apps/desktop` — Tauri 2 окно под Mac; само поднимает `agentd` на `127.0.0.1:8788` и открывает UI.
- `apps/mobile` — Tauri 2 iOS-приложение с тем же UI; при первом запуске просит адрес сервера и код пейринга.

## Запуск демона

```sh
cd ~/Documents/agentd
cargo test --workspace
cargo run -p agentd -- serve --addr 127.0.0.1:8788 --ui-dir web/dist
```

Открыть http://127.0.0.1:8788 — запросы с этого же Mac проходят без токена.

Для телефона в той же Wi-Fi:

```sh
cargo run -p agentd -- serve --addr 0.0.0.0:8788 --ui-dir web/dist --data-dir ~/.agentd
```

1. На Mac в UI (http://127.0.0.1:8788) создать агента (вкладка Agents).
2. Вкладка Pair → **Create pairing code** — появится QR (payload `agentd://pair?server=...&code=...`) и 8-символьный код, живёт 5 минут и используется один раз.
3. В iOS-приложении (или в браузере телефона по адресу `http://<LAN-IP-Mac>:8788`) ввести адрес `http://<LAN-IP>:8788` и код → Connect.

Токен устройства хранится в localStorage и передаётся в `Authorization: Bearer`; отозвать устройство можно в Pair → Paired devices.

## Desktop

```sh
cd ~/Documents/agentd/apps/desktop
npx tauri dev            # или собрать: npx tauri build --debug --no-bundle
```

Приложение ищет `agentd` в `AGENTD_BIN`, затем в `~/Documents/agentd/target/{release,debug}/agentd`, `/opt/homebrew/bin`, `/usr/local/bin`. UI берётся из `AGENTD_UI_DIR` или `~/Documents/agentd/web/dist`. Данные — в `~/Library/Application Support/dev.agentd.desktop/data`. Сам `agentd` при этом слушает `0.0.0.0:8788`, поэтому телефон в той же Wi-Fi может подключиться, пока открыто desktop-приложение (без токена запросы из LAN получают 401).

## iOS (Tauri 2)

Нужны Xcode + CocoaPods (`brew install cocoapods`), Rust-таргеты `aarch64-apple-ios`, `aarch64-apple-ios-sim`, рантайм симулятора (`xcodebuild -downloadPlatform iOS`).

```sh
cd ~/Documents/agentd/apps/mobile
npx tauri ios dev "iPhone 17"     # симулятор (сейчас проверено: сборка под aarch64-sim и запуск на iPhone 17, iOS 27.2)
npx tauri ios build --debug --target aarch64-sim
```

Для физического iPhone: открыть `src-tauri/gen/apple/agentd-mobile.xcodeproj` в Xcode, выбрать свою команду подписи (бесплатный Apple ID годится, приложение переустанавливается раз в 7 дней) и установить на устройство. В `Info.plist` уже добавлены `NSAppTransportSecurity/NSAllowsLocalNetworking` и `NSLocalNetworkUsageDescription` для доступа к серверу по LAN.

На экране подключения iOS-приложения есть кнопка **Scan QR code** (плагин `tauri-plugin-barcode-scanner`): она открывает камеру, читает payload `agentd://pair?server=...&code=...`, подставляет адрес и код в поля — подключение всё ещё подтверждается кнопкой Connect. Адрес и код также можно ввести вручную (удобно в симуляторе, где камеры нет).

## Как это работает

- **Чат.** `POST /api/threads/{id}/messages` создаёт ход; события идут по SSE `GET /api/threads/{id}/events`: `turn_started`, `thought`, `text`, `tool`, `approval`, `approval_decided`, `done`, `error`. На один тред — один активный ход. Процесс `opencode acp` живёт на тред и переиспользуется между сообщениями.
- **Модель.** По умолчанию `opencode-go/deepseek-v4.1-flash`; меняется у агента (поле Model) и подтверждается движком через `session/set_config_option`.
- **Память.** Заметки (`/api/notes`) ищутся через FTS5; последние 20 заметок (общие + заметки агента) добавляются в промпт каждого хода.
- **Подтверждения.** `session/request_permission` от движка сохраняется как approval и показывается в чате; `POST /api/approvals/{id}/decision {allow: true|false}` отправляет Allow/Deny в процесс. Отказ никогда не превращается в разрешение.
- **Рутины.** 5/6/7-польный cron; проверка раз в 10 секунд. Рутина создаёт новый тред «Routine: <имя>» и выполняется **без инструментов**, чтобы не зависнуть на подтверждении; результат виден в треде и в `/api/routines/{id}/runs`. По умолчанию рутины создаются на паузе.
- **Пейринг.** Код `XXXX-XXXX` из алфавита без неоднозначных символов, в БД хранится только SHA-256; устройства хранят только хэш токена.

## Ограничения MVP

- Push-уведомлений нет; approvals видны, пока открыт чат/приложение.
- Нет отмены активного хода и стриминга при переподключении к уже идущему ходу (после реконнекта SSE догружается история, но текущий текст — нет).
- Нет мультипользовательности: владелец — тот, у кого доступ к машине/браузеру.
- HTTP по локальной сети не шифруется (token передаётся в заголовке); для выхода из дома нужен Tailscale/HTTPS.
