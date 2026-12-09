//! Самопроверка: быстрый headless-прогон ключевых частей приложения.

use std::path::{Path, PathBuf};

use crate::util::{sha256_bytes, hex_lower, version_cmp};

use super::install::ZapretInstall;
use super::{bat, config::Ini, gamefilter::{GameFilterMode, GameFilterState}, lists, service, textfile};

#[derive(Debug, Clone)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "zapret-selftest-{}-{}",
        tag,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Все проверки; текст результата пишется в журнал вызывающей стороной.
pub fn run(install: &ZapretInstall) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut add = |name: &str, ok: bool, detail: String| {
        checks.push(Check {
            name: name.to_string(),
            ok,
            detail,
        });
    };

    // Версии
    let versions_ok = version_cmp("1.10.4", "1.9.9").is_gt()
        && version_cmp("1.4.0-pre1", "1.4.0").is_lt()
        && version_cmp("1.4.0", "1.4.0.0").is_eq();
    add("Сравнение версий", versions_ok, "1.10.4 > 1.9.9, pre < release".to_string());

    // SHA-256
    let sha = hex_lower(&sha256_bytes(b"abc"));
    add(
        "SHA-256",
        sha == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        sha,
    );

    // Конфиг
    let dir = temp_dir("config");
    let path = dir.join("manager.ini");
    let mut ini = Ini::load(&path);
    ini.set("Root", r"C:\zapret");
    ini.set_bool("CloseToTray", true);
    ini.set_int("UiScale", 110);
    let saved = ini.save().is_ok();
    let loaded = Ini::load(&path);
    let config_ok = saved
        && loaded.get("Root", "") == r"C:\zapret"
        && loaded.get_bool("CloseToTray", false)
        && loaded.get_int("UiScale", 0) == 110;
    add("manager.ini", config_ok, path.to_string_lossy().to_string());
    let _ = std::fs::remove_dir_all(&dir);

    // Игровой фильтр
    let dir = temp_dir("gf");
    let gf_path = dir.join("utils").join("game_filter.enabled");
    let gf = GameFilterState {
        mode: GameFilterMode::Tcp,
        tcp_range: "1024-2048,3000-4000".to_string(),
        udp_range: "5000-6000".to_string(),
    };
    let saved = gf.save(&dir.to_string_lossy()).is_ok();
    let loaded = GameFilterState::load(&dir.to_string_lossy());
    let gf_ok = saved
        && loaded.mode == GameFilterMode::Tcp
        && loaded.tcp_range == "1024-2048,3000-4000"
        && loaded.tcp_token() == "1024-2048,3000-4000"
        && loaded.udp_token() == "12";
    add(
        "Игровой фильтр",
        gf_ok,
        format!("{} / {}", loaded.mode.as_str(), loaded.tcp_range),
    );
    let _ = gf_path;
    let _ = std::fs::remove_dir_all(&dir);

    // Стратегии и .bat-парсер (1.x и 2.x)
    if install.is_valid() {
        let mut total = 0usize;
        let mut failed = Vec::new();
        let gf = GameFilterState::load(&install.root);
        for strategy in &install.strategies {
            total += 1;
            match bat::get_argv(install, strategy, &gf) {
                Ok(argv) if !argv.is_empty() => {}
                Ok(_) => failed.push(format!("{}: пустые аргументы", strategy.name)),
                Err(e) => failed.push(format!("{}: {}", strategy.name, e)),
            }
        }
        add(
            "Стратегии (.bat → argv)",
            total > 0 && failed.is_empty(),
            if failed.is_empty() {
                format!("разобрано {}/{}, ядро {}", total, total, install.core.label())
            } else {
                failed.join("; ")
            },
        );
        add(
            "Установка zapret",
            true,
            format!(
                "{} (версия {}, ядро {}, {})",
                install.root,
                if install.version.is_empty() { "?" } else { &install.version },
                install.core.label(),
                install.winws_name()
            ),
        );
    } else {
        add(
            "Стратегии (.bat → argv)",
            false,
            "папка zapret не найдена — укажите --root".to_string(),
        );
    }

    // zapret 2.x: определение ядра, разбор .bat и профиль YouTube WS
    let dir = temp_dir("v2");
    let v2 = dir.join("zapret-discord-youtube-2.0.0");
    let _ = std::fs::create_dir_all(v2.join("bin"));
    let _ = std::fs::create_dir_all(v2.join("lists"));
    let _ = std::fs::create_dir_all(v2.join("lua"));
    let _ = std::fs::create_dir_all(v2.join("utils"));
    let _ = textfile::write_text(
        &v2.join("service.bat"),
        "set \"LOCAL_VERSION=2.0.0\"\r\nsc create zapret binPath= \"\\\"%BIN_PATH%winws2.exe\\\" !ARGS!\"\r\n",
    );
    let _ = textfile::write_text(&v2.join("bin").join("winws2.exe"), "");
    for name in ["zapret-lib.lua", "zapret-antidpi.lua", "blobs.lua"] {
        let _ = textfile::write_text(&v2.join("lua").join(name), "-- lua\n");
    }
    let _ = textfile::write_text(
        &v2.join("general.bat"),
        "@echo off\r\n\
set \"BIN=%~dp0bin\\\"\r\n\
set \"LISTS=%~dp0lists\\\"\r\n\
set \"LUA=%~dp0lua\\\"\r\n\
start \"zapret\" /min \"%BIN%winws2.exe\" --wf-tcp-out=80,443,%GameFilterTCP% %YoutubeWSOptions% ^\r\n\
\r\n\
--lua-init=@\"%LUA%zapret-lib.lua\" ^\r\n\
--new ^\r\n\
\r\n\
%YoutubeWSProfile% --name=\"Domain Quic\" --filter-udp=443 --lua-desync=fake:blob=quic_google\r\n",
    );
    let inst_v2 = ZapretInstall::new(&v2.to_string_lossy());
    let gf_default = GameFilterState::default();
    let argv = inst_v2
        .strategies
        .first()
        .and_then(|s| bat::get_argv(&inst_v2, s, &gf_default).ok())
        .unwrap_or_default();
    let ws_v2_ok = inst_v2.core == super::install::Core::V2
        && inst_v2.is_valid()
        && argv.first().map(|a| a == "--chdir").unwrap_or(false)
        && argv.iter().any(|a| a.contains("--wf-tcp-out=80,443,12"))
        && argv.iter().any(|a| a.contains("--name=GooglevideoWS"))
        && argv.iter().any(|a| a.contains("wssize-retry.lua"))
        && argv.iter().any(|a| a.contains("quic_google"));
    add(
        "zapret 2.x: .bat, --chdir и YouTube WS",
        ws_v2_ok,
        format!(
            "ядро {}, стратегий {}, аргументов {}",
            inst_v2.core.label(),
            inst_v2.strategies.len(),
            argv.len()
        ),
    );

    // YouTube WS: файл настроек и подстановки
    let ws_mode = super::youtube_ws::YoutubeWsState {
        mode: super::youtube_ws::WsMode::Disorder2,
        from_missing_file: false,
    };
    let saved = ws_mode.save(&v2.to_string_lossy()).is_ok();
    let loaded_ws = super::youtube_ws::YoutubeWsState::load(&v2.to_string_lossy());
    let ws_ok = saved
        && loaded_ws.mode == super::youtube_ws::WsMode::Disorder2
        && loaded_ws
            .options(&v2.to_string_lossy())
            .contains("--ipcache-hostname=1")
        && loaded_ws
            .profile(&v2.to_string_lossy())
            .contains("endhost-3");
    add(
        "YouTube WS: режим и аргументы",
        ws_ok,
        format!("режим {}", loaded_ws.mode.as_str()),
    );
    let _ = std::fs::remove_dir_all(&dir);

    // Списки: baseline + сохранение из редактора
    let dir = temp_dir("lists");
    let data = dir.join("data");
    let lists_dir = dir.join("lists");
    let _ = std::fs::create_dir_all(&data);
    let _ = std::fs::create_dir_all(&lists_dir);
    let file = lists_dir.join("list-general.txt");
    let _ = textfile::write_text(
        &file,
        "# official\na.com\nb.com\n",
    );
    let mut lc = lists::ListChanges::load(&file, &data);
    let baseline_ok = lc.baseline.len() == 2 && lc.added.is_empty();
    let editor = "# official\na.com\nb.com\nmy.example\n";
    let saved = lc.save_from_editor(editor).is_some();
    let reloaded = lists::ListChanges::load(&file, &data);
    let text = textfile::read(&file);
    let lists_ok = baseline_ok
        && saved
        && reloaded
            .added
            .iter()
            .any(|e| e.eq_ignore_ascii_case("my.example"))
        && text.contains(lists::BLOCK_START)
        && text.contains("my.example");
    add(
        "Списки: baseline и блок добавлений",
        lists_ok,
        format!(
            "baseline {}, добавлено {}, файл {} байт",
            reloaded.baseline.len(),
            reloaded.added.len(),
            text.len()
        ),
    );

    // Официальные списки: применение после обновления.
    // Симулируем обновление: файл приходит заново (только официальные строки),
    // и apply_after_update должен вернуть на место блок «мои добавления».
    let _ = textfile::write_text(&file, "# official\na.com\nb.com\nc.com\n");
    let changed = lists::apply_after_update(&dir, &data);
    let after = textfile::read(&file);
    let transfer_ok = after.contains("my.example")
        && after.contains(lists::BLOCK_START)
        && after.contains("c.com");
    add(
        "Списки: перенос после обновления",
        transfer_ok,
        format!(
            "сообщений {}, в файле {} строк",
            changed.len(),
            after.lines().count()
        ),
    );
    let _ = std::fs::remove_dir_all(&dir);

    // Службы
    let bfe = service::query("BFE");
    add(
        "Service Control Manager",
        bfe.installed,
        format!("BFE: {}", bfe.status),
    );

    // hosts
    let hosts = super::ops::hosts_path();
    let hosts_ok = Path::new(&hosts).is_file() && !textfile::read(&hosts).is_empty();
    add(
        "Файл hosts",
        hosts_ok,
        hosts.to_string_lossy().to_string(),
    );

    // TG-прокси
    let tg_ini = Ini::load(&super::paths::config_path());
    let tg = super::tgproxy::get_state(&tg_ini);
    add(
        "TG WS Proxy",
        true,
        format!(
            "{}:{}; установлен: {}; запущен: {}",
            tg.host, tg.port, tg.installed, tg.running
        ),
    );

    checks
}
