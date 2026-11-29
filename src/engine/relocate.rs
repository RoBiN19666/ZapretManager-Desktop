//! Первый запуск из пользовательской папки: предложить перенести программу
//! в `C:\Program Files\ZapretManager` и перезапуститься оттуда.
//!
//! Это не «тихое» перемещение: без явного согласия пользователя ничего не
//! копируется. Перенос нужен, чтобы служба и автозапуск работали из защищённой
//! папки, а не из `Downloads`/`Desktop`.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::config::Ini;
use super::{log, paths, secure, sys};

#[derive(Clone, Copy)]
pub enum RelocationAction {
    Move { replace: bool },
    UseTarget,
}

pub struct RelocationPrompt {
    pub title: String,
    pub body: String,
    pub ok_text: String,
    pub action: RelocationAction,
}

/// Проверить, нужно ли предложить перенос/обновление. Ничего не показывает
/// и ничего не меняет: окно рисует приложение в своём стиле.
pub fn pending(ini: &Ini) -> Option<RelocationPrompt> {
    if !sys::is_admin()
        || ini.get_bool("PortableMode", false)
        || !ini.get("SetupDone", "").trim().is_empty()
    {
        return None;
    }
    if secure::check_manager_exe().is_ok() {
        return None;
    }

    let current = paths::exe_path();
    let target_dir = target_dir()?;
    if current
        .parent()
        .map(|parent| {
            parent
                .as_os_str()
                .eq_ignore_ascii_case(target_dir.as_os_str())
        })
        .unwrap_or(false)
    {
        return None;
    }

    let name = current
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("ZapretManager.exe"));
    let target = target_dir.join(name);
    let current_version = crate::APP_VERSION.to_string();
    let target_exists = target.is_file();

    if !target_exists {
        return Some(RelocationPrompt {
            title: "Перенос в Program Files".to_string(),
            body: format!(
                "Программа запущена из папки:\n{}\n\n\
                 Из пользовательской папки нельзя установить службу и автозапуск: \
                 файлы программы может подменить обычный пользователь.\n\n\
                 Перенести Zapret Manager в {} и перезапустить?",
                current
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default(),
                target_dir.to_string_lossy()
            ),
            ok_text: "Перенести".to_string(),
            action: RelocationAction::Move { replace: false },
        });
    }

    let Some(target_version) = file_version(&target) else {
        return Some(RelocationPrompt {
            title: "Заменить установленную копию".to_string(),
            body: format!(
                "В {} уже есть ZapretManager.exe, но версию определить не удалось.\n\
                 Заменить его текущей версией {}?",
                target_dir.to_string_lossy(),
                current_version
            ),
            ok_text: "Заменить".to_string(),
            action: RelocationAction::Move { replace: true },
        });
    };

    match crate::util::version_cmp(&current_version, &target_version) {
        std::cmp::Ordering::Greater => Some(RelocationPrompt {
            title: "Обновление установленной копии".to_string(),
            body: format!(
                "В {} уже установлена версия {}.\n\
                 Текущая версия {} новее.\n\n\
                 Заменить установленную версию текущей и перезапуститься?",
                target_dir.to_string_lossy(),
                target_version,
                current_version
            ),
            ok_text: "Заменить".to_string(),
            action: RelocationAction::Move { replace: true },
        }),
        std::cmp::Ordering::Less => Some(RelocationPrompt {
            title: "Установлена более новая версия".to_string(),
            body: format!(
                "В {} уже установлена более новая версия {}.\n\
                 Запустить её вместо текущей {}?",
                target_dir.to_string_lossy(),
                target_version,
                current_version
            ),
            ok_text: "Запустить".to_string(),
            action: RelocationAction::UseTarget,
        }),
        std::cmp::Ordering::Equal => {
            let same_hash = crate::util::sha256_file(&current)
                .eq_ignore_ascii_case(&crate::util::sha256_file(&target));
            let source_mtime = std::fs::metadata(&current)
                .and_then(|m| m.modified())
                .ok();
            let target_mtime = std::fs::metadata(&target)
                .and_then(|m| m.modified())
                .ok();
            let current_not_older = match (source_mtime, target_mtime) {
                (Some(source), Some(target)) => source >= target,
                _ => true,
            };
            if same_hash {
                Some(RelocationPrompt {
                    title: "Уже установлен".to_string(),
                    body: format!(
                        "В {} уже установлена версия {}.\n\
                         Запустить установленную копию?",
                        target_dir.to_string_lossy(),
                        target_version
                    ),
                    ok_text: "Запустить".to_string(),
                    action: RelocationAction::UseTarget,
                })
            } else if current_not_older {
                Some(RelocationPrompt {
                    title: "Обновление сборки".to_string(),
                    body: format!(
                        "В {} установлена версия {}, но файл сборки старее текущего.\n\
                         Заменить его текущей сборкой {} и перезапуститься?",
                        target_dir.to_string_lossy(),
                        target_version,
                        current_version
                    ),
                    ok_text: "Заменить".to_string(),
                    action: RelocationAction::Move { replace: true },
                })
            } else {
                Some(RelocationPrompt {
                    title: "Установлена более новая сборка".to_string(),
                    body: format!(
                        "В {} уже установлена версия {}, и её файл новее текущего.\n\
                         Запустить установленную сборку?",
                        target_dir.to_string_lossy(),
                        target_version
                    ),
                    ok_text: "Запустить".to_string(),
                    action: RelocationAction::UseTarget,
                })
            }
        }
    }
}

/// Выполнить выбранное действие. При успехе вызывающий должен завершиться:
/// новая копия уже запущена.
pub fn execute(action: RelocationAction) -> Result<(), String> {
    let current = paths::exe_path();
    let target_dir = target_dir().ok_or_else(|| "не удалось определить Program Files".to_string())?;
    let name = current
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("ZapretManager.exe"));
    let target = target_dir.join(name);
    if let RelocationAction::Move { replace } = action {
        relocate(&current, &target_dir, replace)?;
        log::ok(format!(
            "Программа перенесена в {}.",
            target_dir.to_string_lossy()
        ));
    }
    launch_target(&target, &target_dir)
}

fn launch_target(target: &Path, target_dir: &Path) -> Result<(), String> {
    // Мутекс одиночного экземпляра уже мог быть взят в main.
    sys::release_single_instance();
    let mut command = Command::new(target);
    command
        .args(std::env::args_os().skip(1))
        .current_dir(target_dir);
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn file_version(path: &Path) -> Option<String> {
    use std::ffi::c_void;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };

    let wide = sys::wide(&path.to_string_lossy());
    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            wide.as_ptr(),
            0,
            size,
            data.as_mut_ptr() as *mut c_void,
        ) == 0
        {
            return None;
        }
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let sub = sys::wide("\\");
        if VerQueryValueW(
            data.as_ptr() as *const c_void,
            sub.as_ptr(),
            &mut ptr,
            &mut len,
        ) == 0
            || ptr.is_null()
            || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = &*(ptr as *const VS_FIXEDFILEINFO);
        let ms = info.dwFileVersionMS;
        let ls = info.dwFileVersionLS;
        if ms == 0 && ls == 0 {
            return None;
        }
        Some(format!(
            "{}.{}.{}.{}",
            ms >> 16,
            ms & 0xffff,
            ls >> 16,
            ls & 0xffff
        ))
    }
}

fn target_dir() -> Option<PathBuf> {
    let program_files = std::env::var("ProgramFiles")
        .or_else(|_| std::env::var("ProgramW6432"))
        .unwrap_or_else(|_| r"C:\Program Files".to_string());
    if program_files.trim().is_empty() {
        return None;
    }
    Some(Path::new(&program_files).join("ZapretManager"))
}

fn relocate(current: &Path, target_dir: &Path, replace: bool) -> Result<(), String> {
    std::fs::create_dir_all(target_dir).map_err(|e| {
        format!(
            "не удалось создать {}: {}",
            target_dir.to_string_lossy(),
            e
        )
    })?;
    let name = current
        .file_name()
        .ok_or_else(|| "не удалось определить имя exe".to_string())?;
    let target = target_dir.join(name);

    if target.exists() {
        if !replace {
            return Err(format!(
                "в {} уже есть другая версия ZapretManager.exe",
                target_dir.to_string_lossy()
            ));
        }
        let backup = target.with_file_name(format!("{}.old", name.to_string_lossy()));
        let _ = std::fs::remove_file(&backup);
        std::fs::rename(&target, &backup)
            .map_err(|e| format!("не удалось освободить старый exe: {}", e))?;
        if let Err(e) = copy_exe(current, &target) {
            let _ = std::fs::rename(&backup, &target);
            return Err(e);
        }
        let _ = std::fs::remove_file(&backup);
    } else {
        copy_exe(current, &target)?;
    }

    // Настройки первого запуска: если manager.ini уже есть, переносим его.
    let old_config = paths::config_path();
    let new_data = target_dir.join("data");
    std::fs::create_dir_all(&new_data).map_err(|e| e.to_string())?;
    let new_config = new_data.join("manager.ini");
    if old_config.is_file()
        && !new_config.exists()
        && !old_config
            .to_string_lossy()
            .eq_ignore_ascii_case(&new_config.to_string_lossy())
    {
        std::fs::copy(&old_config, &new_config)
            .map_err(|e| format!("копирование manager.ini: {}", e))?;
    }
    Ok(())
}

fn copy_exe(current: &Path, target: &Path) -> Result<(), String> {
    let name = target
        .file_name()
        .ok_or_else(|| "не удалось определить имя exe".to_string())?;
    let tmp = target.with_file_name(format!(".{}.new", name.to_string_lossy()));
    let _ = std::fs::remove_file(&tmp);
    std::fs::copy(current, &tmp).map_err(|e| format!("копирование exe: {}", e))?;
    let source_hash = crate::util::sha256_file(current);
    let copy_hash = crate::util::sha256_file(&tmp);
    if source_hash.is_empty() || !source_hash.eq_ignore_ascii_case(&copy_hash) {
        let _ = std::fs::remove_file(&tmp);
        return Err("скопированный exe не совпал по SHA-256".to_string());
    }
    std::fs::rename(&tmp, target).map_err(|e| format!("переименование exe: {}", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_self_to_target() {
        let base = std::env::temp_dir().join(format!(
            "zm-relocate-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let source_dir = base.join("source");
        let target = base.join("target");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&source_dir).unwrap();
        let source = source_dir.join("ZapretManager.exe");
        std::fs::write(&source, b"MZ test").unwrap();

        relocate(&source, &target, false).expect("relocate");
        let copied = target.join("ZapretManager.exe");
        assert!(copied.is_file());
        assert_eq!(
            crate::util::sha256_file(&source),
            crate::util::sha256_file(&copied)
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn reads_dist_version_when_available() {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/ZapretManager.exe");
        if !exe.is_file() {
            return;
        }
        let version = file_version(&exe).expect("file version");
        assert_eq!(
            crate::util::version_cmp(&version, crate::APP_VERSION),
            std::cmp::Ordering::Equal,
            "version={version}, app={}",
            crate::APP_VERSION
        );
    }

    #[test]
    fn overwrite_replaces_existing_target() {
        let base = std::env::temp_dir().join(format!(
            "zm-relocate-overwrite-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let source = base.join("new").join("ZapretManager.exe");
        let target = base.join("target");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(&source, b"MZ new").unwrap();
        std::fs::write(target.join("ZapretManager.exe"), b"MZ old").unwrap();

        relocate(&source, &target, true).expect("overwrite");
        let copied = target.join("ZapretManager.exe");
        assert_eq!(
            crate::util::sha256_file(&source),
            crate::util::sha256_file(&copied)
        );
        assert!(!target.join("ZapretManager.exe.old").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
