//! Режим «YouTube WS» из zapret 2.x: utils\youtube_ws.enabled.
//!
//! В zapret-discord-youtube 2.0.0 появился отдельный профиль `GooglevideoWS`:
//! он подмешивает Lua-скрипты wssize и правит TCP-окно для загрузки видео с
//! googlevideo. Режим задаётся файлом `utils\youtube_ws.enabled` (строка
//! `mode=<имя>`), а `.bat`-стратегии подставляют `%YoutubeWSOptions%` и
//! `%YoutubeWSProfile%`. Здесь повторяется ровно та логика, что в `service.bat`.

use std::path::{Path, PathBuf};

use super::textfile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WsMode {
    Disabled,
    Fake,
    #[default]
    Disorder,
    Disorder2,
}

impl WsMode {
    pub const ALL: [WsMode; 4] = [
        WsMode::Disabled,
        WsMode::Fake,
        WsMode::Disorder,
        WsMode::Disorder2,
    ];

    /// Значение в `utils\youtube_ws.enabled` (как в service.bat).
    pub fn as_str(self) -> &'static str {
        match self {
            WsMode::Disabled => "disabled",
            WsMode::Fake => "ws-fake",
            WsMode::Disorder => "ws-disorder",
            WsMode::Disorder2 => "ws-disorder2",
        }
    }

    pub fn from_name(s: &str) -> Option<WsMode> {
        match s.trim().to_lowercase().as_str() {
            "disabled" | "off" | "0" => Some(WsMode::Disabled),
            "ws-fake" | "fake" => Some(WsMode::Fake),
            "ws-disorder" | "disorder" => Some(WsMode::Disorder),
            "ws-disorder2" | "disorder2" => Some(WsMode::Disorder2),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WsMode::Disabled => "Выключен",
            WsMode::Fake => "WS Fake",
            WsMode::Disorder => "WS Disorder",
            WsMode::Disorder2 => "WS Disorder 2",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            WsMode::Disabled => {
                "Профиль Googlevideo не добавляется: обычная стратегия без правки TCP-окна."
            }
            WsMode::Fake => {
                "Фейк-пакет и multidisorder по 1/midsld. Самый настойчивый вариант, выше нагрузка на CPU."
            }
            WsMode::Disorder => "Multidisorder по 1/midsld-1. Значение по умолчанию в zapret 2.x.",
            WsMode::Disorder2 => {
                "Multidisorder по 1/sld+2/midsld+2/endhost-3. Более широкий разброс сегментов."
            }
        }
    }

    /// Аргументы Lua-десинка для профиля googlevideo (см. service.bat).
    fn actions(self) -> &'static str {
        match self {
            WsMode::Disabled => "",
            WsMode::Fake => {
                "--lua-desync=fake:blob=gz:tcp_seq=-10000:tcp_ack=-66000:ip_id=zero:repeats=5 \
                 --lua-desync=multidisorder:pos=1,midsld:ip_id=zero"
            }
            WsMode::Disorder => "--lua-desync=multidisorder:pos=1,midsld-1:ip_id=zero",
            WsMode::Disorder2 => {
                "--lua-desync=multidisorder:pos=1,sld+2,midsld+2,endhost-3:ip_id=zero"
            }
        }
    }

    pub fn is_on(self) -> bool {
        self != WsMode::Disabled
    }
}

#[derive(Debug, Clone)]
pub struct YoutubeWsState {
    pub mode: WsMode,
    /// Файл не найден — zapret 2.x сам создаст его при первом запуске.
    pub from_missing_file: bool,
}

impl Default for YoutubeWsState {
    fn default() -> Self {
        YoutubeWsState {
            mode: WsMode::default(),
            from_missing_file: true,
        }
    }
}

impl YoutubeWsState {
    pub fn load(root: &str) -> YoutubeWsState {
        let file = file_path(root);
        if !file.is_file() {
            // service.bat при отсутствии файла включает ws-disorder и создаёт его.
            return YoutubeWsState::default();
        }
        let mut st = YoutubeWsState {
            mode: WsMode::Disorder,
            from_missing_file: false,
        };
        for raw in textfile::read(&file).lines() {
            let line = raw.trim();
            let Some(eq) = line.find('=') else { continue };
            if !line[..eq].trim().eq_ignore_ascii_case("mode") {
                continue;
            }
            if let Some(mode) = WsMode::from_name(&line[eq + 1..]) {
                st.mode = mode;
            }
        }
        st
    }

    pub fn save(&self, root: &str) -> std::io::Result<()> {
        textfile::write_text_atomic(&file_path(root), &format!("mode={}\r\n", self.mode.as_str()))
    }

    /// `%YoutubeWSOptions%`: глобальные опции winws2 (только для zapret 2.x).
    ///
    /// Пути к Lua — абсолютные, чтобы не зависеть от текущего каталога службы.
    pub fn options(&self, root: &str) -> String {
        if !self.mode.is_on() {
            return String::new();
        }
        let lua = lua_dir(root);
        let mut parts = vec![
            "--wf-tcp-empty=1".to_string(),
            "--ipcache-hostname=1".to_string(),
            format!(
                "--lua-init=@\"{}\"",
                lua.join("wssize-compensate.lua").display()
            ),
            format!("--lua-init=@\"{}\"", lua.join("wssize-retry.lua").display()),
        ];
        if self.mode == WsMode::Fake {
            // service.bat передаёт пустой блоб gz для фейка.
            parts.push("--blob=gz:0x00000000".to_string());
        }
        parts.join(" ")
    }

    /// `%YoutubeWSProfile%`: профиль GooglevideoWS целиком, вместе с `--new`.
    pub fn profile(&self, _root: &str) -> String {
        if !self.mode.is_on() {
            return String::new();
        }
        format!(
            "--name=GooglevideoWS --filter-tcp=443 --hostlist-domains=googlevideo.com \
             --payload=all --in-range=-s1 --lua-desync=wssize_first_retry \
             --lua-desync=wssize_compensate --in-range=x --lua-desync=wssize:wsize=1:scale=1 \
             --payload=tls_client_hello {} --new",
            self.mode.actions()
        )
    }
}

pub fn file_path(root: &str) -> PathBuf {
    Path::new(root).join("utils").join("youtube_ws.enabled")
}

fn lua_dir(root: &str) -> PathBuf {
    Path::new(root).join("lua")
}

/// Файлы Lua, без которых режим YouTube WS не запустится.
pub fn required_scripts(root: &str) -> Vec<PathBuf> {
    let dir = lua_dir(root);
    vec![
        dir.join("wssize-compensate.lua"),
        dir.join("wssize-retry.lua"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zapret-ws-test-{}-{}",
            tag,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("utils")).unwrap();
        dir
    }

    #[test]
    fn missing_file_means_disorder_on() {
        let root = temp_root("missing");
        let st = YoutubeWsState::load(root.to_str().unwrap());
        assert_eq!(st.mode, WsMode::Disorder);
        assert!(st.from_missing_file);
        assert!(st.mode.is_on());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn save_and_load_roundtrip() {
        let root = temp_root("roundtrip");
        let root_s = root.to_str().unwrap();
        let st = YoutubeWsState {
            mode: WsMode::Disorder2,
            from_missing_file: false,
        };
        st.save(root_s).unwrap();
        let text = std::fs::read_to_string(file_path(root_s)).unwrap();
        assert_eq!(text.trim(), "mode=ws-disorder2");
        let loaded = YoutubeWsState::load(root_s);
        assert_eq!(loaded.mode, WsMode::Disorder2);
        assert!(!loaded.from_missing_file);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disabled_gives_empty_fragments() {
        let st = YoutubeWsState {
            mode: WsMode::Disabled,
            ..Default::default()
        };
        assert!(st.options(r"C:\zapret").is_empty());
        assert!(st.profile(r"C:\zapret").is_empty());
    }

    #[test]
    fn enabled_profile_matches_service_bat() {
        let st = YoutubeWsState {
            mode: WsMode::Fake,
            ..Default::default()
        };
        let opt = st.options(r"C:\zapret");
        assert!(opt.contains("--wf-tcp-empty=1"));
        assert!(opt.contains("--ipcache-hostname=1"));
        assert!(opt.contains("--lua-init=@\"C:\\zapret\\lua\\wssize-compensate.lua\""));
        assert!(opt.contains("--lua-init=@\"C:\\zapret\\lua\\wssize-retry.lua\""));
        assert!(opt.contains("--blob=gz:0x00000000"));

        let prof = st.profile(r"C:\zapret");
        assert!(prof.starts_with("--name=GooglevideoWS --filter-tcp=443"));
        assert!(prof.contains("--hostlist-domains=googlevideo.com"));
        assert!(prof.contains("--lua-desync=wssize_first_retry"));
        assert!(prof.contains("--lua-desync=wssize:wsize=1:scale=1"));
        assert!(prof.contains("--lua-desync=fake:blob=gz"));
        assert!(prof.ends_with("--new"));
    }
}
