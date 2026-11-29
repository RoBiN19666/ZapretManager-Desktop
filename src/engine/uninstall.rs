//! Удаление компонентов и очистка данных Zapret Manager.

use std::path::{Path, PathBuf};

use crate::engine::config::Ini;
use crate::engine::install::ZapretInstall;
use crate::engine::ops::ZapretOps;
use crate::engine::{autostart, paths, process, sys, tgproxy, tgsource};

/// Ключ пути без завершающего `\`, в нижнем регистре.
fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches('\\')
        .to_lowercase()
}

fn protected_roots() -> Vec<String> {
    let mut roots = Vec::new();
    for var in [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "PUBLIC",
    ] {
        if let Ok(value) = std::env::var(var) {
            if !value.trim().is_empty() {
                roots.push(path_key(Path::new(value.trim())));
            }
        }
    }
    roots
}

/// Не даём скрипту удалить корень диска, `Program Files`, `Windows` или
/// профиль пользователя целиком. Удаляются только известные подкаталоги.
fn add_cleanup_dir(dirs: &mut Vec<PathBuf>, path: &Path) {
    if !path.is_absolute() {
        return;
    }
    let text = path.to_string_lossy();
    if text.len() <= 3 {
        return;
    }
    let key = path_key(path);
    if protected_roots().iter().any(|root| root == &key) {
        return;
    }
    if dirs.iter().any(|existing| path_key(existing) == key) {
        return;
    }
    dirs.push(path.to_path_buf());
}

/// Каталоги и ярлыки, которые нужно убрать. Всё, что не является известным
/// местом установки/данных, сюда не попадает.
fn cleanup_targets(
    extra: &[PathBuf],
    remove_exe: bool,
    remove_data: bool,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();

    if remove_data {
        add_cleanup_dir(&mut dirs, &paths::data_dir());
        add_cleanup_dir(&mut dirs, &paths::exe_dir().join("data"));
        add_cleanup_dir(&mut dirs, &paths::temp_dir());
        if let Ok(appdata) = std::env::var("APPDATA") {
            add_cleanup_dir(
                &mut dirs,
                &Path::new(&appdata).join("ZapretManager"),
            );
        }
    }

    if remove_exe {
        // %LOCALAPPDATA%\ZapretManager содержит компоненты TG, поэтому его
        // удаляем только при полном удалении, а не при «очистить данные».
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            add_cleanup_dir(
                &mut dirs,
                &Path::new(&local).join("ZapretManager"),
            );
        }
        for extra_dir in extra {
            add_cleanup_dir(&mut dirs, extra_dir);
        }
        if let Ok(program_files) = std::env::var("ProgramFiles") {
            add_cleanup_dir(
                &mut dirs,
                &Path::new(&program_files).join("ZapretManager"),
            );
        }
        if let Ok(program_files) = std::env::var("ProgramW6432") {
            add_cleanup_dir(
                &mut dirs,
                &Path::new(&program_files).join("ZapretManager"),
            );
        }
        let exe_dir = paths::exe_dir();
        if exe_dir
            .file_name()
            .map(|name| name.eq_ignore_ascii_case("ZapretManager"))
            .unwrap_or(false)
        {
            add_cleanup_dir(&mut dirs, &exe_dir);
        }

        // Ярлыки, которые пользователь мог создать вручную. Удаляем только
        // точные имена «Zapret Manager».
        for base in [
            std::env::var("APPDATA")
                .ok()
                .map(|v| Path::new(&v).join(r"Microsoft\Windows\Start Menu\Programs")),
            std::env::var("PROGRAMDATA")
                .ok()
                .map(|v| Path::new(&v).join(r"Microsoft\Windows\Start Menu\Programs")),
        ]
        .into_iter()
        .flatten()
        {
            add_cleanup_dir(&mut dirs, &base.join("Zapret Manager"));
            files.push(base.join("Zapret Manager.lnk"));
        }
        for base in [
            std::env::var("USERPROFILE")
                .ok()
                .map(|v| Path::new(&v).join("Desktop")),
            std::env::var("PUBLIC")
                .ok()
                .map(|v| Path::new(&v).join("Desktop")),
        ]
        .into_iter()
        .flatten()
        {
            files.push(base.join("Zapret Manager.lnk"));
        }
    }

    (dirs, files)
}

fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn remove_dir(path: &Path, label: &str, log: &mut String) {
    if !path.exists() {
        return;
    }
    match std::fs::remove_dir_all(path) {
        Ok(()) => log.push_str(&format!("{} удалена. ", label)),
        Err(e) => log.push_str(&format!("Не удалось удалить {}: {}. ", label, e)),
    }
}

fn remove_file(path: &Path, label: &str, log: &mut String) {
    if !path.exists() {
        return;
    }
    match std::fs::remove_file(path) {
        Ok(()) => log.push_str(&format!("{} удалён. ", label)),
        Err(e) => log.push_str(&format!("Не удалось удалить {}: {}. ", label, e)),
    }
}

/// Лежит ли `child` внутри `ancestor` (сравнение без учёта регистра).
fn is_inside(child: &Path, ancestor: &Path) -> bool {
    let child = child.to_string_lossy().to_lowercase();
    let ancestor = ancestor.to_string_lossy().to_lowercase();
    if ancestor.is_empty() {
        return false;
    }
    child == ancestor
        || (child.starts_with(&ancestor)
            && child[ancestor.len()..].starts_with('\\'))
}

/// Можно ли удалять каталог, взятый из `TgDir`.
///
/// `TgDir` живёт в `manager.ini`, который может быть подменён (в том числе
/// восстановлением чужого `.zmb`), поэтому `remove_dir_all` по нему без
/// проверок — это удаление произвольного каталога. Требуем: абсолютный путь,
/// не корень диска, не каталог программы и не его родитель, и чтобы внутри
/// действительно лежал `tgwsproxy*.exe`.
fn safe_tg_dir(dir: &Path) -> bool {
    if !dir.is_absolute() || dir.to_string_lossy().len() <= 3 {
        return false;
    }
    let exe_dir = paths::exe_dir();
    // Новый единый каталог: <ZapretManager>\TgWsProxy — это штатная
    // подпапка, её удалять можно. Сам exe_dir и его родитель — нельзя.
    let is_app_component = dir
        .parent()
        .map(|parent| path_key(parent) == path_key(&exe_dir))
        .unwrap_or(false)
        && dir
            .file_name()
            .map(|name| name.eq_ignore_ascii_case("TgWsProxy"))
            .unwrap_or(false);
    if is_inside(&exe_dir, dir) || (is_inside(dir, &exe_dir) && !is_app_component) {
        return false;
    }
    tgproxy::find_exe_in(dir).is_some()
}

/// Удалить сборку zapret и связанные службы/записи hosts.
/// При `keep_lists` папка lists сохраняется в data\removed-zapret-lists.
pub fn remove_zapret(install: &ZapretInstall, keep_lists: bool) -> Result<String, String> {
    if !sys::is_admin() {
        return Err("Удаление zapret требует прав администратора.".to_string());
    }
    let root = Path::new(&install.root);
    if install.root.trim().is_empty() || !install.is_valid() || !root.is_dir() {
        return Err("Папка zapret не найдена — удалять нечего.".to_string());
    }
    if root.parent().is_none() || root.to_string_lossy().len() <= 3 {
        return Err("Отказано: путь похож на корень диска.".to_string());
    }
    let mut message = String::new();
    let ops = ZapretOps::new(install.clone());
    message.push_str(&ops.remove_service());
    message.push(' ');
    let hosts = ops.clear_hosts_block();
    if !hosts.is_empty() {
        message.push_str(&hosts);
        message.push(' ');
    }
    if keep_lists && install.lists_dir().is_dir() {
        let dst = paths::data_dir().join("removed-zapret-lists");
        match copy_dir(&install.lists_dir(), &dst) {
            Ok(()) => message.push_str(&format!(
                "Списки сохранены в {}. ",
                dst.to_string_lossy()
            )),
            Err(e) => {
                return Err(format!(
                    "Не удалось сохранить списки, удаление отменено: {}",
                    e
                ))
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    match std::fs::remove_dir_all(root) {
        Ok(()) => message.push_str("Папка zapret удалена. "),
        Err(e) => {
            return Err(format!(
                "Служба и hosts очищены, но папку удалить не удалось: {}. Закройте winws.exe и повторите.",
                e
            ))
        }
    }
    let mut ini = Ini::load(&paths::config_path());
    ini.set("Root", "");
    let _ = ini.save();
    Ok(message.trim().to_string())
}

/// Удалить TG WS Proxy, тихий режим и его данные.
pub fn remove_tg(ini: &mut Ini) -> Result<String, String> {
    let mut message = String::new();
    let dir = tgproxy::dir_or_default(ini);
    message.push_str(&tgproxy::stop_all());
    message.push(' ');
    let _ = tgsource::stop();
    if safe_tg_dir(&dir) {
        remove_dir(&dir, "папка TG WS Proxy", &mut message);
    } else {
        message.push_str(
            "Папка TG WS Proxy из настроек не похожа на установку — удаление пропущено. ",
        );
    }
    remove_dir(&tgsource::root_dir(), "исходники TG WS Proxy", &mut message);

    let appdata = std::env::var("APPDATA").unwrap_or_default();
    if !appdata.is_empty() {
        remove_dir(
            &Path::new(&appdata).join("TgWsProxy"),
            "данные TgWsProxy",
            &mut message,
        );
    }
    if let Ok(entries) = std::fs::read_dir(tgproxy::startup_folder()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase().starts_with("tgwsproxy"))
                .unwrap_or(false)
            {
                remove_file(&path, "автозапуск TG WS Proxy", &mut message);
            }
        }
    }
    for key in ["TgExe", "TgDir", "TgVersion", "TgRunMode"] {
        ini.set(key, "");
    }
    let _ = ini.save();
    if message.trim().is_empty() {
        message = "TG WS Proxy не был установлен.".to_string();
    }
    Ok(message.trim().to_string())
}

/// Путь для `.cmd`: `%` раскрывается cmd даже внутри кавычек, поэтому удваиваем.
fn cmd_path(path: &Path) -> String {
    path.to_string_lossy().replace('%', "%%")
}

fn write_cleanup_script(
    remove_exe: bool,
    remove_data: bool,
    extra: &[PathBuf],
) -> Result<PathBuf, String> {
    use std::io::Write as _;

    let exe = paths::exe_path();
    let (dirs, files) = cleanup_targets(extra, remove_exe, remove_data);
    // Скрипт лежит в корне %TEMP%, а не в %TEMP%\ZapretManager: так его можно
    // удалить вместе с каталогом данных, не убивая сам себя.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let script = std::env::temp_dir().join(format!(
        "zm-cleanup-{}-{}.cmd",
        std::process::id(),
        stamp
    ));
    let mut text = String::from("@echo off\r\nsetlocal EnableExtensions\r\n");
    text.push_str(&format!("set \"ZM_PID={}\"\r\n", std::process::id()));
    text.push_str("set /a ZM_WAIT=0\r\n:zm_wait\r\n");
    text.push_str("tasklist /FI \"PID eq %ZM_PID%\" /NH 2>nul | find \"%ZM_PID%\" >nul\r\n");
    text.push_str("if errorlevel 1 goto zm_wait_done\r\n");
    text.push_str("set /a ZM_WAIT+=1\r\n");
    text.push_str("if %ZM_WAIT% geq 30 goto zm_wait_done\r\n");
    text.push_str("timeout /t 1 /nobreak >nul\r\n");
    text.push_str("goto zm_wait\r\n:zm_wait_done\r\n");
    // Не удаляем свежую установку, если пользователь уже запустил новую копию:
    // старый cleanup-скрипт не должен гоняться с переустановкой.
    text.push_str("tasklist /FI \"IMAGENAME eq ZapretManager.exe\" /NH 2>nul | find /I \"ZapretManager.exe\" >nul\r\n");
    text.push_str("if not errorlevel 1 goto zm_skip\r\n");

    if remove_exe {
        text.push_str("set /a ZM_EXE_TRY=0\r\n:zm_delexe\r\n");
        text.push_str(&format!("del /f /q \"{}\" >nul 2>&1\r\n", cmd_path(&exe)));
        text.push_str(&format!(
            "if not exist \"{}\" goto zm_exe_done\r\n",
            cmd_path(&exe)
        ));
        text.push_str("set /a ZM_EXE_TRY+=1\r\n");
        text.push_str("if %ZM_EXE_TRY% geq 20 goto zm_exe_done\r\n");
        text.push_str("timeout /t 1 /nobreak >nul\r\n");
        text.push_str("goto zm_delexe\r\n:zm_exe_done\r\n");
    }

    for dir in &dirs {
        text.push_str(&format!(
            "rmdir /s /q \"{}\" >nul 2>&1\r\n",
            cmd_path(dir)
        ));
    }
    for file in &files {
        text.push_str(&format!(
            "del /f /q \"{}\" >nul 2>&1\r\n",
            cmd_path(file)
        ));
    }
    text.push_str(":zm_skip\r\n");
    text.push_str("del /f /q \"%~f0\" >nul 2>&1\r\n");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&script)
        .map_err(|e| e.to_string())?;
    file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    drop(file);
    process::spawn_hidden(
        "cmd.exe",
        &["/c", &script.to_string_lossy()],
        Some(&std::env::temp_dir()),
    )
    .map_err(|e| e.to_string())?;
    Ok(script)
}

/// Удалить всё: компоненты, службы, автозапуск, данные, ярлыки и сам exe.
pub fn remove_everything(install: &ZapretInstall, ini: &mut Ini) -> Result<String, String> {
    if !sys::is_admin() {
        return Err("Полное удаление требует прав администратора.".to_string());
    }
    let mut message = String::new();
    let mut extra: Vec<PathBuf> = Vec::new();
    if install.is_valid() && !install.root.trim().is_empty() {
        extra.push(PathBuf::from(&install.root));
    }
    let tg_dir = tgproxy::dir_or_default(ini);
    if safe_tg_dir(&tg_dir) {
        extra.push(tg_dir);
    }
    extra.push(tgsource::root_dir());
    if let Ok(appdata) = std::env::var("APPDATA") {
        extra.push(Path::new(&appdata).join("TgWsProxy"));
    }

    if install.is_valid() {
        match remove_zapret(install, false) {
            Ok(m) => message.push_str(&m),
            Err(e) => message.push_str(&format!("zapret: {}. ", e)),
        }
    } else {
        let ops = ZapretOps::new(install.clone());
        message.push_str(&ops.remove_service());
        message.push(' ');
        let _ = ops.clear_hosts_block();
    }
    match remove_tg(ini) {
        Ok(m) => message.push_str(&m),
        Err(e) => message.push_str(&format!("TG WS Proxy: {}. ", e)),
    }
    message.push_str(&autostart::disable());
    message.push(' ');
    write_cleanup_script(true, true, &extra)?;
    message.push_str(
        "После закрытия приложения будут удалены данные, папки, ярлыки и сам ZapretManager.exe.",
    );
    Ok(message.trim().to_string())
}

/// Очистить только данные менеджера: настройки, журнал, копии, отчёты.
/// Приложение закроется, чтобы файлы не были заняты.
pub fn clean_manager_data() -> Result<String, String> {
    let message = autostart::disable();
    write_cleanup_script(false, true, &[])?;
    Ok(format!(
        "{}. Настройки, журнал, резервные копии и отчёты будут удалены после закрытия.",
        message.trim_end_matches('.')
    ))
}
