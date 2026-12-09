//! Страница «Обновление».

use eframe::egui::{self, RichText, Ui};

use crate::engine::log::LogLevel;
use crate::engine::ops::ZapretOps;
use crate::engine::update::{self, UpdateOptions};
use crate::engine::{log, ops};

use crate::ui::app::{App, Msg};
use crate::ui::widgets as w;

impl App {
    fn versions_card(&mut self, ui: &mut Ui) {
        let p = self.p;
        let manager_current = crate::APP_VERSION.to_string();
        let manager_latest = self
            .self_update
            .as_ref()
            .map(|i| i.remote.clone())
            .unwrap_or_default();
        let manager_ok = self
            .self_update
            .as_ref()
            .map(|i| i.ok)
            .unwrap_or(false);
        let manager_avail = self
            .self_update
            .as_ref()
            .map(|i| i.ok && i.available)
            .unwrap_or(false);

        let zapret_current = if self.install.version.is_empty() {
            "не найден".to_string()
        } else {
            format!(
                "{} ({})",
                self.install.version,
                self.install.core.label()
            )
        };
        let zapret_latest = self
            .update_state
            .as_ref()
            .map(|s| {
                if s.remote_version.is_empty() {
                    s.release
                        .as_ref()
                        .map(|r| r.tag.clone())
                        .unwrap_or_default()
                } else {
                    s.remote_version.clone()
                }
            })
            .unwrap_or_default();
        let zapret_ok = self.update_state.as_ref().map(|s| s.ok).unwrap_or(false);
        let zapret_avail = self
            .update_state
            .as_ref()
            .map(|s| s.ok && s.update_available && s.release.is_some())
            .unwrap_or(false);

        let tg_current = if self.pages.tg.state.version.is_empty() {
            if self.pages.tg.state.installed {
                "?".to_string()
            } else {
                "не установлен".to_string()
            }
        } else {
            self.pages.tg.state.version.clone()
        };
        let tg_latest = self.pages.tg.latest.clone().unwrap_or_default();
        let tg_avail = self
            .pages
            .tg
            .latest
            .as_ref()
            .map(|latest| {
                !self.pages.tg.state.installed
                    || crate::util::version_cmp(latest, &self.pages.tg.state.version)
                        == std::cmp::Ordering::Greater
            })
            .unwrap_or(false);
        let tg_checked = self.pages.tg.latest.is_some()
            || !self.pages.tg.check_error.is_empty();
        let busy = self.pages.update.running || self.pages.update.all_running;
        let mut do_manager = false;
        let mut do_zapret = false;
        let mut do_tg = false;
        let mut check_all = false;
        let mut update_all = false;
        let mut switch_to: Option<String> = None;
        let mut rename_copy: Option<(String, String)> = None;
        let mut clean_backups = false;
        let mut add_copy_folder = false;

        w::card(ui, &p, "Установленные версии", |ui| {
            w::small(
                ui,
                &p,
                "Все компоненты в одном месте. «Проверить всё» обновляет данные о версиях, затем можно обновить по отдельности или всё сразу.",
            );
            ui.add_space(6.0);
            if version_row(
                ui,
                &p,
                "Zapret Manager",
                &manager_current,
                if manager_latest.is_empty() { "—" } else { &manager_latest },
                &if manager_avail {
                    "доступно обновление".to_string()
                } else if manager_ok {
                    "актуально".to_string()
                } else {
                    "не проверялось".to_string()
                },
                if manager_avail { p.warn } else { p.text_muted },
                if manager_avail { Some("Обновить") } else { None },
                !busy,
            ) {
                do_manager = true;
            }
            if version_row(
                ui,
                &p,
                "zapret (Flowseal)",
                &zapret_current,
                if zapret_latest.is_empty() { "—" } else { &zapret_latest },
                &if zapret_avail {
                    "доступно обновление".to_string()
                } else if zapret_ok {
                    "актуально".to_string()
                } else {
                    "не проверялось".to_string()
                },
                if zapret_avail { p.warn } else { p.text_muted },
                if zapret_avail { Some("Обновить") } else { None },
                !busy,
            ) {
                do_zapret = true;
            }
            if version_row(
                ui,
                &p,
                "TG WS Proxy",
                &tg_current,
                if tg_latest.is_empty() { "—" } else { &tg_latest },
                &if tg_avail {
                    if self.pages.tg.state.installed {
                        "доступно обновление".to_string()
                    } else {
                        "не установлен".to_string()
                    }
                } else if tg_checked {
                    "актуально".to_string()
                } else {
                    "не проверялось".to_string()
                },
                if tg_avail { p.warn } else { p.text_muted },
                if tg_avail {
                    Some(if self.pages.tg.state.installed {
                        "Обновить"
                    } else {
                        "Установить"
                    })
                } else {
                    None
                },
                !busy,
            ) {
                do_tg = true;
            }
            // Копии zapret на диске: переключение без повторного скачивания.
            ui.add_space(10.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Копии zapret на диске")
                        .size(12.5)
                        .color(p.text_dim),
                );
                if ui
                    .add_enabled(!busy, egui::Button::new("Добавить папку…"))
                    .clicked()
                {
                    add_copy_folder = true;
                }
            });
            if self.pages.update.copies.is_empty() {
                w::muted(ui, &p, "Другие копии не найдены.");
            }
            for copy in &self.pages.update.copies {
                let is_current = copy.root.eq_ignore_ascii_case(&self.install.root);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(copy.label())
                            .size(12.0)
                            .color(if is_current { p.success } else { p.text }),
                    );
                    ui.label(
                        RichText::new(&copy.root)
                            .size(11.0)
                            .color(p.text_muted),
                    );
                    if is_current {
                        w::muted(ui, &p, "текущая");
                    } else if ui
                        .add_enabled(!busy, egui::Button::new("Переключиться"))
                        .clicked()
                    {
                        switch_to = Some(copy.root.clone());
                    }
                    // Имя папки не совпадает с версией — предлагаем привести к виду
                    // `zapret-discord-youtube-<версия>`, чтобы копии различались.
                    let target = crate::engine::install::versioned_folder_name(&copy.version);
                    let current_name = std::path::Path::new(&copy.root)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if let Some(target) = target {
                        if !current_name.eq_ignore_ascii_case(&target)
                            && current_name.to_lowercase().starts_with("zapret-discord-youtube")
                            && ui
                                .add_enabled(!busy, egui::Button::new("Переименовать"))
                                .clicked()
                        {
                            rename_copy = Some((copy.root.clone(), copy.version.clone()));
                        }
                    }
                });
            }
            let backup_count = ops::backups(&self.install.root).len();
            if backup_count > 0 {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Резервных копий обновления: {}",
                            backup_count
                        ))
                        .size(11.0)
                        .color(p.text_muted),
                    );
                    if ui
                        .add_enabled(!busy, egui::Button::new("Очистить старые"))
                        .clicked()
                    {
                        clean_backups = true;
                    }
                });
            }
            ui.add_space(8.0);
            if self.pages.update.all_running {
                w::progress_bar(ui, &p, self.pages.update.progress as f32 / 100.0);
                w::muted(ui, &p, &self.pages.update.stage);
            } else if !self.pages.update.hint.is_empty() {
                w::muted(ui, &p, &self.pages.update.hint);
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Проверить всё"))
                    .clicked()
                {
                    check_all = true;
                }
                if (manager_avail || zapret_avail || tg_avail)
                    && ui
                        .add_enabled(!busy, egui::Button::new("Обновить всё"))
                        .clicked()
                {
                    update_all = true;
                }
            });
            if !self.pages.tg.check_error.is_empty() {
                w::muted(ui, &p, &format!("TG WS Proxy: {}", self.pages.tg.check_error));
            }
        });

        if check_all {
            self.check_updates();
        }
        if do_manager {
            self.apply_self_update();
        }
        if do_zapret {
            if let Some(release) = self
                .update_state
                .as_ref()
                .and_then(|s| s.release.clone())
            {
                let options = self.pages.update.options.clone();
                self.install_update(release, options);
            }
        }
        if do_tg {
            if let Some(tag) = self.pages.tg.latest.clone() {
                let dir = crate::engine::tgproxy::dir_or_default(&self.ini);
                self.install_tg(tag, dir);
            }
        }
        if update_all {
            self.start_all_updates();
        }
        if let Some(root) = switch_to {
            self.switch_zapret_copy(root);
        }
        if clean_backups {
            let root = self.install.root.clone();
            self.spawn_bg(move |tx| {
                let (freed, removed) = ops::prune_backups(&root, 1);
                let message = if removed == 0 {
                    "Лишних резервных копий нет.".to_string()
                } else {
                    format!(
                        "Удалено резервных копий: {}, освобождено {}.",
                        removed,
                        crate::util::format_size(freed)
                    )
                };
                let _ = tx.send(crate::ui::app::Msg::Notify(message, LogLevel::Ok));
            });
            self.pages.update.copies_at = None;
        }
        if let Some((root, version)) = rename_copy {
            self.rename_zapret_folder(root, version);
        }
        if add_copy_folder {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("Выберите папку zapret (где лежит service.bat)")
                .pick_folder()
            {
                match crate::engine::install::ZapretInstall::resolve_valid_dir(&dir) {
                    Some(valid) => {
                        self.switch_zapret_copy(valid.to_string_lossy().to_string());
                    }
                    None => self.notify(
                        "В выбранной папке нет service.bat и bin\\winws.exe / bin\\winws2.exe.",
                        LogLevel::Error,
                    ),
                }
            }
        }
    }

    /// Привести имя папки к `zapret-discord-youtube-<версия>`.
    pub(crate) fn rename_zapret_folder(&mut self, root: String, version: String) {
        let Some(target) = crate::engine::install::versioned_folder_name(&version) else {
            self.notify(
                "Версия не определена — переименовывать некуда.",
                LogLevel::Warn,
            );
            return;
        };
        let current_name = std::path::Path::new(&root)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if current_name.eq_ignore_ascii_case(&target) {
            self.notify("Имя папки уже соответствует версии.", LogLevel::Info);
            return;
        }
        let snap = crate::engine::service::query("zapret");
        let service_here = snap.installed
            && crate::engine::install::ZapretInstall::service_root_from_registry()
                .map(|r| r.eq_ignore_ascii_case(&root))
                .unwrap_or(false);
        let strategy = snap.strategy.clone();
        let service_running = snap.status == "работает";
        let is_current = root.eq_ignore_ascii_case(&self.install.root);
        let mut body = format!(
            "Папка «{}» будет переименована в «{}».",
            current_name, target
        );
        if service_here {
            body.push_str(" Служба zapret будет на время остановлена и переустановлена с новым путём.");
        }
        body.push_str("\n\nПуть в настройках обновится автоматически.");
        let action = move |app: &mut App| {
            app.start_rename_zapret_folder(root, version, service_here, service_running, strategy);
        };
        if is_current {
            self.confirm("Переименовать папку zapret?", &body, "Переименовать", false, action);
        } else {
            action(self);
        }
    }

    /// После обновления привести имя папки к установленной версии.
    ///
    /// Папка обновляется на месте, поэтому без переименования она остаётся
    /// `...-1.10.4` даже с zapret 2.0.0 внутри. Если переименование невозможно
    /// (менеджер внутри папки, имя занято), просто предупреждаем.
    pub(crate) fn auto_rename_after_update(&mut self) {
        if !self.install.is_valid() || self.install.version.is_empty() {
            return;
        }
        let Some(target) = crate::engine::install::versioned_folder_name(&self.install.version)
        else {
            return;
        };
        let current_name = std::path::Path::new(&self.install.root)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if current_name.eq_ignore_ascii_case(&target) {
            return;
        }
        let snap = crate::engine::service::query("zapret");
        let service_here = snap.installed
            && crate::engine::install::ZapretInstall::service_root_from_registry()
                .map(|r| r.eq_ignore_ascii_case(&self.install.root))
                .unwrap_or(false);
        self.start_rename_zapret_folder(
            self.install.root.clone(),
            self.install.version.clone(),
            service_here,
            snap.status == "работает",
            snap.strategy.clone(),
        );
    }

    /// Фоновая часть переименования: остановить службу/bypass, переименовать,
    /// при необходимости переустановить службу и переключить Root.
    fn start_rename_zapret_folder(
        &mut self,
        root: String,
        version: String,
        service_here: bool,
        service_running: bool,
        strategy: String,
    ) {
        self.spawn_bg(move |tx| {
            let ops = ZapretOps::new(crate::engine::install::ZapretInstall::new(&root));
            if service_here {
                let _ = crate::engine::service::stop("zapret");
                let _ = ops::wait_service("zapret", "остановлена", std::time::Duration::from_secs(15));
            }
            ops.kill_winws();
            std::thread::sleep(std::time::Duration::from_millis(400));
            match crate::engine::install::rename_to_version(&root, &version) {
                Ok(new_root) => {
                    let mut message = format!("Папка zapret переименована: {}", new_root);
                    if service_here {
                        let install = crate::engine::install::ZapretInstall::new(&new_root);
                        let ops2 = ZapretOps::new(install.clone());
                        let target = install
                            .find_strategy(&strategy)
                            .cloned()
                            .or_else(|| install.default_strategy().cloned());
                        match target.map(|s| ops2.install_service(&s)) {
                            Some(Ok(text)) => {
                                message.push_str(&format!(" {}", text));
                                // Служба была остановлена пользователем — не
                                // запускаем её самовольно после переименования.
                                if !service_running {
                                    let _ = crate::engine::service::stop("zapret");
                                    message.push_str(" Служба остановлена (как была).");
                                }
                            }
                            Some(Err(e)) => message.push_str(&format!(
                                " Служба не переустановлена: {}",
                                e
                            )),
                            None => message.push_str(
                                " Служба не переустановлена: стратегии не найдены.",
                            ),
                        }
                    }
                    let _ = tx.send(crate::ui::app::Msg::RootChanged(new_root));
                    let _ = tx.send(crate::ui::app::Msg::Notify(message, LogLevel::Ok));
                }
                Err(e) => {
                    // Служба была остановлена ради переименования — вернуть.
                    if service_here && service_running {
                        let _ = crate::engine::service::start("zapret");
                    }
                    let _ = tx.send(crate::ui::app::Msg::Notify(
                        format!("Переименование не выполнено: {}", e),
                        LogLevel::Warn,
                    ));
                }
            }
        });
    }

    /// Переключить менеджер на другую уже установленную копию zapret.
    fn switch_zapret_copy(&mut self, root: String) {
        if root.eq_ignore_ascii_case(&self.install.root) {
            return;
        }
        let old = self.install.root.clone();
        // Служба была установлена из старой копии? Тогда после переключения
        // предложим переустановить её на новую — иначе автозапуск останется
        // на прежней версии.
        let service_old = crate::engine::service::query("zapret").installed
            && crate::engine::install::ZapretInstall::service_root_from_registry()
                .map(|r| r.eq_ignore_ascii_case(&old))
                .unwrap_or(false);
        self.set_root(&root);
        self.refresh_zapret_copies();
        // Версия установки изменилась — старый результат проверки обновлений
        // больше не актуален.
        self.update_state = None;
        let mut message = format!("Переключились на «{}».", self.install.root);
        if self.ops.service_points_elsewhere() || self.ops.service_path_missing() {
            message.push_str(
                " Служба zapret осталась от прежней папки — переустановите её на странице «Обзор».",
            );
        }
        if old.to_lowercase() != self.install.root.to_lowercase() {
            log::info(format!("Смена копии zapret: {} → {}", old, self.install.root));
        }
        self.notify(message, LogLevel::Ok);
        if service_old {
            if let Some(strategy) = self.pick_strategy() {
                self.confirm(
                    "Переустановить службу?",
                    &format!(
                        "Служба zapret запускает прежнюю копию. Переустановить её на «{}» со стратегией «{}»?",
                        self.install.root, strategy.name
                    ),
                    "Переустановить",
                    false,
                    move |app| app.install_service(strategy.clone()),
                );
            }
        }
        self.check_updates();
    }

    pub(crate) fn refresh_zapret_copies(&mut self) {
        let mut copies = crate::engine::install::installed_copies(&self.install.root);
        // Плюс папки, которые пользователь уже выбирал вручную (могут быть на
        // другом диске и не попадать в автопоиск).
        for known in self.ini.get("KnownRoots", "").split(';') {
            let known = known.trim();
            if known.is_empty()
                || copies
                    .iter()
                    .any(|c| c.root.eq_ignore_ascii_case(known))
            {
                continue;
            }
            let inst = crate::engine::install::ZapretInstall::new(known);
            if inst.is_valid() {
                copies.push(crate::engine::install::InstalledCopy {
                    root: inst.root.clone(),
                    version: inst.version.clone(),
                    core: inst.core,
                });
            }
        }
        copies.sort_by(|a, b| {
            crate::util::version_cmp(&b.version, &a.version)
                .then_with(|| a.root.to_lowercase().cmp(&b.root.to_lowercase()))
        });
        self.pages.update.copies = copies;
        self.pages.update.copies_at = Some(std::time::Instant::now());
    }

    pub(crate) fn page_update(&mut self, ui: &mut Ui) {
        let p = self.p;
        let stale = self
            .pages
            .update
            .copies_at
            .map(|t| t.elapsed() > std::time::Duration::from_secs(10))
            .unwrap_or(true);
        if stale {
            self.refresh_zapret_copies();
        }

        self.versions_card(ui);

        let release = self
            .update_state
            .as_ref()
            .and_then(|s| s.release.clone());
        let update_available = self
            .update_state
            .as_ref()
            .map(|s| s.ok && (s.update_available || s.local_unknown))
            .unwrap_or(false);
        let skipped = self
            .update_state
            .as_ref()
            .map(|s| s.skipped.clone())
            .unwrap_or_default();
        w::card(ui, &p, "Доступное обновление", |ui| {
            if !skipped.is_empty() {
                w::muted(
                    ui,
                    &p,
                    &format!(
                        "Новее есть {}, но это тестовые сборки (prerelease) — менеджер предлагает только стабильные релизы.",
                        skipped.join(", ")
                    ),
                );
                ui.add_space(6.0);
            }
            if let Some(rel) = &release {
                let title = if rel.name.is_empty() {
                    rel.tag.clone()
                } else {
                    rel.name.clone()
                };
                ui.label(RichText::new(title).size(15.0).strong().color(p.text));
                if self.install.is_valid() && rel.core() != self.install.core {
                    ui.label(
                        RichText::new(format!(
                            "Это обновление сменит ядро: {} → {} ({}). Служба будет пересоздана уже с новым ядром, списки и настройки сохранятся.",
                            self.install.core.label(),
                            rel.core().label(),
                            rel.core().exe_name()
                        ))
                        .size(11.5)
                        .color(p.warn),
                    );
                }
                if !rel.published.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "Опубликовано: {}",
                            format_published(&rel.published)
                        ))
                        .size(11.5)
                        .color(p.text_muted),
                    );
                }
                ui.add_space(6.0);
                let notes = rel.clean_body();
                if !self.pages.update.notes.is_empty() && self.pages.update.notes != notes {
                    // оставляем актуальные заметки
                }
                let mut notes_text = if notes.is_empty() {
                    "Описание изменений недоступно.".to_string()
                } else {
                    notes
                };
                egui::Frame::NONE
                    .fill(p.editor)
                    .stroke(egui::Stroke::new(1.0_f32, p.border))
                    .corner_radius(egui::CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut notes_text)
                                    .desired_width(f32::INFINITY)
                                    .font(egui::TextStyle::Small)
                                    .interactive(false),
                            );
                        });
                    });
                ui.add_space(8.0);
                w::toggle_row(
                    ui,
                    &p,
                    "Создать резервную копию",
                    "Перед установкой сохранить текущую папку zapret рядом",
                    &mut self.pages.update.options.create_backup,
                );
                w::toggle_row(
                    ui,
                    &p,
                    "Перезапустить ускорение после обновления",
                    "",
                    &mut self.pages.update.options.restart_after,
                );
                w::toggle_row(
                    ui,
                    &p,
                    "Обновлять официальные списки",
                    "выкл. — останутся ваши list-general / list-google / list-exclude",
                    &mut self.pages.update.options.update_official_lists,
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let install_label = if update_available {
                        "Скачать и установить"
                    } else {
                        "Переустановить версию"
                    };
                    if w::primary(ui, &p, install_label).clicked() {
                        let release = rel.clone();
                        let options = self.pages.update.options.clone();
                        self.confirm(
                            "Обновить zapret?",
                            &format!(
                                "Будет скачана и установлена версия {} с официального репозитория Flowseal. Ваши пользовательские списки, IP-лист и настройки сохранятся.\n\nВо время обновления ускорение будет остановлено.",
                                release.tag
                            ),
                            "Обновить",
                            false,
                            move |app| app.install_update(release.clone(), options.clone()),
                        );
                    }
                    if w::ghost(ui, &p, "Страница релиза").clicked() && !rel.html_url.is_empty() {
                        crate::engine::sys::open_url(&rel.html_url);
                    }
                });
                if self.pages.update.running {
                    w::progress_bar(ui, &p, self.pages.update.progress as f32 / 100.0);
                }
                if !self.pages.update.hint.is_empty() {
                    w::muted(ui, &p, &self.pages.update.hint);
                }
            } else {
                let text = match &self.update_state {
                    Some(res) if !res.ok => format!("Не удалось проверить обновления: {}", res.error),
                    Some(res) if !res.update_available => {
                        format!("У вас последняя версия {}.", res.local_version)
                    }
                    _ => "Проверяем…".to_string(),
                };
                ui.label(RichText::new(text).size(12.5).color(p.text_dim));
            }
        });

        let mut side_by_side = self.pages.update.side_by_side;
        let mut version_switch: Option<String> = None;
        let mut version_install: Option<(String, bool)> = None;
        let versions_busy = self.pages.update.running || self.pages.update.all_running;
        w::card(ui, &p, "Версия zapret (сборки Flowseal)", |ui| {
            let busy = versions_busy;
            w::small(
                ui,
                &p,
                "Можно поставить не только последнюю, но и любую другую версию — например, откатиться назад, если в новой что-то сломалось. Списки и настройки сохраняются. Доступны стабильные сборки обоих ядер: 1.x (winws.exe) и 2.x (winws2.exe + Lua); тестовые сборки менеджер не устанавливает.",
            );
            ui.add_space(8.0);
            let names: Vec<String> = self
                .pages
                .update
                .releases
                .iter()
                .map(|r| {
                    if !self.install.version.is_empty() && r.tag == self.install.version {
                        format!("{}   •   установлена", r.tag)
                    } else {
                        r.tag.clone()
                    }
                })
                .collect();
            let selected_tag = self
                .pages
                .update
                .releases
                .get(self.pages.update.selected_release())
                .map(|r| r.tag.clone());
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("release_pick")
                    .selected_text(
                        names
                            .get(self.pages.update.selected_release())
                            .cloned()
                            .unwrap_or_else(|| "Список версий ещё не загружен.".to_string()),
                    )
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        for (i, name) in names.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.pages.update.releases_idx,
                                i,
                                name,
                            );
                        }
                    });
                if w::secondary(ui, &p, "Загрузить список").clicked() {
                    self.spawn_bg(move |tx| {
                        let result = update::list_supported_zapret(20).map(|(kept, skipped)| {
                            if !skipped.is_empty() {
                                crate::engine::log::info(format!(
                                    "Список версий: не показываю неподдерживаемые релизы {}",
                                    skipped.join(", ")
                                ));
                            }
                            kept
                        });
                        let _ = tx.send(Msg::Releases(result));
                    });
                }
            });
            ui.add_space(6.0);
            let selected_copy = selected_tag.as_ref().and_then(|tag| {
                self.pages
                    .update
                    .copies
                    .iter()
                    .find(|c| c.version.eq_ignore_ascii_case(tag))
                    .cloned()
            });
            if let Some(copy) = &selected_copy {
                let is_current = copy.root.eq_ignore_ascii_case(&self.install.root);
                ui.label(
                    RichText::new(if is_current {
                        format!("{} — уже установлена (текущая).", copy.label())
                    } else {
                        format!("{} уже установлена: {}", copy.label(), copy.root)
                    })
                    .size(11.5)
                    .color(if is_current { p.text_muted } else { p.success }),
                );
                if !is_current
                    && ui
                        .add_enabled(!busy, egui::Button::new("Переключиться"))
                        .clicked()
                {
                    version_switch = Some(copy.root.clone());
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Если версии нет на диске:")
                            .size(11.5)
                            .color(p.text_dim),
                    );
                    if w::mode_button(ui, &p, "Рядом (не заменять)", side_by_side).clicked() {
                        side_by_side = true;
                    }
                    if w::mode_button(ui, &p, "Заменить текущую", !side_by_side).clicked() {
                        side_by_side = false;
                    }
                });
                ui.add_space(4.0);
                if let Some(tag) = selected_tag.clone() {
                    let label = if side_by_side {
                        "Установить рядом"
                    } else {
                        let older = !self.install.version.is_empty()
                            && crate::util::version_cmp(&tag, &self.install.version)
                                == std::cmp::Ordering::Less;
                        if older {
                            "Откатиться (заменить текущую)"
                        } else {
                            "Обновить текущую"
                        }
                    };
                    if ui
                        .add_enabled(!busy, egui::Button::new(label))
                        .clicked()
                    {
                        version_install = Some((tag, side_by_side));
                    }
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Или тег вручную:").size(12.0).color(p.text_dim));
                ui.add(
                    egui::TextEdit::singleline(&mut self.pages.update.manual_tag)
                        .desired_width(140.0)
                        .hint_text("1.9.9d"),
                );
                if w::secondary(ui, &p, "Поставить по тегу").clicked() {
                    let tag = self.pages.update.manual_tag.trim().to_string();
                    let valid_tag = !tag.is_empty()
                        && tag
                            .trim_start_matches(['v', 'V'])
                            .chars()
                            .next()
                            .map(|c| c.is_ascii_digit())
                            .unwrap_or(false)
                        && tag
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == 'v' || c == 'V');
                    if !valid_tag {
                        self.notify(format!("Тег выглядит некорректно: {}", tag), LogLevel::Error);
                    } else if tag.eq_ignore_ascii_case(&self.install.version) {
                        self.notify("Эта версия уже установлена.", LogLevel::Warn);
                    } else {
                        self.install_by_tag(tag, side_by_side);
                    }
                }
            });
            if !self.pages.update.hint.is_empty() {
                w::muted(ui, &p, &self.pages.update.hint);
            }
        });

        self.pages.update.side_by_side = side_by_side;
        if let Some(root) = version_switch {
            self.switch_zapret_copy(root);
        }
        if let Some((tag, side)) = version_install {
            self.install_by_tag(tag, side);
        }

        w::card(ui, &p, "Параметры", |ui| {
            let mut check = self.ini.get_bool("CheckUpdatesOnStartup", true);
            if w::toggle_row(
                ui,
                &p,
                "Проверять обновления при запуске менеджера",
                "Запрос к GitHub при каждом старте программы",
                &mut check,
            ) {
                self.ini.set_bool("CheckUpdatesOnStartup", check);
                let _ = self.ini.save();
            }
        });
    }

    pub(crate) fn install_update(&mut self, release: update::Release, options: UpdateOptions) {
        // Такая версия уже может лежать рядом — тогда предлагаем переключиться
        // на неё вместо повторного скачивания и новой резервной копии.
        self.refresh_zapret_copies();
        let existing = self
            .pages
            .update
            .copies
            .iter()
            .find(|c| {
                c.version.eq_ignore_ascii_case(&release.tag)
                    && c.core == release.core()
                    && !c.root.eq_ignore_ascii_case(&self.install.root)
            })
            .cloned();
        if let Some(copy) = existing {
            self.confirm(
                "Версия уже установлена",
                &format!(
                    "На диске уже есть {} в папке {}.\n\nПереключиться на неё без скачивания? «Отмена» — ничего не менять.",
                    copy.label(),
                    copy.root
                ),
                "Переключиться",
                false,
                move |app| app.switch_zapret_copy(copy.root.clone()),
            );
            return;
        }
        let install = self.install.clone();
        self.pages.update.running = true;
        self.pages.update.progress = 0;
        self.spawn_bg(move |tx| {
            let tx2 = tx.clone();
            let result = update::update_now(&install, &release, &options, |percent, stage| {
                let _ = tx2.send(Msg::Progress("update", percent, stage.to_string()));
            });
            let _ = tx.send(Msg::UpdateDone(result));
        });
    }

    /// Запустить все доступные обновления: zapret, TG WS Proxy, затем менеджер.
    pub(crate) fn start_all_updates(&mut self) {
        if self.pages.update.all_running {
            return;
        }
        let zapret = self
            .update_state
            .as_ref()
            .filter(|s| s.ok && s.update_available && s.release.is_some())
            .and_then(|s| s.release.clone());
        let tg = self.pages.tg.latest.clone().filter(|latest| {
            !self.pages.tg.state.installed
                || crate::util::version_cmp(latest, &self.pages.tg.state.version)
                    == std::cmp::Ordering::Greater
        });
        let self_update = self
            .self_update
            .as_ref()
            .map(|i| i.ok && i.available)
            .unwrap_or(false);
        if zapret.is_none() && tg.is_none() && !self_update {
            self.notify("Обновлений нет — всё актуально.", LogLevel::Info);
            return;
        }
        self.pages.update.all_running = true;
        self.pages.update.all_pending = 0;
        self.pages.update.all_self = self_update;
        if let Some(release) = zapret {
            self.pages.update.all_pending += 1;
            let options = self.pages.update.options.clone();
            self.install_update(release, options);
        }
        if let Some(tag) = tg {
            self.pages.update.all_pending += 1;
            let dir = crate::engine::tgproxy::dir_or_default(&self.ini);
            self.install_tg(tag, dir);
        }
        if self.pages.update.all_pending == 0 {
            self.pages.update.all_running = false;
            if self.pages.update.all_self {
                self.pages.update.all_self = false;
                self.apply_self_update();
            } else {
                self.notify("Все доступные обновления установлены.", LogLevel::Ok);
            }
        }
    }

    /// Вызывается после завершения одного из обновлений.
    pub(crate) fn all_update_step(&mut self) {
        if !self.pages.update.all_running {
            return;
        }
        self.pages.update.all_pending = self.pages.update.all_pending.saturating_sub(1);
        if self.pages.update.all_pending > 0 {
            self.pages.update.stage = format!(
                "Обновление: осталось {}…",
                self.pages.update.all_pending
            );
            return;
        }
        self.pages.update.all_running = false;
        if self.pages.update.all_self {
            self.pages.update.all_self = false;
            self.notify("Компоненты обновлены. Обновляю менеджер…", LogLevel::Ok);
            self.apply_self_update();
        } else {
            self.notify("Все доступные обновления установлены.", LogLevel::Ok);
        }
    }

    fn install_by_tag(&mut self, tag: String, side_by_side: bool) {
        let current = self.install.version.clone();
        // Ручной тег тоже проверяем: 2.x и prerelease не ставим.
        let probe = update::Release {
            tag: tag.clone(),
            ..Default::default()
        };
        if let Some(reason) = probe.unsupported_reason() {
            self.notify(format!("Не устанавливаю: {}", reason), LogLevel::Warn);
            return;
        }
        // Версия уже лежит на диске — предлагаем переключиться, а не качать.
        self.refresh_zapret_copies();
        if let Some(copy) = self
            .pages
            .update
            .copies
            .iter()
            .find(|c| c.version.eq_ignore_ascii_case(&tag))
            .cloned()
        {
            if copy.root.eq_ignore_ascii_case(&self.install.root) {
                self.notify(format!("Версия {} — текущая.", tag), LogLevel::Info);
            } else {
                self.confirm(
                    "Версия уже установлена",
                    &format!(
                        "На диске уже есть {} в папке {}.\n\nПереключиться на неё без скачивания?",
                        copy.label(),
                        copy.root
                    ),
                    "Переключиться",
                    false,
                    move |app| app.switch_zapret_copy(copy.root.clone()),
                );
            }
            return;
        }
        let older = !current.is_empty()
            && crate::util::version_cmp(&tag, &current) == std::cmp::Ordering::Less;
        if side_by_side {
            self.confirm(
                "Установить версию рядом?",
                &format!(
                    "Сборка {} будет скачана и установлена отдельной папкой рядом с текущей ({}).\n\nТекущая версия не меняется, менеджер переключится на новую. Списки, IP-лист и настройки сохраняются.",
                    tag, self.install.root
                ),
                "Установить рядом",
                false,
                move |app| app.install_side_by_side_tag(tag.clone()),
            );
        } else {
            self.confirm(
                if older {
                    "Откатиться на версию?"
                } else {
                    "Обновить zapret?"
                },
                &format!(
                    "Будет скачана и установлена сборка {} в текущую папку ({}). Списки, IP-лист и настройки сохраняются, ускорение на время установки останавливается.{}",
                    tag,
                    self.install.root,
                    if older {
                        format!("\n\nЭто более старая версия, чем установленная {}.", current)
                    } else {
                        String::new()
                    }
                ),
                if older { "Откатиться" } else { "Обновить" },
                false,
                move |app| app.update_current_by_tag(tag.clone()),
            );
        }
    }

    /// Скачать версию и поставить её отдельной папкой рядом с текущей.
    fn install_side_by_side_tag(&mut self, tag: String) {
        let Some(parent) = std::path::Path::new(&self.install.root)
            .parent()
            .map(|p| p.to_path_buf())
        else {
            self.notify(
                "Сначала укажите папку zapret — рядом с чем ставить новую версию.",
                LogLevel::Error,
            );
            return;
        };
        let expected = parent.join(format!("zapret-discord-youtube-{}", tag));
        if expected.exists() {
            self.notify(
                format!(
                    "Папка {} уже существует — выберите её в «Копиях zapret на диске» и нажмите «Переключиться».",
                    expected.display()
                ),
                LogLevel::Warn,
            );
            return;
        }
        self.pages.update.running = true;
        self.pages.update.progress = 0;
        self.pages.update.stage = format!("Установка {} рядом с текущей…", tag);
        self.spawn_bg(move |tx| {
            let tx2 = tx.clone();
            let result = update::release_by_tag(update::ZAPRET_REPO, &tag).and_then(|rel| {
                update::install_fresh(&rel, &parent, |percent, stage| {
                    let _ = tx2.send(Msg::Progress("update", percent, stage.to_string()));
                })
            });
            match result {
                Ok(install) => {
                    let message = format!("Версия {} установлена рядом: {}", tag, install.root);
                    let _ = tx.send(Msg::Installed(Box::new(install)));
                    let _ = tx.send(Msg::UpdateDone(Ok(message)));
                }
                Err(e) => {
                    let _ = tx.send(Msg::UpdateDone(Err(e)));
                }
            }
        });
    }

    /// Скачать версию и заменить ею текущую папку.
    fn update_current_by_tag(&mut self, tag: String) {
        let install = self.install.clone();
        let options = self.pages.update.options.clone();
        self.pages.update.running = true;
        self.spawn_bg(move |tx| {
            let tx2 = tx.clone();
            let result = update::release_by_tag(update::ZAPRET_REPO, &tag).and_then(|rel| {
                update::update_now(&install, &rel, &options, |percent, stage| {
                    let _ = tx2.send(Msg::Progress("update", percent, stage.to_string()));
                })
            });
            let _ = tx.send(Msg::UpdateDone(result));
        });
    }

    pub(crate) fn fresh_install(&mut self, parent: std::path::PathBuf) {
        self.pages.update.running = true;
        self.pages.update.progress = 0;
        self.pages.update.stage = "Получение информации о релизе…".to_string();
        self.spawn_bg(move |tx| {
            let tx2 = tx.clone();
            let result = update::latest_supported_zapret().and_then(|(release, _skipped)| {
                update::install_fresh(&release, &parent, |percent, stage| {
                    let _ = tx2.send(Msg::Progress("update", percent, stage.to_string()));
                })
            });
            match result {
                Ok(install) => {
                    let _ = tx.send(Msg::Installed(Box::new(install)));
                }
                Err(e) => {
                    let _ = tx.send(Msg::UpdateDone(Err(e)));
                }
            }
        });
    }

    pub(crate) fn apply_self_update(&mut self) {
        if !self.op_guard("Обновление менеджера") {
            return;
        }
        if self.pages.lists.dirty {
            self.notify(
                "В редакторе списков есть несохранённые изменения — сохраните их: после обновления менеджер перезапустится.",
                LogLevel::Warn,
            );
            return;
        }
        let Some(info) = self.self_update.clone() else {
            return;
        };
        self.pages.update.running = true;
        self.pages.update.hint = "Скачивание обновления менеджера…".to_string();
        self.spawn_bg(move |tx| {
            let result = update::self_apply(&info);
            let _ = tx.send(Msg::SelfApplyDone(result));
        });
    }
}

impl crate::ui::app::UpdatePageState {
    pub(crate) fn selected_release(&self) -> usize {
        self.releases_idx.min(self.releases.len().saturating_sub(1))
    }
}

#[allow(clippy::too_many_arguments)]
fn version_row(
    ui: &mut Ui,
    p: &crate::ui::theme::Palette,
    name: &str,
    current: &str,
    latest: &str,
    status: &str,
    status_color: egui::Color32,
    action: Option<&str>,
    enabled: bool,
) -> bool {
    let mut clicked = false;
    egui::Frame::NONE
        .fill(p.editor)
        .stroke(egui::Stroke::new(1.0_f32, p.border))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [150.0, 18.0],
                    egui::Label::new(RichText::new(name).size(12.5).strong().color(p.text)),
                );
                ui.add_sized(
                    [90.0, 18.0],
                    egui::Label::new(
                        RichText::new(format!("сейчас {}", current))
                            .size(11.5)
                            .color(p.text_dim),
                    ),
                );
                ui.add_sized(
                    [90.0, 18.0],
                    egui::Label::new(
                        RichText::new(format!("доступно {}", latest))
                            .size(11.5)
                            .color(p.text_muted),
                    ),
                );
                if let Some(label) = action {
                    if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                        clicked = true;
                    }
                }
            });
            ui.label(RichText::new(status).size(11.0).color(status_color));
        });
    ui.add_space(4.0);
    clicked
}

fn format_published(raw: &str) -> String {
    let bytes = raw.as_bytes();
    if raw.len() >= 16 && bytes.get(4) == Some(&b'-') {
        let year = &raw[0..4];
        let month = &raw[5..7];
        let day = &raw[8..10];
        let time = &raw[11..16];
        return format!("{}.{}.{} {}", day, month, year, time);
    }
    raw.to_string()
}