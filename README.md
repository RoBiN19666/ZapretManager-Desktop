# Zapret Manager

![Zapret Manager](assets/logo-wide.png)

Графическая оболочка для **[zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube)** —
сборки [zapret](https://github.com/bol-van/zapret) (автор **bol-van**) для ускорения соединения
Discord и YouTube, — и для **[TG WS Proxy](https://github.com/Flowseal/tg-ws-proxy)** (прокси
Telegram через WebSocket).

Приложение написано на **Rust**: один нативный `ZapretManager.exe` без внешних зависимостей
(GUI на `egui`/`eframe`, системный WinHTTP, Win32 API). Сам менеджер трафик не изменяет:
он находит установку zapret, запускает и останавливает её стратегии, ведёт списки доменов,
проверяет доступность сайтов, следит за обновлениями и держит прокси Telegram.

История версий — в [CHANGELOG.md](CHANGELOG.md). Руководство пользователя — в
[docs/guide.md](docs/guide.md).

## Android

Существует отдельная мобильная версия для Android:
**[RoBiN19666/ZapretManager-Android](https://github.com/RoBiN19666/ZapretManager-Android)**.
Это самостоятельный Android-проект, а не часть Windows-сборки; инструкции по установке
и требования — в его README.

![Обзор](docs/rust/screenshots/overview.png)

## Что умеет

| Раздел | Возможности |
| --- | --- |
| **Обзор** | Состояние защиты, ядро обхода (1.x/2.x) и режим YouTube WS, стратегия/PID/uptime, запуск–остановка–перезапуск, быстрые переключатели игрового фильтра, YouTube WS, IP-списка и авто-проверки, **память winws/TG WS Proxy**, живой журнал |
| **Стратегии** | Все `general*.bat` с описаниями и метками BASE/ALT/EXP, **поиск и избранное ★**, предпросмотр и копирование полной команды ядра (`winws.exe` / `winws2.exe`), запуск, установка службой Windows |
| **Тест стратегий** | Прогон всех стратегий (1.x и 2.x) по целям из `utils\targets.txt`, таблица «да/нет/1 из N», **сортировка по числу прошедших целей, затем по сервисам (60%)**, ★ у лучшей, **долгий автоподбор desync-параметров для 1.x** (включая `hostfakesplit`, `fake-tls-mod`, `badseq`), сохранение `general (AUTO).bat`, **сохранение автоподобранной стратегии под своим именем и удаление своих стратегий**, **применение с проверкой и откатом**, отчёт в `data\test-results.tsv`, разбор официального отчёта `utils\test zapret.ps1` |
| **Проверка сайта** | Пошаговая диагностика DNS → TCP → TLS → HTTP, вердикт (ok / dns / tls / http / down), подбор связанных доменов, добавление в свой список или `hosts`, **сторож с журналом перехваченных доменов**, наблюдение за приложением по журналу DNS |
| **TG-прокси** | Поиск установленного TG WS Proxy, состояние и порт, запуск/остановка/перезапуск, ссылка `tg://proxy`, установка обновлений с GitHub, **тихий режим из исходников без иконки в трее**, автозапуск |
| **Настройки** | **Папка zapret (выбор/установка с нуля) и ядро**, игровой фильтр и порты, **режим YouTube WS (zapret 2.x)**, режимы IPSet, обновление IP-листа, замена активных фейк-пакетов, тема и масштаб, TCP timestamps, очистка кэша Discord, автозапуск через планировщик, **автолечение ускорения** |
| **Списки** | Редактор 8 файлов списков, подсветка дублей и `*.`, массовая вставка и «причёсывание», **пометка своих изменений** в официальных списках (`baseline`/`changes`/`news`) с переносом при обновлении zapret |
| **Установленные версии** | Все компоненты в одном месте: менеджер, zapret, TG WS Proxy — текущая и доступная версия, **«Проверить всё»** и **«Обновить всё»**, установка любой стабильной версии zapret (1.x и 2.x), **переключение между уже установленными копиями zapret** без повторного скачивания, **переименование папки по версии**, резервные копии |
| **Диагностика** | около 35 проверок: BFE, службы-конфликты (Killer, Intel, Check Point, SmartByte, VPN, сторонние ускорители), **ядро и соответствие ему службы, Lua-скрипты и фейки zapret 2.x, YouTube WS**, прокси, TCP timestamps, DoH, hosts, целостность списков, **аудит и докачивание fake-файлов (blobs)**, зависший WinDivert, TG WS Proxy — с кнопками исправления |
| **Инструменты** | Служба Windows, файл hosts (официальный список), официальный тест стратегий, кэш Discord, папки, **резервная копия настроек и списков `.zmb`** |
| **О программе** | Крупный логотип, версия, компоненты, лицензия, ссылки и поддержка проекта |

Скриншоты: [Стратегии](docs/rust/screenshots/strategies.png) ·
[Тест](docs/rust/screenshots/test.png) · [Списки](docs/rust/screenshots/lists.png) ·
[Настройки](docs/rust/screenshots/settings.png) · [TG-прокси](docs/rust/screenshots/tgproxy.png) ·
[Диагностика](docs/rust/screenshots/diagnostics.png) · [О программе](docs/rust/screenshots/about.png)

## Какое ядро zapret поддерживается

Менеджер работает с обеими ветками сборки Flowseal и определяет ядро автоматически
по `service.bat` (а не только по файлам — после обновления в `bin` может остаться
exe прежнего ядра):

| | zapret 1.x | zapret 2.x |
| --- | --- | --- |
| Ядро | `bin\winws.exe` | `bin\winws2.exe` |
| Стратегии | `general*.bat` с `--dpi-desync…` | профили `--new` / `--filter-*` / `--lua-desync`, каталог `lua\` |
| Дополнительно | — | `--chdir`, режим **YouTube WS** |

Для 2.x работают запуск–остановка–перезапуск, установка службы, тест стратегий,
списки, IPSet, замена фейков, обновление (включая переход 1.x ↔ 2.x) и диагностика.
Особенности:

- **YouTube WS** — отдельный профиль `GooglevideoWS` для загрузки видео: режимы
  `disabled` / `ws-fake` / `ws-disorder` / `ws-disorder2` (по умолчанию
  `ws-disorder`, как в `service.bat`), файл `utils\youtube_ws.enabled`.
  Настраивается на странице «Настройки», есть быстрый переключатель на «Обзоре».
  При обновлении zapret настройка сохраняется.
- **Автоподбор** desync-параметров работает только со стратегиями 1.x: он
  перебирает `--dpi-desync…`, которых в Lua-профилях 2.x нет. Для 2.x стратегия
  выбирается вручную — все `general*.bat` разобраны и запускаются как обычно.
- При обновлении между ядрами служба пересоздаётся уже с новым `winws*.exe`;
  диагностика отдельно проверяет, что служба не осталась на прежнем ядре.

Тестовые сборки (`2.0.0-rc*` и подобные) по-прежнему не предлагаются.

## Где размещать программу

Служба `zapret` и автозапуск работают с повышенными правами, поэтому папка
(и её родительские каталоги) должна быть доступна на запись только
администраторам. Всё ставится в один каталог:
`C:\Program Files\ZapretManager\Zapret`, `...\TgWsProxy` и `...\tgwsproxy-src`
для тихого режима. Сам `ZapretManager.exe` тоже удобно положить в
`C:\Program Files\ZapretManager` — тогда автозапуск разрешён.

Не подходят `Downloads`, `Desktop`, `%TEMP%` и папки, где у `Users` /
`Authenticated Users` есть изменение: подмена `bin\winws.exe`, DLL или
`WinDivert64.sys` даст SYSTEM. При первом запуске из такой папки менеджер
предложит перенести себя в `C:\Program Files\ZapretManager` и перезапуститься;
при отказе включится портативный режим без службы и автозапуска. Если в
стандартной папке уже есть другая версия, более новая текущая предлагается к
замене, а более новая установленная — к запуску; ошибки «другая версия» больше
нет. С 2.9.9
менеджер проверяет владельца и DACL и не устанавливает службу/автозапуск из
такой папки; уже установленную небезопасную службу он предложит удалить, а
задачу автозапуска на незащищённый exe удалит сам. Папку `C:\Zapret` можно
оставить, если ограничить права через `icacls` (см. [SECURITY.md](SECURITY.md)).

## Сборка

Нужен **Rust 1.88+** для Windows (x86_64). Проще всего установить через [rustup](https://rustup.rs).

```powershell
# из корня репозитория
cargo build --release
# готовый файл: target\release\ZapretManager.exe
```

Или скриптом (сам выставит ASCII-путь сборки и соберёт `dist\` с контрольной суммой):

```powershell
.\build.ps1
```

**Про GNU-тулчейн.** Если Rust установлен с `x86_64-pc-windows-gnu`, линковщик MinGW не умеет
работать с путями, где есть кириллица или пробелы. Поэтому `build.ps1` и CI собирают с
`CARGO_TARGET_DIR` во временной ASCII-папке; при ручной сборке из такой папки задайте её сами:

```powershell
$env:CARGO_TARGET_DIR = "$env:TEMP\zapret-build"
cargo build --release
```

С MSVC-тулчейном (`x86_64-pc-windows-msvc`) это не требуется.

Крейты `windows-sys`/`windows-link` на GNU-тулчейне собираются через `raw-dylib`, для этого
нужны `dlltool.exe`, `as.exe` и `windres.exe` из **MinGW-w64**. `build.ps1` ищет их в
`C:\tools\winlibs\mingw64\bin`, `C:\msys64\mingw64\bin`, `C:\mingw64\bin` и
`%LOCALAPPDATA%\Programs\mingw64\bin` и сам добавляет папку в `PATH`. Для `cargo test` вручную
добавьте её так же:

```powershell
$env:PATH = "C:\tools\winlibs\mingw64\bin;$env:PATH"
cargo test
```

## Запуск

```
ZapretManager.exe                 — обычный запуск (UAC запросится, если нужно)
ZapretManager.exe --tray          — свернуться в трей
ZapretManager.exe --autostart     — тихий старт (задача планировщика)
ZapretManager.exe --root=<папка>  — указать папку zapret вручную
ZapretManager.exe --diag          — прогнать диагностику в журнал и выйти
ZapretManager.exe --selftest      — внутренняя самопроверка (13 проверок) и выход с кодом 0/1
ZapretManager.exe --check-site=<домен> — проверить сайт из командной строки
ZapretManager.exe --app-watch=<PID>    — наблюдение за приложением и добавление найденного
ZapretManager.exe --guard-once    — один проход фонового сторожа
ZapretManager.exe --blobs-repair  — проверить и докачать fake-файлы
ZapretManager.exe --cleanup       — убрать старые резервные копии и временные файлы
ZapretManager.exe --restore-uac   — вернуть стандартные значения UAC (5/1)
ZapretManager.exe --tg-prepare    — скачать исходники TG WS Proxy и портативный Python
ZapretManager.exe --tg-start      — запустить TG WS Proxy (с учётом выбранного режима)
ZapretManager.exe --tg-stop       — остановить TG WS Proxy
ZapretManager.exe --check-self    — проверить обновление менеджера
ZapretManager.exe --self-update   — обновиться без интерфейса
ZapretManager.exe --apply-update  — служебный режим замены exe (вызывается автоматически)
ZapretManager.exe --limited       — работать без прав администратора
ZapretManager.exe --shot=<файл> --shot-page=<страница> — снимок окна для документации
```

Журнал и настройки — в `data\` рядом с exe (если папка недоступна для записи —
`%APPDATA%\ZapretManager`). Формат `manager.ini` — `key=value`, его можно править вручную.

## Как это устроено

```
src/
  main.rs            — точка входа, CLI-режимы, UAC, один экземпляр
  lib.rs             — библиотека (движок + интерфейс), версия приложения
  build.rs           — встраивание иконки, манифеста и версии в exe (windres/rc.exe)
  util.rs            — версии, натуральная сортировка, SHA-256, время, валидация
  engine/            — вся логика без UI
    install.rs       — поиск установки zapret, ядро (1.x/2.x), разбор стратегий и версии
    bat.rs           — превращение .bat-стратегии в аргументы winws.exe / winws2.exe
    youtube_ws.rs    — режим YouTube WS из zapret 2.x (utils\youtube_ws.enabled)
    ops.rs           — запуск/остановка ядра, служба, IPSet, фейки, hosts, кэш Discord
    service.rs       — Service Control Manager (без sc.exe)
    process.rs, sys.rs — Win32: процессы, реестр, UAC, окна, значок в трее
    http.rs          — HTTP-клиент на WinHTTP (системный TLS, редиректы, прогресс)
    netcheck.rs      — DNS/TCP/TLS/HTTP/ICMP-проверки
    doctor.rs        — доктор сайтов, связанные адреса, запись в списки/hosts
    guard.rs         — фоновый сторож по журналу DNS (wevtutil)
    appprobe.rs      — проверка приложения
    lists.rs         — пометка изменений официальных списков, чистка, вставка
    tester.rs        — тест стратегий и разбор официальных отчётов
    autotune.rs      — автоподбор desync-параметров
    diagnostics.rs   — проверки и исправления
    blobs.rs         — аудит и докачивание fake-файлов
    update.rs        — GitHub Releases, установка zapret, самообновление
    tgproxy.rs       — TG WS Proxy (exe с треем и тихий режим)
    tgsource.rs      — тихий режим: исходники Flowseal + портативный Python
    prefs.rs, config.rs, paths.rs, textfile.rs, log.rs, backup.rs, uninstall.rs,
    autostart.rs, gamefilter.rs, winverify.rs, selftest.rs
  ui/                — egui/eframe
    app.rs           — окно, сайдбар, статусбар, фоновые задачи, уведомления
    theme.rs         — тёмная/светлая палитра, системные шрифты Segoe UI/Consolas
    widgets.rs       — карточки, кнопки, переключатели, прогресс
    tray.rs          — Shell_NotifyIcon и собственное меню в отдельном потоке
    pages/           — 11 страниц + мастер первой настройки
```

Внешние крейты: `eframe`/`egui` (GUI), `windows-sys` (Win32), `native-tls` (TLS-проверка с SNI),
`zip` (распаковка обновлений), `serde_json` (GitHub API), `png` (иконки), `rfd` (диалоги файлов).
Подробнее о внутреннем устройстве — [docs/rust/README.md](docs/rust/README.md).

**Решения, которые стоит знать:**

- Служба создаётся через SCM API, а не `sc.exe`; автозапуск — через XML-задачу планировщика.
- HTTP — WinHTTP с системным TLS 1.2/1.3; тело ответа ограничено, `https → http` запрещён.
- Журнал DNS читается через `wevtutil` (XML), а не через API журналов.
- Список процессов и командные строки — Toolhelp + `NtQueryInformationProcess`, без WMI.
- **Тихий режим TG WS Proxy**: страница «TG-прокси» скачивает официальные исходники
  Flowseal и портативный Python, запускает прокси через `pythonw.exe` — без окна и без
  иконки в трее. Системный Python не нужен.
- Самообновление менеджера рассчитано на публичные GitHub Releases: обязательный
  `checksums.txt`, проверка подписи, размера и хэша до и после копирования.
  Если при сборке задан `ZAPRET_SIGNER_SHA256`, принимается только подпись
  закреплённого сертификата.
- Иконки разделов — из системного шрифта Segoe MDL2 Assets (Windows 10/11), с запасными символами.
- Окно запоминает размер и состояние «развёрнуто»; заголовок окрашивается под тему.
- Для приватного репозитория самообновление можно включить переменной `ZAPRET_GITHUB_TOKEN`
  (токен с доступом к релизам): тогда проверка и скачивание идут через GitHub API.

## Проверки

```powershell
cargo test      # 70 тестов + 1 сетевой (--ignored): .bat-парсер (1.x и 2.x), YouTube WS, списки, версии, ядра, SHA-256, время
cargo test -- --ignored   # сетевой тест: реальный GitHub API должен пропускать только тестовые сборки
cargo clippy    # по желанию
```

Дополнительно: `ZapretManager.exe --selftest` (13 проверок без сети и изменений системы,
включая разбор стратегий 2.x и YouTube WS) и `ZapretManager.exe --diag`
(около 35 проверок окружения в журнал).

## Антивирус и ложные срабатывания

Defender иногда помечает `ZapretManager.exe` как `Trojan:Win32/Bearfoos.A!ml` —
это ложное срабатывание ML-эвристики (утилита управляет сетью, службами и
WinDivert).

Сверьте SHA-256 с `checksums.txt` из релиза
(`Get-FileHash .\ZapretManager.exe -Algorithm SHA256`). Если хэш совпал —
восстановите файл из карантина и отправьте ложное срабатывание в Microsoft.
Подробнее: [SECURITY.md](SECURITY.md).

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org/).

- **Authors / committers:** [RoBiN19666](https://github.com/RoBiN19666) (owner).
- **Reviewers:** [RoBiN19666](https://github.com/RoBiN19666); changes from outside
  contributors require review by the owner.
- **Approvers:** [RoBiN19666](https://github.com/RoBiN19666); each signing request
  is approved manually.

This program will not transfer any information to other networked systems unless
specifically requested by the user or the person installing or operating it.

Релизы собираются в GitHub Actions и подписываются Authenticode, когда в
репозитории заданы секреты подписи; до этого выходят неподписанными. Чтобы
закрепить издателя, при сборке задаётся `ZAPRET_SIGNER_SHA256` (SHA-256
сертификата, не файла); тогда самообновление принимает только подпись этого
сертификата. Телеметрии нет, сеть используется только для обновлений и проверок
по действию пользователя. Подробнее: [SECURITY.md](SECURITY.md).

## Благодарности

Проект существует только потому, что есть люди, которые сделали и продолжают делать
сам обход блокировок:

- **[bol-van/zapret](https://github.com/bol-van/zapret)** (bol-van) — ядро обхода DPI,
  на котором всё держится. Спасибо за `winws` и подробную документацию.
- **[Flowseal/zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube)**
  (Flowseal и контрибьюторы) — сборка zapret под Discord/YouTube, стратегии `general*.bat`,
  `service.bat`, списки и фейк-пакеты, `utils/targets.txt` и официальный тест стратегий.
- **[Flowseal/tg-ws-proxy](https://github.com/Flowseal/tg-ws-proxy)** (Flowseal) —
  MTProto-прокси Telegram через WebSocket, включая тихий режим из исходников.
- **[basil00/WinDivert](https://github.com/basil00/WinDivert)** — драйвер перехвата пакетов,
  без которого zapret не работает.
- Сообществу проекта zapret — за обсуждения стратегий, отчёты и тесты на живых провайдерах.

Отдельная благодарность авторам библиотек, на которых собран менеджер:
[egui/eframe](https://github.com/emilk/egui) (emilk и участники), `windows-sys`,
[native-tls](https://github.com/sfackler/rust-native-tls), [zip-rs](https://github.com/zip-rs/zip2),
[serde_json](https://github.com/serde-rs/json), [rfd](https://github.com/PolyMeilex/rfd).

Zapret Manager — неофициальная оболочка: она не связана с bol-van, Flowseal и Microsoft.
Все права на zapret, WinDivert и TG WS Proxy принадлежат их авторам и распространяются
по их лицензиям.

## Лицензия

MIT — см. [LICENSE](LICENSE). Copyright (c) 2026 RoBiN19666.

Проект не содержит код zapret, zapret-discord-youtube, TG WS Proxy и WinDivert: они скачиваются
с официальных источников и распространяются по своим лицензиям — перечень и ссылки
в [NOTICE.md](NOTICE.md).

---

Проект сделан с помощью инструмента **[DeepSeek Harness](https://deepseek.com)** — агентной среды
разработки: код, документация и проверки писались и ревьюились в ней.
