//! Проверка каталогов, из которых запускается код с повышенными правами.
//!
//! Служба `zapret` работает как LocalSystem, а задача автозапуска — с
//! `HighestAvailable`. Если `winws.exe`, DLL, драйвер или сам менеджер лежат
//! в каталоге, куда может писать обычный пользователь, замена файла даёт
//! эскалацию привилегий. Здесь собраны проверки владельца, DACL, типа диска и
//! reparse points, которые выполняются перед установкой службы и созданием
//! задачи автозапуска (для ручного запуска — предупреждение).

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{GetLastError, LocalFree, HLOCAL, WIN32_ERROR};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    GetAce, GetAclInformation, IsWellKnownSid, LookupAccountSidW, ACL, ACL_SIZE_INFORMATION,
    ACCESS_ALLOWED_ACE, ACCESS_ALLOWED_OBJECT_ACE, ACE_HEADER, AclSizeInformation,
    DACL_SECURITY_INFORMATION, INHERIT_ONLY_ACE, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    PSID, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
};
use windows_sys::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, ACCESS_ALLOWED_CALLBACK_ACE_TYPE,
    ACCESS_ALLOWED_CALLBACK_OBJECT_ACE_TYPE, ACCESS_ALLOWED_OBJECT_ACE_TYPE,
};

use super::paths;
use super::sys::{error_text, wide};

/// Каталог, доступный на запись только администраторам.
const TRUSTED_INSTALLER_SID: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

/// Права, которые позволяют заменить или подменить исполняемый код.
///
/// `FILE_GENERIC_WRITE` здесь не годится: в нём есть `READ_CONTROL` и
/// `SYNCHRONIZE`, поэтому пересечение с правом только на чтение дало бы
/// ложное срабатывание.
const WRITE_MASK: u32 = 0x0000_0002 // FILE_WRITE_DATA
    | 0x0000_0004 // FILE_APPEND_DATA
    | 0x0000_0010 // FILE_WRITE_EA
    | 0x0000_0040 // FILE_DELETE_CHILD (0x20 — это FILE_EXECUTE/FILE_TRAVERSE)
    | 0x0000_0100 // FILE_WRITE_ATTRIBUTES
    | 0x0001_0000 // DELETE
    | 0x0004_0000 // WRITE_DAC
    | 0x0008_0000 // WRITE_OWNER
    | 0x4000_0000 // GENERIC_WRITE
    | 0x1000_0000; // GENERIC_ALL

/// Для родительских каталогов важны не создание файлов, а возможность
/// удалить/переименовать сам каталог или переписать его DACL. Иначе
/// защищённую папку можно заменить через родителя.
const PARENT_MASK: u32 = 0x0000_0040 // FILE_DELETE_CHILD
    | 0x0001_0000 // DELETE
    | 0x0004_0000 // WRITE_DAC
    | 0x0008_0000 // WRITE_OWNER
    | 0x4000_0000 // GENERIC_WRITE
    | 0x1000_0000; // GENERIC_ALL

const DRIVE_FIXED: u32 = 3;

/// Понятная подсказка для интерфейса и журнала.
pub const HINT: &str = "Служба и автозапуск запускают код с повышенными правами. \
Перенесите папку в C:\\Program Files (или другой каталог, доступный на запись \
только администраторам) либо ограничьте права командой icacls.";

/// Проверить только расположение каталога: локальный фиксированный диск, не
/// `%TEMP%`, не UNC и без reparse point. ACL здесь не проверяется.
pub fn check_zapret_location(root: &Path) -> Result<(), String> {
    let root = absolute(root)?;
    if is_unc(&root) {
        return Err(format!(
            "Папка {} — сетевой путь. Запуск с повышенными правами с сетевого \
             ресурса запрещён. {}",
            display(&root),
            HINT
        ));
    }
    match drive_kind(&root) {
        Some(DRIVE_FIXED) => {}
        Some(kind) => {
            return Err(format!(
                "Папка {} находится не на фиксированном локальном диске (тип {}). {}",
                display(&root),
                kind,
                HINT
            ));
        }
        None => {
            return Err(format!(
                "Не удалось определить локальный диск для {}. {}",
                display(&root),
                HINT
            ));
        }
    }
    if paths::is_temp_path(&root) {
        return Err(format!(
            "Папка {} находится во временном каталоге. Запуск и установку службы \
             из неё выполнять нельзя. {}",
            display(&root),
            HINT
        ));
    }
    reject_reparse(&root, "папка zapret")?;
    Ok(())
}

/// Проверить каталог zapret целиком: корень, `bin`, `lists` и файлы в `bin`.
pub fn check_zapret_root(root: &Path) -> Result<(), String> {
    let root = absolute(root)?;
    check_zapret_location(&root)?;
    check_one(&root, "папка zapret")?;
    check_parent_chain(&root, "родительская папка zapret")?;
    for (name, label) in [("bin", "папка bin"), ("lists", "папка lists")] {
        let path = root.join(name);
        if path.exists() {
            check_one(&path, label)?;
        }
    }
    let bin = root.join("bin");
    if bin.is_dir() {
        check_tree(&bin, "компонент zapret")?;
    }
    Ok(())
}

fn check_tree(dir: &Path, what: &str) -> Result<(), String> {
    check_one(dir, what)?;
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("Не удалось прочитать {}: {}", display(dir), e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            check_tree(&path, what)?;
        } else if path.is_file() {
            check_one(&path, what)?;
        }
    }
    Ok(())
}

/// Проверить сам менеджер перед созданием задачи автозапуска.
pub fn check_manager_exe() -> Result<(), String> {
    let exe = paths::exe_path();
    let Some(dir) = exe.parent() else {
        return Err("Не удалось определить папку программы.".to_string());
    };
    check_one(&exe, "файл программы")?;
    if paths::is_temp_path(&exe) {
        return Err(format!(
            "Файл программы {} находится во временном каталоге. Автозапуск \
             с повышенными правами из него запрещён. {}",
            display(&exe),
            HINT
        ));
    }
    check_one(dir, "папка программы")?;
    check_parent_chain(dir, "родительская папка программы")?;
    // manager.ini задаёт Root и TgExe. Если его может править обычный
    // пользователь, автозапуск с повышенными правами небезопасен даже при
    // защищённом exe.
    let data = paths::data_dir();
    check_one(&data, "папка данных")?;
    let config = paths::config_path();
    if config.exists() {
        check_one(&config, "manager.ini")?;
    }
    Ok(())
}

/// Короткая проверка для мест, где нужен только факт.
pub fn manager_is_safe() -> bool {
    check_manager_exe().is_ok()
}

/// Каталог для распаковки и проверки обновлений.
///
/// Для процесса с правами администратора это `%ProgramFiles%\ZapretManager\
/// staging` — обычный пользователь туда писать не может, поэтому подменить
/// скачанный файл между проверкой и установкой нельзя. Без прав
/// администратора эскалации нет, и можно обойтись `%TEMP%`.
pub fn staging_root() -> Result<PathBuf, String> {
    if !super::sys::is_admin() {
        let dir = paths::temp_dir().join("updates");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        return Ok(dir);
    }
    let base = std::env::var("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files"))
        .join("ZapretManager")
        .join("staging");
    std::fs::create_dir_all(&base)
        .map_err(|e| format!("Не удалось создать {}: {}", display(&base), e))?;
    check_one(&base, "каталог обновлений")?;
    check_parent_chain(&base, "родительская папка обновлений")?;
    Ok(base)
}

/// Создать уникальный рабочий каталог обновления внутри защищённого staging.
pub fn staging_run_dir(tag: &str) -> Result<PathBuf, String> {
    let root = staging_root()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = root.join(format!("{}-{}-{}", tag, std::process::id(), stamp));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn display(path: &Path) -> String {
    let text = path.to_string_lossy().to_string();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

fn is_unc(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.starts_with(r"\\?\UNC\") || (text.starts_with(r"\\") && !text.starts_with(r"\\?\"))
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    Ok(cwd.join(path))
}

fn drive_kind(path: &Path) -> Option<u32> {
    let text = path.to_string_lossy();
    let normalized = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let bytes = normalized.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' {
        return None;
    }
    let root = format!("{}:\\", &normalized[..1]);
    Some(unsafe { GetDriveTypeW(wide(&root).as_ptr()) })
}

/// Проверить владельца, DACL, тип диска и отсутствие reparse point.
fn check_one(path: &Path, what: &str) -> Result<(), String> {
    check_one_with_mask(path, what, WRITE_MASK)
}

fn check_one_with_mask(path: &Path, what: &str, limit: u32) -> Result<(), String> {
    let original = absolute(path)?;
    if is_unc(&original) {
        return Err(format!(
            "{} {} — сетевой путь. Запуск с повышенными правами с сетевого \
             ресурса запрещён. {}",
            what,
            display(path),
            HINT
        ));
    }
    match drive_kind(&original) {
        Some(DRIVE_FIXED) => {}
        Some(kind) => {
            return Err(format!(
                "{} {} находится не на фиксированном локальном диске (тип {}). {}",
                what,
                display(&original),
                kind,
                HINT
            ));
        }
        None => {
            return Err(format!(
                "{} {}: не удалось определить локальный диск. {}",
                what,
                display(&original),
                HINT
            ));
        }
    }
    reject_reparse(&original, what)?;
    let canonical = original
        .canonicalize()
        .map_err(|e| format!("{} {} недоступна: {}", what, display(path), e))?;
    reject_network_or_removable(&canonical, what)?;

    let name = wide(&canonical.to_string_lossy());
    let mut owner: PSID = std::ptr::null_mut();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let result: WIN32_ERROR = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if result != 0 {
        return Err(format!(
            "Не удалось прочитать права {} {}: {}",
            what,
            display(&canonical),
            error_text(result)
        ));
    }
    // Всё, что ниже, должно освободить security descriptor.
    let outcome = (|| {
        if owner.is_null() || !is_trusted_sid(owner) {
            return Err(format!(
                "{} {} принадлежит не администраторам ({}). {}",
                what,
                display(&canonical),
                sid_name(owner),
                HINT
            ));
        }
        if dacl.is_null() {
            return Err(format!(
                "{} {} не имеет DACL — писать может любой пользователь. {}",
                what,
                display(&canonical),
                HINT
            ));
        }
        unsafe {
            let mut info: ACL_SIZE_INFORMATION = std::mem::zeroed();
            if GetAclInformation(
                dacl,
                &mut info as *mut _ as *mut core::ffi::c_void,
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            ) == 0
            {
                return Err(format!(
                    "Не удалось разобрать DACL {}: {}",
                    display(&canonical),
                    error_text(GetLastError())
                ));
            }
            for index in 0..info.AceCount {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(dacl, index, &mut ace) == 0 || ace.is_null() {
                    continue;
                }
                let header = ace as *const ACE_HEADER;
                if (*header).AceFlags & (INHERIT_ONLY_ACE as u8) != 0 {
                    continue;
                }
                let ace_type = u32::from((*header).AceType);
                let (mask, sid) = match ace_type {
                    ACCESS_ALLOWED_ACE_TYPE => {
                        let allowed = ace as *const ACCESS_ALLOWED_ACE;
                        (
                            (*allowed).Mask,
                            &(*allowed).SidStart as *const u32 as PSID,
                        )
                    }
                    ACCESS_ALLOWED_OBJECT_ACE_TYPE => {
                        let allowed = ace as *const ACCESS_ALLOWED_OBJECT_ACE;
                        (
                            (*allowed).Mask,
                            &(*allowed).SidStart as *const u32 as PSID,
                        )
                    }
                    // Условные ACE нельзя оценить без разбора условия:
                    // если они дают запись, считаем каталог небезопасным.
                    ACCESS_ALLOWED_CALLBACK_ACE_TYPE
                    | ACCESS_ALLOWED_CALLBACK_OBJECT_ACE_TYPE => {
                        return Err(format!(
                            "{} {}: условное правило доступа может разрешать запись. {}",
                            what,
                            display(&canonical),
                            HINT
                        ));
                    }
                    _ => continue,
                };
                if mask & limit == 0 || is_trusted_sid(sid) {
                    continue;
                }
                return Err(format!(
                    "{} {} доступна на запись не только администраторам ({}: 0x{:08X}). {}",
                    what,
                    display(&canonical),
                    sid_name(sid),
                    mask & limit,
                    HINT
                ));
            }
        }
        Ok(())
    })();
    unsafe {
        LocalFree(sd as HLOCAL);
    }
    outcome
}

/// Проверить родителей: пользователь не должен иметь возможности удалить или
/// переименовать каталог через родительскую папку.
fn check_parent_chain(path: &Path, what: &str) -> Result<(), String> {
    let mut current = path.parent();
    while let Some(parent) = current {
        if parent.as_os_str().is_empty() {
            break;
        }
        check_one_with_mask(parent, what, PARENT_MASK)?;
        current = parent.parent();
    }
    Ok(())
}

fn reject_network_or_removable(path: &Path, what: &str) -> Result<(), String> {    let text = path.to_string_lossy();
    if text.starts_with(r"\\?\UNC\") || (text.starts_with(r"\\") && !text.starts_with(r"\\?\")) {
        return Err(format!(
            "{} {} — сетевой путь. Запуск с повышенными правами с сетевого \
             ресурса запрещён. {}",
            what,
            display(path),
            HINT
        ));
    }
    match drive_kind(path) {
        Some(DRIVE_FIXED) => Ok(()),
        Some(kind) => Err(format!(
            "{} {} находится не на фиксированном локальном диске (тип {}). {}",
            what,
            display(path),
            kind,
            HINT
        )),
        None => Err(format!(
            "{} {}: не удалось определить локальный диск. {}",
            what,
            display(path),
            HINT
        )),
    }
}

fn reject_reparse(path: &Path, what: &str) -> Result<(), String> {
    let mut current = Some(path);
    while let Some(item) = current {
        let item_w = wide(&item.to_string_lossy());
        let attrs = unsafe { GetFileAttributesW(item_w.as_ptr()) };
        if attrs == u32::MAX {
            return Err(format!(
                "{} {} не существует или недоступна.",
                what,
                display(path)
            ));
        }
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(format!(
                "{} {} содержит reparse point (символическую ссылку или junction) — \
                 такую цепочку нельзя использовать для запуска с повышенными правами. {}",
                what,
                display(path),
                HINT
            ));
        }
        current = item.parent();
    }
    Ok(())
}

fn is_trusted_sid(sid: PSID) -> bool {
    if sid.is_null() {
        return false;
    }
    unsafe {
        IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
            || IsWellKnownSid(sid, WinLocalSystemSid) != 0
            || sid_to_string(sid)
                .map(|s| s.eq_ignore_ascii_case(TRUSTED_INSTALLER_SID))
                .unwrap_or(false)
    }
}

fn sid_to_string(sid: PSID) -> Option<String> {
    if sid.is_null() {
        return None;
    }
    unsafe {
        let mut raw: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut raw) == 0 || raw.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *raw.add(len) != 0 {
            len += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
        LocalFree(raw as HLOCAL);
        Some(text)
    }
}

fn sid_name(sid: PSID) -> String {
    if sid.is_null() {
        return "неизвестный SID".to_string();
    }
    unsafe {
        let mut name = vec![0u16; 256];
        let mut domain = vec![0u16; 256];
        let mut name_len = name.len() as u32;
        let mut domain_len = domain.len() as u32;
        let mut use_: i32 = 0;
        if LookupAccountSidW(
            std::ptr::null(),
            sid,
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut use_,
        ) != 0
        {
            let name = super::sys::from_wide(&name);
            let domain = super::sys::from_wide(&domain);
            if domain.is_empty() {
                return name;
            }
            return format!("{}\\{}", domain, name);
        }
        sid_to_string(sid).unwrap_or_else(|| "неизвестный SID".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_zapret_root_is_rejected() {
        let root = std::env::temp_dir().join(format!("zm-secure-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::create_dir_all(root.join("lists")).unwrap();
        std::fs::write(root.join("service.bat"), "set LOCAL_VERSION=1.0").unwrap();
        std::fs::write(root.join("bin").join("winws.exe"), b"MZ").unwrap();

        let err = check_zapret_root(&root).expect_err("временная папка не должна считаться безопасной");
        assert!(
            err.contains("временн") || err.contains("запись"),
            "неожиданная ошибка: {}",
            err
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trusted_sid_is_only_admin_system_or_trusted_installer() {
        assert!(!is_trusted_sid(std::ptr::null_mut()));
    }
}
