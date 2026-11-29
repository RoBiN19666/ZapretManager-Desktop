//! Проверка Authenticode-подписи PE-файла через `WinVerifyTrust`.
//!
//! Нужна самообновлению: перед заменой exe важно убедиться, что скачанный
//! файл либо подписан доверенным сертификатом, либо хотя бы совпал по
//! контрольной сумме с тем, что опубликован в релизе. Проверка идёт без
//! обращения к сети (`WTD_CACHE_ONLY_URL_RETRIEVAL`), чтобы не зависать на
//! недоступных CRL/OCSP.

use std::path::Path;

#[cfg(windows)]
use windows_sys::Win32::Security::Cryptography::{
    CertCloseStore, CertFindCertificateInStore, CertFreeCertificateContext,
    CertGetCertificateContextProperty, CryptMsgClose, CryptMsgGetParam, CryptQueryObject,
    CERT_CONTEXT, CERT_FIND_SUBJECT_CERT, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
    CERT_QUERY_FORMAT_FLAG_BINARY, CERT_QUERY_OBJECT_FILE, CERT_SHA256_HASH_PROP_ID,
    CMSG_SIGNER_CERT_INFO_PARAM, HCERTSTORE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureState {
    /// Подписи нет (обычный случай для неподписанной сборки).
    Unsigned,
    /// Подпись есть и цепочка сертификатов доверенная.
    Valid,
    /// Подпись есть, но недействительна: код возврата `WinVerifyTrust`.
    Invalid(i32),
}

impl SignatureState {
    pub fn is_valid(self) -> bool {
        matches!(self, SignatureState::Valid)
    }

    pub fn text(self) -> String {
        match self {
            SignatureState::Unsigned => "без подписи".to_string(),
            SignatureState::Valid => "подпись действительна".to_string(),
            SignatureState::Invalid(code) => {
                format!("подпись недействительна (0x{:08X})", code as u32)
            }
        }
    }
}

// HRESULT-ы, которые означают именно «подписи нет», а не «подпись плохая».
const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B_0001u32 as i32;
const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B_0003u32 as i32;
const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100u32 as i32;

#[cfg(windows)]
pub fn check(path: &Path) -> SignatureState {
    map_hr(verify_raw(path))
}

/// Код возврата `WinVerifyTrust`. Отдельно от `check`, чтобы отображение
/// HRESULT-ов можно было протестировать без Windows.
#[cfg(windows)]
fn verify_raw(path: &Path) -> i32 {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Security::WinTrust::{
        WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO,
        WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_WHOLECHAIN, WTD_STATEACTION_CLOSE,
        WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    };

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: структуры Win32 заполняются целиком (нулевая инициализация
    // соответствует «не используется»), указатель на путь живёт до конца
    // вызова, `cbStruct` выставлен по фактическому размеру.
    unsafe {
        let mut file_info: WINTRUST_FILE_INFO = std::mem::zeroed();
        file_info.cbStruct = std::mem::size_of::<WINTRUST_FILE_INFO>() as u32;
        file_info.pcwszFilePath = wide.as_ptr();

        let mut data: WINTRUST_DATA = std::mem::zeroed();
        data.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
        data.dwUIChoice = WTD_UI_NONE;
        // Отзыв проверяем по всей цепочке. `WTD_CACHE_ONLY_URL_RETRIEVAL` ниже
        // оставляет проверку офлайновой: используются только уже закэшированные
        // CRL/OCSP, без зависания на недоступных серверах.
        data.fdwRevocationChecks = WTD_REVOKE_WHOLECHAIN;
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut file_info;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;

        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let hwnd: _ = std::mem::zeroed();
        let status = WinVerifyTrust(
            hwnd,
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut c_void,
        );

        // Освобождаем состояние, иначе WinTrust держит дескриптор файла.
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(
            hwnd,
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut c_void,
        );

        status
    }
}

/// Проверить подпись и закрепить издателя по SHA-256 сертификата.
///
/// `WinVerifyTrust` отвечает только на вопрос «подпись доверенная», но не
/// «кем подписано»: подойдёт любой сертификат публичного УЦ. Для
/// самообновления этого мало — закрепляем конкретный сертификат.
pub fn check_pinned(path: &Path, expected_sha256: &str) -> Result<(), String> {
    let state = check(path);
    if !state.is_valid() {
        return Err(format!("подпись файла: {}", state.text()));
    }
    let actual = signer_sha256(path)?;
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        return Err(format!(
            "файл подписан другим сертификатом (ожидали {}…, получили {}…) — обновление отменено",
            &expected_sha256[..12.min(expected_sha256.len())],
            &actual[..12.min(actual.len())]
        ));
    }
    Ok(())
}

/// SHA-256 сертификата, которым подписан PE-файл.
#[cfg(windows)]
pub fn signer_sha256(path: &Path) -> Result<String, String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    let file_w: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut encoding: u32 = 0;
    let mut content: u32 = 0;
    let mut format: u32 = 0;
    let mut store: HCERTSTORE = std::ptr::null_mut();
    let mut msg: *mut c_void = std::ptr::null_mut();
    let found = unsafe {
        CryptQueryObject(
            CERT_QUERY_OBJECT_FILE,
            file_w.as_ptr() as *const c_void,
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
            CERT_QUERY_FORMAT_FLAG_BINARY,
            0,
            &mut encoding,
            &mut content,
            &mut format,
            &mut store,
            &mut msg,
            std::ptr::null_mut(),
        )
    };
    if found == 0 {
        return Err(format!(
            "не удалось прочитать подпись ({}). Возможно, файл не подписан",
            std::io::Error::last_os_error()
        ));
    }

    let mut cert: *mut CERT_CONTEXT = std::ptr::null_mut();
    let result = (|| {
        if msg.is_null() {
            return Err("в файле нет встроенной Authenticode-подписи".to_string());
        }
        let mut size: u32 = 0;
        if unsafe {
            CryptMsgGetParam(
                msg,
                CMSG_SIGNER_CERT_INFO_PARAM,
                0,
                std::ptr::null_mut(),
                &mut size,
            )
        } == 0
            || size == 0
        {
            return Err("не удалось получить сертификат подписанта".to_string());
        }
        // `CERT_INFO` содержит указатели и требует выравнивания, поэтому
        // выделяем буфер в u64, а не в u8.
        let mut buf = vec![0u64; (size as usize + 7) / 8];
        if unsafe {
            CryptMsgGetParam(
                msg,
                CMSG_SIGNER_CERT_INFO_PARAM,
                0,
                buf.as_mut_ptr() as *mut c_void,
                &mut size,
            )
        } == 0
        {
            return Err("не удалось разобрать сертификат подписанта".to_string());
        }
        cert = unsafe {
            CertFindCertificateInStore(
                store,
                encoding,
                0,
                CERT_FIND_SUBJECT_CERT,
                buf.as_ptr() as *const c_void,
                std::ptr::null(),
            )
        };
        if cert.is_null() {
            return Err("сертификат подписанта не найден в хранилище подписи".to_string());
        }
        let mut hash_len: u32 = 0;
        if unsafe {
            CertGetCertificateContextProperty(
                cert,
                CERT_SHA256_HASH_PROP_ID,
                std::ptr::null_mut(),
                &mut hash_len,
            )
        } == 0
            || hash_len == 0
            || hash_len > 64
        {
            return Err("не удалось получить SHA-256 сертификата подписанта".to_string());
        }
        let mut hash = vec![0u8; hash_len as usize];
        if unsafe {
            CertGetCertificateContextProperty(
                cert,
                CERT_SHA256_HASH_PROP_ID,
                hash.as_mut_ptr() as *mut c_void,
                &mut hash_len,
            )
        } == 0
        {
            return Err("не удалось прочитать SHA-256 сертификата подписанта".to_string());
        }
        Ok(crate::util::hex_lower(&hash))
    })();

    unsafe {
        if !cert.is_null() {
            CertFreeCertificateContext(cert);
        }
        if !msg.is_null() {
            CryptMsgClose(msg);
        }
        if !store.is_null() {
            CertCloseStore(store, 0);
        }
    }
    result
}

#[cfg(not(windows))]
pub fn signer_sha256(_path: &Path) -> Result<String, String> {
    Err("проверка подписи доступна только в Windows".to_string())
}

fn map_hr(status: i32) -> SignatureState {
    match status {
        0 => SignatureState::Valid,
        TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN => {
            SignatureState::Unsigned
        }
        other => SignatureState::Invalid(other),
    }
}

#[cfg(not(windows))]
pub fn check(_path: &Path) -> SignatureState {
    SignatureState::Unsigned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hresult_mapping() {
        assert_eq!(map_hr(0), SignatureState::Valid);
        assert_eq!(map_hr(0x800B_0100u32 as i32), SignatureState::Unsigned);
        assert_eq!(map_hr(0x800B_0003u32 as i32), SignatureState::Unsigned);
        assert_eq!(map_hr(0x800B_0001u32 as i32), SignatureState::Unsigned);
        // TRUST_E_BAD_DIGEST — файл подписан, но содержимое изменено.
        assert!(matches!(
            map_hr(0x8009_6010u32 as i32),
            SignatureState::Invalid(_)
        ));
    }

    #[test]
    fn missing_file_is_not_valid() {
        let state = check(Path::new(r"C:\Windows\System32\__no_such_file__.exe"));
        assert!(!state.is_valid());
    }

    /// Неподписанный exe (тестовый бинарник cargo) не должен считаться
    /// подписанным и не должен ронять проверку.
    #[cfg(windows)]
    #[test]
    fn unsigned_build_is_unsigned() {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        assert_eq!(check(&exe), SignatureState::Unsigned);
    }
}
