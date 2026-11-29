//! TG WS Proxy: обнаружение, запуск/остановка, установка обновлений, ссылка tg://.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::config::Ini;
use super::http;
use super::log;
use super::process;
use super::sys;
use super::textfile;
use super::tgsource;

#[derive(Debug, Clone, Default)]
pub struct TgState {
    pub installed: bool,
    pub dir: PathBuf,
    pub exe: Option<PathBuf>,
    pub version: String,
    pub running: bool,
    pub pid: u32,
    pub started_unix: Option<u64>,
    pub host: String,
    pub port: u16,
    pub secret: String,
    pub config_error: String,
    pub port_listening: bool,
    pub instance_count: usize,
    pub startup_folder_exe: Option<PathBuf>,
    /// Выбран тихий режим (исходники вместо exe с иконкой в трее).
    pub quiet: bool,
    /// Тихий режим подготовлен (исходники + портативный Python).
    pub quiet_prepared: bool,
    /// Тихий режим реально запущен (процесс pythonw с tg_ws_proxy.py).
    pub quiet_running: bool,
}

impl TgState {
    pub fn link(&self) -> String {
        if self.secret.is_empty() {
            return String::new();
        }
        // В тихом режиме Python генерирует 32 hex-символа, а Telegram ждёт
        // MTProto-секрет с префиксом `dd` (как в логе tg_ws_proxy.py).
        let secret = if self.secret.len() == 32
            && self.secret.chars().all(|c| c.is_ascii_hexdigit())
        {
            format!("dd{}", self.secret)
        } else {
            self.secret.clone()
        };
        // Секрет может содержать `+`, `/`, `=`; без кодирования Telegram
        // откроет ссылку с обрезанным секретом.
        format!(
            "tg://proxy?server={}&port={}&secret={}",
            encode_component(&self.host),
            self.port,
            encode_component(&secret)
        )
    }

    pub fn status_text(&self) -> String {
        if !self.installed {
            "не установлен".to_string()
        } else if self.running && self.port_listening {
            "работает".to_string()
        } else if self.running {
            "запускается".to_string()
        } else {
            "остановлен".to_string()
        }
    }
}

/// Процентное кодирование компонента URL (RFC 3986, unreserved).
fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

pub fn default_dir() -> PathBuf {
    // Всё в одном каталоге: C:\Program Files\ZapretManager\TgWsProxy.
    // Без прав администратора остаётся прежний пользовательский путь.
    if sys::is_admin() {
        let program_files =
            std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
        return Path::new(&program_files)
            .join("ZapretManager")
            .join("TgWsProxy");
    }
    legacy_dir()
}

/// Прежний пользовательский путь; нужен для совместимости со старыми
/// установками и тихим режимом.
fn legacy_dir() -> PathBuf {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    Path::new(&local)
        .join("ZapretManager")
        .join("components")
        .join("tgwsproxy")
}

pub fn proxy_config_path() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    Path::new(&appdata).join("TgWsProxy").join("config.json")
}

/// Конфиг менеджера рядом с TG WS Proxy — в общем каталоге ZapretManager.
/// Официальный exe по-прежнему может пользоваться `%APPDATA%\TgWsProxy`.
pub fn manager_config_path(ini: &Ini) -> PathBuf {
    dir_or_default(ini).join("config.json")
}

fn valid_secret(secret: &str) -> bool {
    secret.len() == 32 && secret.chars().all(|c| c.is_ascii_hexdigit())
}

fn generate_secret() -> String {
    let mut bytes = [0u8; 16];
    let status = unsafe {
        windows_sys::Win32::Security::Cryptography::BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            0x0000_0002, // BCRYPT_USE_SYSTEM_PREFERRED_RNG
        )
    };
    if status != 0 {
        // Крайний случай: BCrypt недоступен. Секрет всё равно должен быть
        // устойчивым и не повторяться между запусками.
        log::warn("BCryptGenRandom недоступен — секрет TG WS Proxy собран из времени и PID.");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut seed = format!("{}-{}", now, std::process::id()).into_bytes();
        seed.resize(16, 0);
        bytes.copy_from_slice(&seed[..16]);
    }
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Создать/сохранить секрет для тихого режима и вернуть его.
///
/// Python-исходники не пишут `config.json` сами (в отличие от exe), поэтому
/// менеджер генерирует секрет, передаёт его через `--secret` и сохраняет в
/// конфиг рядом с TG WS Proxy — иначе ссылка `tg://` не появляется.
pub fn ensure_secret(ini: &Ini, port: u16) -> Result<String, String> {
    let path = manager_config_path(ini);
    let (_, _, current, _) = read_config_file(&path);
    if valid_secret(&current) {
        return Ok(current);
    }
    let (_, _, legacy, _) = read_config_file(&proxy_config_path());
    let legacy_valid = valid_secret(&legacy);
    let secret = if legacy_valid {
        legacy
    } else {
        generate_secret()
    };
    if let Err(error) = write_config(&path, port, &secret) {
        if legacy_valid {
            log::warn(format!(
                "Не удалось сохранить секрет рядом с TG WS Proxy ({}), использую старый config.json.",
                error
            ));
            return Ok(secret);
        }
        return Err(error);
    }
    log::ok(format!(
        "Секрет TG WS Proxy сохранён: {}",
        path.to_string_lossy()
    ));
    Ok(secret)
}

fn write_config(path: &Path, port: u16, secret: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut value = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if !value.is_object() {
        value = serde_json::json!({});
    }
    value["host"] = serde_json::json!("127.0.0.1");
    value["port"] = serde_json::json!(port);
    value["secret"] = serde_json::json!(secret);
    let bytes = serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| {
        format!(
            "не удалось сохранить секрет в {}: {}",
            path.to_string_lossy(),
            e
        )
    })
}

/// Режим запуска: "exe" (официальный файл с треем) или "quiet" (исходники без трея).
pub fn run_mode(ini: &Ini) -> String {
    // Если тихий режим уже подготовлен, а ключ потерялся (например, старый
    // менеджер перезаписал manager.ini), считаем выбранным тихий режим.
    let default = if tgsource::is_prepared() {
        "quiet"
    } else {
        "exe"
    };
    if ini
        .get("TgRunMode", default)
        .trim()
        .eq_ignore_ascii_case("quiet")
    {
        "quiet".to_string()
    } else {
        "exe".to_string()
    }
}

pub fn set_run_mode(ini: &mut Ini, quiet: bool) {
    ini.set("TgRunMode", if quiet { "quiet" } else { "exe" });
    let _ = ini.save();
}

pub fn proxy_log_path() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    Path::new(&appdata).join("TgWsProxy").join("proxy.log")
}

pub fn startup_folder() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    Path::new(&appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Startup")
}

fn asset_name() -> &'static str {
    let arch = std::env::var("PROCESSOR_ARCHITECTURE").unwrap_or_default();
    if arch.to_uppercase().contains("ARM64") {
        "TgWsProxy_windows_arm64.exe"
    } else {
        "TgWsProxy_windows.exe"
    }
}

fn proxy_processes() -> Vec<sys::ProcInfo> {
    sys::list_processes()
        .into_iter()
        .filter(|p| p.name.to_lowercase().starts_with("tgwsproxy"))
        .collect()
}

/// Слушает ли порт на 127.0.0.1.
pub fn is_port_listening(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(400),
    )
    .is_ok()
}

fn read_version_file(dir: &Path) -> String {
    textfile::read(&dir.join("version.txt")).trim().to_string()
}

fn read_config_file(path: &Path) -> (String, u16, String, String) {
    let mut host = "127.0.0.1".to_string();
    let mut port = 1443u16;
    let mut secret = String::new();
    let mut error = String::new();
    if !path.is_file() {
        return (
            host,
            port,
            secret,
            format!(
                "файл конфигурации ещё не создан: {}",
                path.to_string_lossy()
            ),
        );
    }
    match std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|e| e.to_string()))
    {
        Ok(value) => {
            if let Some(h) = value.get("host").and_then(|v| v.as_str()) {
                host = h.to_string();
            }
            if let Some(p) = value.get("port").and_then(|v| v.as_u64()) {
                if p > 0 && p < 65536 {
                    port = p as u16;
                }
            }
            if let Some(s) = value.get("secret").and_then(|v| v.as_str()) {
                secret = s.to_string();
            }
        }
        Err(e) => error = format!("не удалось разобрать config.json: {}", e),
    }
    (host, port, secret, error)
}

/// В тихом режиме приоритет у config.json рядом с TG WS Proxy, в exe-режиме —
/// у старого `%APPDATA%\TgWsProxy`, который пишет официальный exe.
fn read_proxy_config_for(ini: &Ini, quiet: bool) -> (String, u16, String, String) {
    let manager = manager_config_path(ini);
    let legacy = proxy_config_path();
    let path = if quiet {
        if manager.is_file() {
            manager
        } else {
            legacy
        }
    } else if legacy.is_file() {
        legacy
    } else {
        manager
    };
    read_config_file(&path)
}

/// Текущее состояние прокси.
pub fn get_state(ini: &Ini) -> TgState {
    let mut st = TgState {
        host: "127.0.0.1".to_string(),
        port: 1443,
        ..Default::default()
    };
    let quiet = run_mode(ini) == "quiet";
    let (host, port, secret, config_error) = read_proxy_config_for(ini, quiet);
    st.host = host;
    st.port = port;
    st.secret = secret;
    st.config_error = config_error;
    st.quiet = quiet;

    // 1. Путь из настроек.
    let from_ini = ini.get("TgExe", "");
    let mut exe: Option<PathBuf> = None;
    if !from_ini.is_empty() && Path::new(&from_ini).is_file() {
        exe = Some(PathBuf::from(&from_ini));
    }
    // 2. Папка из настроек.
    if exe.is_none() {
        let dir = ini.get("TgDir", "");
        if !dir.is_empty() {
            exe = find_exe_in(Path::new(&dir));
        }
    }
    // 3. Папка по умолчанию.
    if exe.is_none() {
        exe = find_exe_in(&default_dir());
    }
    // 3b. Прежний пользовательский путь (обновление со старой версии).
    if exe.is_none() {
        let legacy = legacy_dir();
        if legacy != default_dir() {
            exe = find_exe_in(&legacy);
        }
    }
    // 4. Запущенный процесс.
    let procs = proxy_processes();
    if exe.is_none() {
        if let Some(p) = procs.iter().find_map(|p| sys::process_exe_path(p.pid)) {
            exe = Some(p);
        }
    }
    // 5. Папка «Автозагрузка».
    if exe.is_none() {
        if let Some(p) = find_exe_in(&startup_folder()) {
            st.startup_folder_exe = Some(p.clone());
            exe = Some(p);
        }
    }

    st.instance_count = procs.len();
    if let Some(path) = exe.clone() {
        st.installed = true;
        st.dir = path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| default_dir());
        st.version = read_version_file(&st.dir);
        if st.version.is_empty() {
            st.version = ini.get("TgVersion", "");
        }
        let exe_path = path.clone();
        if let Some(p) = procs.iter().find(|p| {
            sys::process_exe_path(p.pid)
                .map(|path| {
                    path.to_string_lossy()
                        .eq_ignore_ascii_case(&exe_path.to_string_lossy())
                })
                .unwrap_or(false)
        }) {
            st.running = true;
            st.pid = p.pid;
            st.started_unix = sys::process_start_unix(p.pid);
        }
        st.exe = Some(path);
    } else if !ini.get("TgDir", "").is_empty() {
        st.dir = PathBuf::from(ini.get("TgDir", ""));
    } else {
        st.dir = default_dir();
    }

    // Тихий режим: работаем из исходников, без иконки в трее.
    if quiet {
        st.quiet_prepared = tgsource::is_prepared();
        let quiet_procs = tgsource::find_processes();
        if !quiet_procs.is_empty() {
            st.running = true;
            st.quiet_running = true;
            st.instance_count = quiet_procs.len();
            st.pid = quiet_procs[0].pid;
            st.started_unix = sys::process_start_unix(quiet_procs[0].pid);
        }
        if st.quiet_prepared {
            st.installed = true;
            st.dir = tgsource::root_dir();
            st.exe = Some(tgsource::script_path());
            st.version = tgsource::prepared_version();
        }
    }
    st.port_listening = is_port_listening(st.port);
    st
}

pub(crate) fn find_exe_in(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let name = path.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if name.starts_with("tgwsproxy") && name.ends_with(".exe") {
            candidates.push(path);
        }
    }
    candidates.sort_by_key(|p| {
        if p.file_name()
            .map(|n| n.to_string_lossy().eq_ignore_ascii_case("TgWsProxy_windows.exe"))
            .unwrap_or(false)
        {
            0
        } else {
            1
        }
    });
    candidates.into_iter().next()
}

/// Запустить прокси в выбранном режиме (exe или тихий из исходников).
pub fn start(ini: &Ini) -> (String, bool) {
    let st = get_state(ini);
    if st.quiet {
        if !st.quiet_prepared {
            return (
                "Тихий режим не подготовлен: нажмите «Подготовить» на странице «TG-прокси»."
                    .to_string(),
                false,
            );
        }
        if st.quiet_running {
            if !valid_secret(&st.secret) {
                // Старая тихая копия запущена без config.json: её секрет
                // неизвестен. Останавливаем и запускаем с сохранённым секретом,
                // иначе ссылка Telegram будет неверной.
                let _ = tgsource::stop();
                std::thread::sleep(Duration::from_millis(600));
                if !tgsource::find_processes().is_empty() {
                    return (
                        "Не удалось остановить старый тихий TG WS Proxy — перезапустите его вручную."
                            .to_string(),
                        false,
                    );
                }
            } else {
                return (
                    format!("TG WS Proxy уже запущен без трея (PID {}).", st.pid),
                    true,
                );
            }
        }
        if st.running {
            return (
                "Тихий режим включён, но сейчас работает TgWsProxy_windows.exe. Остановите его или нажмите «Перезапустить»."
                    .to_string(),
                false,
            );
        }
        let secret = match ensure_secret(ini, st.port) {
            Ok(secret) => secret,
            Err(e) => return (format!("Не удалось создать секрет TG WS Proxy: {}", e), false),
        };
        return match tgsource::start(st.port, &secret) {
            Ok((_pid, message)) => {
                // Даём прокси время открыть порт.
                let deadline = Instant::now() + Duration::from_secs(6);
                while Instant::now() < deadline {
                    if is_port_listening(st.port) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(300));
                }
                (
                    format!(
                        "{} Подключение в Telegram — кнопкой «Открыть в Telegram».",
                        message
                    ),
                    true,
                )
            }
            Err(error) => (error, false),
        };
    }
    if !st.installed {
        return (
            "TG WS Proxy не установлен. Установите его на странице «TG-прокси».".to_string(),
            false,
        );
    }
    if st.running {
        return (format!("TG WS Proxy уже запущен (PID {}).", st.pid), true);
    }
    let Some(exe) = &st.exe else {
        return ("Не удалось определить папку TG WS Proxy.".to_string(), false);
    };
    // `TgExe` берётся из manager.ini, а ini может править непривилегированный
    // процесс: запуск из %TEMP% от администратора запрещаем.
    if super::paths::is_temp_path(exe) {
        return (
            format!(
                "TgWsProxy лежит во временной папке ({}). Запуск от имени администратора запрещён.",
                exe.to_string_lossy()
            ),
            false,
        );
    }
    match process::spawn_hidden(&exe.to_string_lossy(), &[], Some(&st.dir)) {
        Ok(_) => {
            let deadline = Instant::now() + Duration::from_secs(7);
            while Instant::now() < deadline {
                if !proxy_processes().is_empty() {
                    return (
                        format!(
                            "TG WS Proxy запущен: {}:{}. Подключение в Telegram — кнопкой «Открыть в Telegram».",
                            st.host, st.port
                        ),
                        true,
                    );
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            (
                "Файл запущен, но процесс TgWsProxy не найден. Проверьте журнал приложения и антивирус."
                    .to_string(),
                false,
            )
        }
        Err(e) => (
            format!("Не удалось запустить TG WS Proxy: {}", e),
            false,
        ),
    }
}

/// Создать секрет и ссылку вручную (кнопка на странице «TG-прокси»).
/// Для тихого режима перезапускает прокси, чтобы применить сохранённый секрет.
pub fn create_link(ini: &Ini) -> (String, bool) {
    let st = get_state(ini);
    if st.quiet {
        if !st.quiet_prepared {
            return (
                "Тихий режим не подготовлен: нажмите «Подготовить».".to_string(),
                false,
            );
        }
        if st.quiet_running {
            let _ = tgsource::stop();
            std::thread::sleep(Duration::from_millis(600));
        }
        return start(ini);
    }
    if !st.installed {
        return (
            "TG WS Proxy не установлен. Установите его на странице «TG-прокси».".to_string(),
            false,
        );
    }
    if st.running {
        let _ = stop(&st.dir);
        std::thread::sleep(Duration::from_millis(600));
    }
    start(ini)
}

/// Остановить только копии из указанной папки (и тихий режим, если запущен).
pub fn stop(dir: &Path) -> String {
    let quiet_stopped = tgsource::stop();
    let mut killed = 0;
    for p in proxy_processes() {
        let Some(exe) = sys::process_exe_path(p.pid) else {
            continue;
        };
        let same = exe
            .parent()
            .map(|d| d.to_string_lossy().eq_ignore_ascii_case(&dir.to_string_lossy()))
            .unwrap_or(false);
        if same && sys::kill_process(p.pid) {
            killed += 1;
        }
    }
    if killed > 0 {
        std::thread::sleep(Duration::from_millis(400));
        format!("TG WS Proxy остановлен (процессов: {}).", killed)
    } else if quiet_stopped > 0 {
        "TG WS Proxy (тихий режим) остановлен.".to_string()
    } else {
        "TG WS Proxy уже остановлен.".to_string()
    }
}

/// Остановить все экземпляры (нужно при смене режима exe ↔ тихий).
pub fn stop_all() -> String {
    let quiet_stopped = tgsource::stop();
    let mut killed = 0usize;
    for p in proxy_processes() {
        if sys::kill_process(p.pid) {
            killed += 1;
        }
    }
    if killed > 0 {
        std::thread::sleep(Duration::from_millis(400));
        format!("TG WS Proxy остановлен (процессов: {}).", killed)
    } else if quiet_stopped > 0 {
        "TG WS Proxy (тихий режим) остановлен.".to_string()
    } else {
        "TG WS Proxy уже остановлен.".to_string()
    }
}

/// Последняя версия TG WS Proxy из GitHub.
pub fn check_latest() -> Result<(String, String), String> {
    let release = super::update::get_latest_release("Flowseal/tg-ws-proxy")?;
    let url = release
        .download_url_for(asset_name())
        .unwrap_or_else(|| {
            format!(
                "https://github.com/Flowseal/tg-ws-proxy/releases/download/{}/{}",
                release.tag,
                asset_name()
            )
        });
    Ok((release.tag, url))
}

/// Скачать и установить прокси.
pub fn install(
    tag: &str,
    dir: &Path,
    ini: &mut Ini,
    mut progress: impl FnMut(u32, &str),
) -> Result<String, String> {
    if tag.is_empty()
        || !tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(format!("Некорректный тег версии: {}", tag));
    }
    let url = format!(
        "https://github.com/Flowseal/tg-ws-proxy/releases/download/{}/{}",
        tag,
        asset_name()
    );
    let temp = super::paths::temp_dir().join(format!("tgwsproxy-{}.exe", tag));
    progress(2, &format!("Скачивание TG WS Proxy {} (~21 МБ)…", tag));
    http::download(&url, &temp, 300_000, |read, total| {
        let percent = if total > 0 { (read * 100 / total) as u32 } else { 50 };
        progress(2 + percent * 80 / 100, &format!("Скачивание TG WS Proxy: {}%", percent));
    })?;
    let size = std::fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
    if size < 5 * 1024 * 1024 {
        return Err(format!(
            "Скачанный файл слишком мал ({} байт) — вероятно, ошибка загрузки или блокировка антивирусом.",
            size
        ));
    }
    let head = std::fs::read(&temp).ok().filter(|b| b.len() >= 2).map(|b| b[0] == b'M' && b[1] == b'Z');
    if head != Some(true) {
        return Err(
            "Скачанный файл не является исполняемым (возможно, страница ошибки вместо файла)."
                .to_string(),
        );
    }
    log::info(format!(
        "TG WS Proxy {}: SHA-256 {}",
        tag,
        crate::util::sha256_file(&temp)
    ));
    // Подпись у апстрима обычно отсутствует — это нормально. Недействительная
    // подпись означает испорченный или подменённый файл: не устанавливаем.
    match super::winverify::check(&temp) {
        super::winverify::SignatureState::Invalid(code) => {
            return Err(format!(
                "TG WS Proxy: подпись недействительна (0x{:08X}) — установка отменена.",
                code as u32
            ))
        }
        super::winverify::SignatureState::Unsigned => {
            log::warn("TG WS Proxy без Authenticode-подписи (обычное состояние апстрима)")
        }
        super::winverify::SignatureState::Valid => log::ok("TG WS Proxy: подпись действительна"),
    }
    progress(85, "Установка…");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let target = dir.join(asset_name());
    stop(dir);
    if target.exists() {
        let _ = std::fs::remove_file(&target);
    }
    std::fs::copy(&temp, &target).map_err(|e| e.to_string())?;
    let _ = textfile::write_text_atomic(&dir.join("version.txt"), tag);
    let _ = std::fs::remove_file(&temp);
    ini.set("TgExe", &target.to_string_lossy());
    ini.set("TgDir", &dir.to_string_lossy());
    ini.set("TgVersion", tag);
    let _ = ini.save();
    log::ok(format!("TG WS Proxy {} установлен: {}", tag, target.to_string_lossy()));
    progress(100, "Готово");
    Ok(format!(
        "TG WS Proxy {} установлен: {}",
        tag,
        target.to_string_lossy()
    ))
}

/// Открыть ссылку tg:// в Telegram.
pub fn open_in_telegram(link: &str) -> bool {
    if link.is_empty() {
        return false;
    }
    sys::open_url(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_hex_secret_gets_dd_prefix() {
        let st = TgState {
            host: "127.0.0.1".to_string(),
            port: 1443,
            secret: "0123456789abcdef0123456789abcdef".to_string(),
            ..Default::default()
        };
        assert!(st.link().contains("secret=dd0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn prefixed_secret_is_not_prefixed_twice() {
        let st = TgState {
            host: "127.0.0.1".to_string(),
            port: 1443,
            secret: "dd0123456789abcdef0123456789abcdef".to_string(),
            ..Default::default()
        };
        assert!(st.link().contains("secret=dd0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn generated_secret_is_32_hex() {
        let secret = generate_secret();
        assert!(valid_secret(&secret));
    }
}

/// Папка прокси по умолчанию (для интерфейса).
pub fn dir_or_default(ini: &Ini) -> PathBuf {
    let saved = ini.get("TgDir", "");
    if !saved.is_empty() {
        PathBuf::from(saved)
    } else {
        default_dir()
    }
}
