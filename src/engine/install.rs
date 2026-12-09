//! Обнаружение установки zapret, чтение версии и разбор стратегий (.bat).

use std::path::{Path, PathBuf};

use crate::util::natural_cmp;

use super::{log, paths, sys, textfile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrategyKind {
    Base,
    Alt,
    Exp,
    Simple,
    FakeTls,
    Other,
}

impl StrategyKind {
    pub fn label(&self) -> &'static str {
        match self {
            StrategyKind::Base => "BASE",
            StrategyKind::Alt => "ALT",
            StrategyKind::Exp => "EXP",
            StrategyKind::Simple => "SIMPLE",
            StrategyKind::FakeTls => "FAKE TLS",
            StrategyKind::Other => "СВОЯ",
        }
    }
}

/// Ядро zapret: 1.x (`winws.exe` + `--dpi-desync`) или 2.x (`winws2.exe` + Lua-правила).
///
/// Это разные продукты: другой exe, другой синтаксис стратегий (`--new`/`--filter-*`/
/// `--lua-desync`), каталог `lua\` и режим `YouTube WS`. Менеджер поддерживает оба.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Core {
    #[default]
    V1,
    V2,
}

impl Core {
    pub fn label(self) -> &'static str {
        match self {
            Core::V1 => "zapret 1.x",
            Core::V2 => "zapret 2.x",
        }
    }

    /// Имя исполняемого файла ядра.
    pub fn exe_name(self) -> &'static str {
        match self {
            Core::V1 => "winws.exe",
            Core::V2 => "winws2.exe",
        }
    }

    pub fn is_v2(self) -> bool {
        self == Core::V2
    }

    /// Ядро по номеру версии: 2.x — это zapret2, всё остальное (и неизвестное) — 1.x.
    pub fn from_version(version: &str) -> Core {
        match crate::util::parse_version(version)
            .numbers
            .first()
            .copied()
            .unwrap_or(0)
        {
            0 | 1 => Core::V1,
            _ => Core::V2,
        }
    }

    /// Поддерживает ли менеджер это ядро. Сейчас — оба.
    pub fn is_supported(self) -> bool {
        matches!(self, Core::V1 | Core::V2)
    }
}

#[derive(Debug, Clone, Default)]
pub struct StrategyDef {
    pub file: PathBuf,
    pub name: String,
    pub short_name: String,
    pub kind: StrategyKind,
    pub description: String,
    pub warning: bool,
    pub order: usize,
}

impl Default for StrategyKind {
    fn default() -> Self {
        StrategyKind::Other
    }
}

#[derive(Debug, Clone, Default)]
pub struct ZapretInstall {
    pub root: String,
    pub version: String,
    pub version_source: String,
    pub strategies: Vec<StrategyDef>,
    /// Ядро установки: 1.x (winws.exe) или 2.x (winws2.exe).
    pub core: Core,
}

impl ZapretInstall {
    pub fn new(root: &str) -> ZapretInstall {
        let mut inst = ZapretInstall {
            root: paths::normalize_root(root),
            ..Default::default()
        };
        inst.rescan();
        inst
    }

    pub fn bin_dir(&self) -> PathBuf {
        Path::new(&self.root).join("bin")
    }
    pub fn lists_dir(&self) -> PathBuf {
        Path::new(&self.root).join("lists")
    }
    pub fn utils_dir(&self) -> PathBuf {
        Path::new(&self.root).join("utils")
    }
    pub fn service_bat(&self) -> PathBuf {
        Path::new(&self.root).join("service.bat")
    }
    pub fn winws_exe(&self) -> PathBuf {
        self.bin_dir().join(self.core.exe_name())
    }
    /// Имя исполняемого файла ядра установки (для интерфейса и сообщений).
    pub fn winws_name(&self) -> &'static str {
        self.core.exe_name()
    }
    pub fn is_v2(&self) -> bool {
        self.core.is_v2()
    }
    /// Движок zapret2 (2.x): нужен для проверок и сообщений.
    pub fn winws2_exe(&self) -> PathBuf {
        self.bin_dir().join("winws2.exe")
    }
    pub fn lua_dir(&self) -> PathBuf {
        Path::new(&self.root).join("lua")
    }
    pub fn game_filter_file(&self) -> PathBuf {
        self.utils_dir().join("game_filter.enabled")
    }
    /// Режим YouTube WS из zapret 2.x.
    pub fn youtube_ws_file(&self) -> PathBuf {
        self.utils_dir().join("youtube_ws.enabled")
    }
    pub fn check_updates_file(&self) -> PathBuf {
        self.utils_dir().join("check_updates.enabled")
    }
    pub fn ipset_file(&self) -> PathBuf {
        self.lists_dir().join("ipset-all.txt")
    }
    pub fn ipset_backup(&self) -> PathBuf {
        self.lists_dir().join("ipset-all.txt.backup")
    }

    /// Установка распознана: есть `service.bat` и исполняемый файл её ядра.
    pub fn is_valid(&self) -> bool {
        !self.root.is_empty()
            && self.service_bat().is_file()
            && self.winws_exe().is_file()
    }

    /// Менеджер умеет управлять этой установкой (ядро 1.x или 2.x).
    pub fn is_supported(&self) -> bool {
        self.is_valid() && self.core.is_supported()
    }

    pub fn is_zapret2(&self) -> bool {
        self.is_valid() && self.core == Core::V2
    }

    pub fn looks_valid(dir: &Path) -> bool {
        dir.join("service.bat").is_file()
            && (dir.join("bin").join("winws.exe").is_file()
                || dir.join("bin").join("winws2.exe").is_file())
    }

    /// Ядро по содержимому `service.bat`, затем по файлам.
    ///
    /// `service.bat` авторитетнее: после обновления 1.x → 2.x в `bin` может
    /// остаться старый `winws.exe`, и по файлам ядро определилось бы неверно.
    fn detect_core(&self) -> Core {
        let text = super::textfile::read(&self.service_bat()).to_lowercase();
        if text.contains("winws2.exe") {
            return Core::V2;
        }
        if text.contains("winws.exe") {
            return Core::V1;
        }
        if self.winws2_exe().is_file() && !self.bin_dir().join("winws.exe").is_file() {
            Core::V2
        } else if self.bin_dir().join("winws.exe").is_file() {
            Core::V1
        } else if self.winws2_exe().is_file() {
            Core::V2
        } else {
            // Файлов движка нет (папка-заготовка): доверяем версии.
            Core::from_version(&self.version)
        }
    }

    /// Служебный каталог рядом с установкой: резервная копия обновления,
    /// staging-папка (`.name.update-…`) или старый exe-каталог. Это не копия
    /// zapret для переключения, хотя внутри тоже лежат `service.bat` и `bin`.
    pub fn is_service_dir(path: &Path) -> bool {
        let Some(name) = path.file_name() else {
            return true;
        };
        let lower = name.to_string_lossy().to_lowercase();
        lower.starts_with('.')
            || lower.contains("_backup_")
            || lower.contains("backup")
            || lower.ends_with(".old")
            || lower.contains(".update-")
            || lower.contains(".installing-")
            || lower.contains(".broken-")
    }

    /// Принять саму папку zapret или её родителя с единственной установкой внутри.
    pub fn resolve_valid_dir(dir: &Path) -> Option<PathBuf> {
        if !Self::is_service_dir(dir) && Self::looks_valid(dir) {
            return Some(dir.to_path_buf());
        }
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if !Self::is_service_dir(&path) && path.is_dir() && Self::looks_valid(&path) {
                return Some(path);
            }
        }
        None
    }

    /// Создать отсутствующие пользовательские списки.
    ///
    /// `general*.bat` вызывает `service.bat load_user_lists`, но winws.exe в
    /// Rust-версии запускается напрямую, без cmd.exe. Если файлов нет,
    /// winws падает с «cannot access ipset file ...-user.txt». Поэтому
    /// создаём те же шаблоны, что и официальный service.bat.
    pub fn ensure_user_lists(&self) -> Vec<String> {
        let dir = self.lists_dir();
        if !dir.is_dir() {
            return Vec::new();
        }
        let mut created = Vec::new();
        let templates: [(&str, &str); 3] = [
            ("list-general-user.txt", "# Мои домены (файл может быть пустым)\r\n"),
            ("list-exclude-user.txt", "# Исключения (файл может быть пустым)\r\n"),
            ("ipset-exclude-user.txt", "# Исключения IP (файл может быть пустым)\r\n"),
        ];
        for (name, template) in templates {
            let path = dir.join(name);
            if path.is_file() {
                continue;
            }
            if textfile::write_text_atomic(&path, template).is_ok() {
                created.push(name.to_string());
            }
        }
        if !created.is_empty() {
            log::warn(format!(
                "Созданы недостающие файлы списков: {}",
                created.join(", ")
            ));
        }
        created
    }

    /// Папка, из которой запущена служба zapret (по ImagePath в реестре).
    pub fn service_root_from_registry() -> Option<String> {
        let image = sys::reg_get_string(
            true,
            r"System\CurrentControlSet\Services\zapret",
            "ImagePath",
        )?;
        let image = image.trim().to_string();
        let exe = if let Some(rest) = image.strip_prefix('"') {
            match rest.find('"') {
                Some(end) => rest[..end].to_string(),
                None => rest.to_string(),
            }
        } else {
            match image.to_lowercase().find(".exe") {
                Some(pos) => image[..pos + 4].to_string(),
                None => image.clone(),
            }
        };
        let bin = Path::new(&exe).parent()?;
        let root = bin.parent()?;
        Some(paths::normalize_root(&root.to_string_lossy()))
    }

    /// Ищет установку: указанная папка, папка службы, папка exe, подпапки, родитель, C:\zapret.
    pub fn detect(preferred: &str) -> ZapretInstall {
        let mut candidates: Vec<String> = Vec::new();
        let explicit = !preferred.trim().is_empty();
        if explicit {
            // Явно выбранная папка (`--root`, `Root` из manager.ini) важнее
            // автопоиска — даже если в ней zapret 2.x: пользователь должен
            // увидеть объяснение про именно эту папку, а не молча другую.
            let path = paths::normalize_root(preferred);
            if Self::looks_valid(Path::new(&path)) {
                return ZapretInstall::new(&path);
            }
            candidates.push(path);
        }
        if let Some(service) = Self::service_root_from_registry() {
            candidates.push(service);
        }
        let exe_dir = paths::exe_dir();
        candidates.push(exe_dir.to_string_lossy().to_string());
        if let Ok(entries) = std::fs::read_dir(&exe_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() && !Self::is_service_dir(&p) {
                    candidates.push(p.to_string_lossy().to_string());
                    if let Ok(inner) = std::fs::read_dir(&p) {
                        for e2 in inner.flatten() {
                            if e2.path().is_dir() && !Self::is_service_dir(&e2.path()) {
                                candidates.push(e2.path().to_string_lossy().to_string());
                            }
                        }
                    }
                }
            }
        }
        if let Some(parent) = exe_dir.parent() {
            candidates.push(parent.to_string_lossy().to_string());
        }
        candidates.push(r"C:\zapret".to_string());
        candidates.push(r"C:\Zapret".to_string());

        // Если рядом лежат обе версии, сначала берём 1.x: это чаще уже рабочая
        // установка, а папку 2.x пользователь мог только распаковать.
        for candidate in &candidates {
            let path = Path::new(candidate);
            if Self::looks_valid(path) && !Self::looks_like_v2(path) {
                return ZapretInstall::new(candidate);
            }
        }
        // 1.x нет — берём любую распознанную установку (2.x).
        for candidate in &candidates {
            if Self::looks_valid(Path::new(candidate)) {
                return ZapretInstall::new(candidate);
            }
        }
        ZapretInstall {
            root: paths::normalize_root(&exe_dir.to_string_lossy()),
            ..Default::default()
        }
    }

    /// Папка на ядре zapret 2.x (winws2.exe вместо winws.exe).
    fn looks_like_v2(dir: &Path) -> bool {
        !dir.join("bin").join("winws.exe").is_file()
            && dir.join("bin").join("winws2.exe").is_file()
    }

    pub fn rescan(&mut self) {
        self.strategies.clear();
        self.version = self.read_version();
        self.version_source = if self.version.is_empty() {
            String::new()
        } else {
            "service.bat".to_string()
        };
        self.core = self.detect_core();
        if self.core == Core::V2 {
            // В 2.0.0-rc `service.bat` всё ещё объявляет `LOCAL_VERSION=1.10.4`.
            // Для 2.x версию берём из имени папки, иначе интерфейс пишет
            // «версия 1.10.4, ядро zapret 2.x» и путает пользователя.
            if Core::from_version(&self.version) != Core::V2 {
                if let Some(folder_version) = version_from_folder(&self.root) {
                    if Core::from_version(&folder_version) == Core::V2 {
                        self.version = folder_version;
                        self.version_source = "папка".to_string();
                    }
                }
            }
        }
        let entries = match std::fs::read_dir(&self.root) {
            Ok(e) => e,
            Err(_) => return,
        };
        let mut names: Vec<String> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if ext != "bat" {
                continue;
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let lower = name.to_lowercase();
            if lower.starts_with("service") || must_ignore_bat(&lower) {
                continue;
            }
            names.push(name);
        }
        names.sort_by(|a, b| natural_cmp(a, b));
        for (order, name) in names.into_iter().enumerate() {
            let mut def = self.describe(&name);
            def.file = Path::new(&self.root).join(format!("{}.bat", name));
            def.order = order;
            self.strategies.push(def);
        }
        self.ensure_user_lists();
    }

    fn describe(&self, name: &str) -> StrategyDef {
        let lower = name.to_lowercase();
        let (kind, description) = if lower == "general" {
            (
                StrategyKind::Base,
                "Базовая стратегия. Работает в большинстве случаев — начинайте с неё.",
            )
        } else if lower.contains("simple fake") {
            (
                StrategyKind::Simple,
                "Упрощённая подмена фейк-пакетов. Хорошо работает на части провайдеров.",
            )
        } else if lower.contains("fake tls auto") {
            (
                StrategyKind::FakeTls,
                "Автоматический подбор фейк-TLS. Универсальный вариант, если базовая не помогла.",
            )
        } else if lower.contains("exp") {
            (
                StrategyKind::Exp,
                "Экспериментальная стратегия. Возможны нестабильность и побочные эффекты.",
            )
        } else if lower.contains("alt") {
            (
                StrategyKind::Alt,
                "Альтернативная стратегия. Пробуйте по порядку, если базовая не помогает.",
            )
        } else {
            (
                StrategyKind::Other,
                "Пользовательская или неизвестная стратегия.",
            )
        };

        let short_name = if lower.starts_with("general") {
            let trimmed = name["general".len()..].trim();
            let trimmed = if trimmed.starts_with('(') && trimmed.ends_with(')') && trimmed.len() > 2 {
                trimmed[1..trimmed.len() - 1].trim()
            } else {
                trimmed
            };
            if trimmed.is_empty() {
                "BASE".to_string()
            } else {
                trimmed.to_string()
            }
        } else {
            name.to_string()
        };

        StrategyDef {
            name: name.to_string(),
            short_name,
            kind,
            description: description.to_string(),
            warning: FileComment::has_comment(
                &Path::new(&self.root).join(format!("{}.bat", name)),
                "NOT RECOMMENDED",
            ),
            ..Default::default()
        }
    }

    fn read_version(&self) -> String {
        // service.bat может быть в CP1251 — читаем через автоопределение кодировки.
        let text = super::textfile::read(&self.service_bat());
        if let Some(v) = extract_local_version(&text) {
            return v;
        }
        for file in [
            Path::new(&self.root).join("version.txt"),
            Path::new(&self.root).join(".service").join("version.txt"),
        ] {
            let text = super::textfile::read(&file);
            if let Some(v) = extract_version_token(&text) {
                return v;
            }
        }
        if let Some(token) = version_from_folder(&self.root) {
            return token;
        }
        String::new()
    }

    pub fn find_strategy(&self, name: &str) -> Option<&StrategyDef> {
        if name.is_empty() {
            return None;
        }
        self.strategies.iter().find(|s| {
            s.name.eq_ignore_ascii_case(name) || format!("{}.bat", s.name).eq_ignore_ascii_case(name)
        })
    }

    /// Стратегия по умолчанию: general, иначе первая.
    pub fn default_strategy(&self) -> Option<&StrategyDef> {
        self.find_strategy("general")
            .or_else(|| self.strategies.first())
    }
}

/// Найденная на диске копия zapret (для переключения между версиями).
#[derive(Debug, Clone)]
pub struct InstalledCopy {
    pub root: String,
    pub version: String,
    pub core: Core,
}

impl InstalledCopy {
    /// Короткое описание для интерфейса: `2.0.0 · zapret 2.x`.
    pub fn label(&self) -> String {
        format!(
            "{} · {}",
            if self.version.is_empty() {
                "версия ?"
            } else {
                &self.version
            },
            self.core.label()
        )
    }
}

/// Найти установленные копии zapret: текущая, соседние папки и стандартные места.
///
/// Нужно, чтобы переключаться между уже распакованными версиями, а не качать
/// одну и ту же заново.
pub fn installed_copies(current_root: &str) -> Vec<InstalledCopy> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |path: &Path| {
        if path.is_dir()
            && !ZapretInstall::is_service_dir(path)
            && ZapretInstall::looks_valid(path)
        {
            dirs.push(path.to_path_buf());
        }
    };

    let current = Path::new(current_root);
    if !current_root.is_empty() {
        push(current);
    }
    // Соседние папки: рядом обычно лежат zapret-discord-youtube-1.10.4 и -2.0.0.
    if let Some(parent) = current.parent() {
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                push(&entry.path());
            }
        }
    }

    let mut base_candidates: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "LOCALAPPDATA", "APPDATA"] {
        if let Ok(base) = std::env::var(var) {
            base_candidates.push(Path::new(&base).join("ZapretManager").join("Zapret"));
            base_candidates.push(Path::new(&base).join("ZapretManager").join("zapret"));
        }
    }
    base_candidates.push(PathBuf::from(r"C:\Zapret"));
    base_candidates.push(PathBuf::from(r"C:\zapret"));
    let exe_dir = paths::exe_dir();
    base_candidates.push(exe_dir.clone());
    for base in base_candidates {
        if let Some(dir) = ZapretInstall::resolve_valid_dir(&base) {
            push(&dir);
        }
    }
    // Подпапки рядом с exe менеджера.
    if let Ok(entries) = std::fs::read_dir(&exe_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                push(&path);
            }
        }
    }

    let mut seen: Vec<String> = Vec::new();
    let mut copies: Vec<InstalledCopy> = Vec::new();
    for dir in dirs {
        let key = paths::normalize_root(&dir.to_string_lossy()).to_lowercase();
        if seen.iter().any(|s| s == &key) {
            continue;
        }
        seen.push(key);
        let inst = ZapretInstall::new(&dir.to_string_lossy());
        if !inst.is_valid() {
            continue;
        }
        copies.push(InstalledCopy {
            root: inst.root.clone(),
            version: inst.version.clone(),
            core: inst.core,
        });
        if copies.len() >= 12 {
            break;
        }
    }
    copies.sort_by(|a, b| {
        crate::util::version_cmp(&b.version, &a.version)
            .then_with(|| a.root.to_lowercase().cmp(&b.root.to_lowercase()))
    });
    copies
}

/// Имя папки для версии: `zapret-discord-youtube-<версия>`.
pub fn versioned_folder_name(version: &str) -> Option<String> {
    let version = version.trim();
    if version.is_empty()
        || !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
    {
        return None;
    }
    Some(format!("zapret-discord-youtube-{}", version))
}

/// Переименовать папку установки под текущую версию.
///
/// Возвращает новый корень. Ничего не делает, если имя уже совпадает.
/// Отказывается, когда переименование небезопасно: менеджер лежит внутри
/// папки, целевое имя занято или путь — корень диска.
pub fn rename_to_version(root: &str, version: &str) -> Result<String, String> {
    let root = paths::normalize_root(root);
    let path = Path::new(&root);
    if root.is_empty() || path.parent().is_none() {
        return Err("Нельзя переименовать корень диска.".to_string());
    }
    let Some(target_name) = versioned_folder_name(version) else {
        return Err("Версия не определена — переименовывать некуда.".to_string());
    };
    let current_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if current_name.eq_ignore_ascii_case(&target_name) {
        return Ok(root);
    }
    // Чужие папки (пользовательские имена) не трогаем: переименовываем только
    // стандартные `zapret-discord-youtube*`.
    if !current_name.to_lowercase().starts_with("zapret-discord-youtube") {
        return Err(format!(
            "Папка «{}» названа не по шаблону zapret-discord-youtube — не переименовываю.",
            current_name
        ));
    }
    // Менеджер внутри папки zapret: переименование сломает путь к запущенному exe.
    let exe = super::paths::exe_path();
    if exe.starts_with(path) {
        return Err(
            "ZapretManager.exe лежит внутри папки zapret — переименование невозможно. \
             Перенесите менеджер в отдельную папку."
                .to_string(),
        );
    }
    let target = path
        .parent()
        .map(|p| p.join(&target_name))
        .ok_or_else(|| "Не удалось определить папку назначения.".to_string())?;
    if target.exists() {
        return Err(format!(
            "Папка «{}» уже существует — оставлено прежнее имя.",
            target_name
        ));
    }
    std::fs::rename(path, &target)
        .map_err(|e| format!("Не удалось переименовать папку: {}", e))?;
    let new_root = paths::normalize_root(&target.to_string_lossy());
    log::info(format!(
        "Папка zapret переименована: {} → {}",
        root, new_root
    ));
    Ok(new_root)
}

/// Версия из имени папки: `...\zapret-discord-youtube-2.0.0-rc` → `2.0.0-rc`.
fn version_from_folder(root: &str) -> Option<String> {
    let lower = root.to_lowercase();
    let idx = lower.find("zapret-discord-youtube-")?;
    let rest = &root[idx + "zapret-discord-youtube-".len()..];
    let token: String = rest
        .chars()
        .take_while(|c| {
            c.is_ascii_digit() || matches!(c, '.' | '-' | '+') || c.is_ascii_alphabetic()
        })
        .collect();
    let token = token.trim_end_matches(['.', '-', '+']).to_string();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

fn must_ignore_bat(lower: &str) -> bool {
    lower.contains("update")
        || lower.contains("install")
        || lower.contains("uninstall")
        || lower == "start"
        || lower == "stop"
}

/// Первые 14 строк файла содержат комментарий с токеном.
struct FileComment;

impl FileComment {
    fn has_comment(file: &Path, token: &str) -> bool {
        let text = super::textfile::read(file);
        let token_lower = token.to_lowercase();
        text.lines()
            .take(14)
            .any(|line| line.to_lowercase().contains(&token_lower))
    }
}

/// LOCAL_VERSION="1.10.4" в service.bat.
fn extract_local_version(text: &str) -> Option<String> {
    let idx = text.find("LOCAL_VERSION")?;
    let rest = &text[idx + "LOCAL_VERSION".len()..];
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || c.is_ascii_alphabetic())
        .collect();
    let token = token.trim_end_matches('.').to_string();
    if token.starts_with(|c: char| c.is_ascii_digit()) && !token.is_empty() {
        Some(token)
    } else {
        None
    }
}

/// Первое вхождение вида 1.2.3[a-z].
fn extract_version_token(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut start = None;
    for (i, b) in bytes.iter().enumerate() {
        if b.is_ascii_digit() {
            start = Some(i);
            break;
        }
    }
    let start = start?;
    let mut end = start;
    while end < bytes.len() {
        let b = bytes[end];
        if b.is_ascii_digit() || b == b'.' {
            end += 1;
        } else {
            break;
        }
    }
    if end < bytes.len() && bytes[end].is_ascii_alphabetic() {
        end += 1;
    }
    let token = &text[start..end];
    if token.matches('.').count() >= 1 {
        Some(token.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_from_bat() {
        let text = "set \"LOCAL_VERSION=1.10.4\"\r\n";
        assert_eq!(extract_local_version(text).as_deref(), Some("1.10.4"));
    }

    #[test]
    fn version_token() {
        assert_eq!(extract_version_token("v1.9.9d\n").as_deref(), Some("1.9.9d"));
    }

    #[test]
    fn version_from_folder_name() {
        assert_eq!(
            version_from_folder(r"C:\Zapret\zapret-discord-youtube-2.0.0-rc").as_deref(),
            Some("2.0.0-rc")
        );
        assert_eq!(
            version_from_folder(r"C:\Zapret\zapret-discord-youtube-1.10.4").as_deref(),
            Some("1.10.4")
        );
        assert_eq!(version_from_folder(r"C:\Zapret\zapret"), None);
    }

    #[test]
    fn core_from_version() {
        assert_eq!(Core::from_version("1.10.4"), Core::V1);
        assert_eq!(Core::from_version("v1.10.4"), Core::V1);
        assert_eq!(Core::from_version("2.0.0"), Core::V2);
        assert_eq!(Core::from_version("2.0.0-rc"), Core::V2);
        // Неизвестная версия не должна объявлять установку zapret2.
        assert_eq!(Core::from_version(""), Core::V1);
        assert_eq!(Core::from_version("?"), Core::V1);
        assert!(Core::V1.is_supported());
        assert!(Core::V2.is_supported());
    }

    #[test]
    fn detects_zapret2_install() {
        let root = std::env::temp_dir().join(format!(
            "zapret-core-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::create_dir_all(root.join("lists")).unwrap();
        std::fs::create_dir_all(root.join("lua")).unwrap();
        std::fs::write(
            root.join("service.bat"),
            "set \"LOCAL_VERSION=2.0.0\"\r\nsc create zapret binPath= \"%BIN_PATH%winws2.exe\"\r\n",
        )
        .unwrap();
        std::fs::write(root.join("bin").join("winws2.exe"), b"MZ").unwrap();
        std::fs::write(root.join("general.bat"), "@echo off\r\n").unwrap();

        let install = ZapretInstall::new(&root.to_string_lossy());
        assert!(install.is_valid(), "папка zapret2 должна распознаваться");
        assert!(install.is_zapret2());
        assert!(install.is_supported());
        assert_eq!(install.core, Core::V2);
        assert_eq!(install.winws_name(), "winws2.exe");
        assert!(install.winws_exe().ends_with("winws2.exe"));
        assert_eq!(install.strategies.len(), 1, "стратегии 2.x разбираются");

        // После обновления 1.x → 2.x в bin может остаться старый winws.exe:
        // ядро обязано определяться по service.bat, а не по файлам.
        std::fs::write(root.join("bin").join("winws.exe"), b"MZ").unwrap();
        let both = ZapretInstall::new(&root.to_string_lossy());
        assert_eq!(both.core, Core::V2);
        assert!(both.is_supported());

        // Откат на 1.x: service.bat снова про winws.exe — ядро 1.x, даже если
        // winws2.exe остался лежать рядом.
        std::fs::write(
            root.join("service.bat"),
            "set \"LOCAL_VERSION=1.10.4\"\r\nsc create zapret binPath= \"%BIN_PATH%winws.exe\"\r\n",
        )
        .unwrap();
        let v1 = ZapretInstall::new(&root.to_string_lossy());
        assert!(v1.is_supported());
        assert_eq!(v1.core, Core::V1);
        assert_eq!(v1.strategies.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_installed_copies_next_to_current() {
        let base = std::env::temp_dir().join(format!(
            "zapret-copies-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let v1 = base.join("zapret-discord-youtube-1.10.4");
        let v2 = base.join("zapret-discord-youtube-2.0.0");
        for (dir, ver, exe) in [
            (&v1, "1.10.4", "winws.exe"),
            (&v2, "2.0.0", "winws2.exe"),
        ] {
            std::fs::create_dir_all(dir.join("bin")).unwrap();
            std::fs::write(
                dir.join("service.bat"),
                format!(
                    "set \"LOCAL_VERSION={}\"\r\nsc create zapret binPath= \"%BIN_PATH%{}\"\r\n",
                    ver, exe
                ),
            )
            .unwrap();
            std::fs::write(dir.join("bin").join(exe), b"MZ").unwrap();
        }
        // Резервная копия обновления — тоже валидная папка zapret, но это не
        // установленная копия для переключения: её в списке быть не должно.
        let backup = base.join("zapret-discord-youtube-1.10.4_backup_2.0.0_20261209-120000_1_0");
        std::fs::create_dir_all(backup.join("bin")).unwrap();
        std::fs::write(
            backup.join("service.bat"),
            "set \"LOCAL_VERSION=1.10.4\"\r\nsc create zapret binPath= \"%BIN_PATH%winws.exe\"\r\n",
        )
        .unwrap();
        std::fs::write(backup.join("bin").join("winws.exe"), b"MZ").unwrap();
        assert!(ZapretInstall::is_service_dir(&backup));
        assert!(ZapretInstall::is_service_dir(Path::new(r"C:\x\.zapret.update-2.0.0-1")));
        assert!(ZapretInstall::is_service_dir(Path::new(r"C:\x\zapret.old")));
        assert!(!ZapretInstall::is_service_dir(Path::new(
            r"C:\x\zapret-discord-youtube-2.0.0"
        )));

        let current = ZapretInstall::new(&v1.to_string_lossy());
        let copies = installed_copies(&current.root);
        // На реальной машине рядом могут быть и другие копии (Program Files):
        // проверяем те, что лежат в нашем тестовом каталоге. Путь сравниваем
        // канонизированным: %TEMP% на CI — это junction, и корни копий
        // возвращаются уже в длинной форме.
        let base_key = paths::normalize_root(&base.to_string_lossy()).to_lowercase();
        let ours: Vec<_> = copies
            .iter()
            .filter(|c| c.root.to_lowercase().starts_with(&base_key))
            .collect();
        assert_eq!(ours.len(), 2, "должны найтись обе копии: {:?}", copies);
        assert_eq!(ours[0].version, "2.0.0", "сортировка по версии сверху");
        assert_eq!(ours[1].version, "1.10.4");
        assert!(ours.iter().any(|c| c.root.eq_ignore_ascii_case(&current.root)));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn renames_folder_to_version() {
        let base = std::env::temp_dir().join(format!("zapret-rename-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let old = base.join("zapret-discord-youtube-1.10.4");
        std::fs::create_dir_all(old.join("bin")).unwrap();
        std::fs::write(old.join("service.bat"), "set \"LOCAL_VERSION=2.0.0\"\r\n").unwrap();
        std::fs::write(old.join("bin").join("winws2.exe"), b"MZ").unwrap();

        let new_root = rename_to_version(&old.to_string_lossy(), "2.0.0").expect("rename");
        assert!(new_root.ends_with("zapret-discord-youtube-2.0.0"));
        assert!(Path::new(&new_root).is_dir());
        assert!(!old.exists());
        // Повторный вызов — уже правильное имя, ничего не делает.
        assert_eq!(
            rename_to_version(&new_root, "2.0.0").unwrap(),
            new_root
        );

        // Занятое имя — отказ, папка остаётся.
        let other = base.join("zapret-discord-youtube-1.9.9");
        std::fs::create_dir_all(&other).unwrap();
        let err = rename_to_version(&other.to_string_lossy(), "2.0.0").expect_err("занято");
        assert!(err.contains("уже существует"), "{}", err);
        assert!(other.is_dir());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn versioned_folder_name_rejects_garbage() {
        assert_eq!(
            versioned_folder_name("2.0.0").as_deref(),
            Some("zapret-discord-youtube-2.0.0")
        );
        assert_eq!(versioned_folder_name(""), None);
        assert_eq!(versioned_folder_name(r"..\evil"), None);
    }

    #[test]
    fn creates_missing_user_lists() {
        let root = std::env::temp_dir().join(format!(
            "zapret-user-lists-test-{}",
            std::process::id()
        ));
        let lists = root.join("lists");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&lists).unwrap();
        let install = ZapretInstall {
            root: root.to_string_lossy().to_string(),
            ..Default::default()
        };
        let created = install.ensure_user_lists();
        assert_eq!(created.len(), 3);
        assert!(lists.join("list-general-user.txt").is_file());
        assert!(lists.join("list-exclude-user.txt").is_file());
        assert!(lists.join("ipset-exclude-user.txt").is_file());
        // Повторный вызов ничего не перезаписывает.
        assert!(install.ensure_user_lists().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
