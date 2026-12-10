# Antigravity Patcher

Открытая Rust-версия патчера Antigravity IDE, Antigravity Manager, Antigravity CLI и расширения Google Antigravity для VS Code. Программа меняет локальные файлы установки и сохраняет резервную копию рядом с каждым изменённым файлом.

Это переработка проекта [AvenCores-open-antigravity-patcher](https://github.com/trustybird/AvenCores-open-antigravity-patcher). Лицензия GPL-3.0 сохранена.

Автор Rust-порта: **@cashgrabbing**.

## Сборка

Установите стабильный Rust toolchain и выполните:

    cargo build --release

Готовый исполняемый файл находится в каталоге target/release.

## Запуск

Запустите программу без параметров, чтобы открыть меню и проверить стандартные расположения установок:

    antigravity-patcher

Можно выбрать цель и указать путь:

    antigravity-patcher --patch --target ide --path "C:\Path\To\Antigravity IDE"
    antigravity-patcher --patch --target manager --path /opt/antigravity-ide
    antigravity-patcher --patch --target agy --path ~/.local/bin/agy
    antigravity-patcher --patch --target vscode --path ~/.vscode/extensions

Восстановление из резервной копии:

    antigravity-patcher --restore --target ide --path /path/to/main.js
    antigravity-patcher --rollback /path/to/agy

Доступны цели ide, manager, agy и vscode. Для расширения VS Code также нужен его бинарный файл в ~/.gemini/bin.

## Резервные копии

Копии создаются рядом с оригиналами: .bak для IDE, .agybak для бинарных файлов и .vscodebak для расширения. Если установленное приложение обновилось, исходная копия обновляется перед новым патчем. Перед записью закройте Antigravity и VS Code. Для защищённых каталогов запустите программу с нужными правами.

После изменения файлов внутри macOS .app программа пытается применить локальную ad-hoc подпись.

## Релизы

Workflow .github/workflows/release.yml собирает бинарники для Windows, Linux и macOS и публикует их в GitHub Release после push тега вида v2.0.0.

## Ограничения

Патч меняет только локальные файлы клиента. Он не меняет регион аккаунта, не выдаёт лицензию и не влияет на проверки доступа, выполняемые серверами Google.
