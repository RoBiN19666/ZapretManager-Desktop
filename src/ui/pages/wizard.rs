//! Мастер первой настройки (модальное окно).

use eframe::egui::{self, RichText};

use crate::engine::autostart;
use crate::engine::config::Ini;
use crate::engine::install::{StrategyDef, ZapretInstall};
use crate::engine::log::LogLevel;
use crate::engine::ops::ZapretOps;
use crate::engine::secure;
use crate::engine::tester::{self, TesterOptions};
use crate::engine::tgsource;
use crate::engine::{paths, tgproxy, update};

use crate::ui::app::{App, Msg, SetupPreset, WizardState};
use crate::ui::widgets as w;

const WIZARD_TIPS: &[&str] = &[
    "Тест стратегий выполняет реальные подключения — это может занять несколько минут.",
    "Не закрывайте приложение во время теста: установка продолжится, но прогресс может пропасть.",
    "Тихий режим TG WS Proxy может скачивать Python и зависимости — это самый долгий этап.",
    "Служба ставится только в защищённую папку; если папка не подходит, мастер покажет предупреждение.",
    "Если тест долго стоит на одной стратегии, подождите: таймаут проверки — несколько секунд.",
    "«Роскошный максимум» после теста включит сторож сайтов и автозапуск.",
];

impl App {
    pub(crate) fn open_wizard(&mut self) {
        if self.pages.wizard.is_some() {
            return;
        }
        // Служба и автозапуск работают с повышенными правами, поэтому по
        // умолчанию ставим в Program Files. Пользовательскую папку оставляем
        // только для ограниченного режима, где служба всё равно недоступна.
        let default_zapret = default_zapret_dir();
        let default_tg = tgproxy::default_dir().to_string_lossy().to_string();
        let saved = self.ini.get_bool("WizardStarted", false);
        let mut zapret_dir = self.ini.get("WizardZapretDir", "");
        if zapret_dir.trim().is_empty() {
            zapret_dir = default_zapret.clone();
        }
        let mut tg_dir = self.ini.get("WizardTgDir", "");
        if tg_dir.trim().is_empty() {
            tg_dir = default_tg.clone();
        }
        let mut install_zapret = if saved {
            self.ini
                .get_bool("WizardInstallZapret", !self.install.is_valid())
        } else {
            !self.install.is_valid()
        };
        let mut install_tg = if saved {
            self.ini
                .get_bool("WizardInstallTg", !self.pages.tg.state.installed)
        } else {
            !self.pages.tg.state.installed
        };
        let mut step = if saved {
            self.ini.get_int("WizardStep", 0).clamp(0, 1) as u8
        } else {
            0
        };
        let mut preset = if saved {
            match self.ini.get("WizardPreset", "").as_str() {
                "luxury" => SetupPreset::Luxury,
                _ => SetupPreset::Basic,
            }
        } else {
            SetupPreset::Basic
        };
        // Состояние могло быть сохранено в ограниченном режиме (или снимком):
        // тогда пути Program Files/LocalAppData не соответствуют текущим правам.
        // Не пропускаем выбор пути с чужими значениями — начинаем с него.
        if saved
            && wizard_scope_mismatch(
                crate::engine::sys::is_admin(),
                &self.ini.get("WizardAdmin", ""),
                &zapret_dir,
                &tg_dir,
            )
        {
            step = 0;
            zapret_dir = default_zapret.clone();
            tg_dir = default_tg.clone();
            install_zapret = !self.install.is_valid();
            install_tg = !self.pages.tg.state.installed;
            preset = SetupPreset::Basic;
        }
        // Мастер требует существующую папку-родителя; создаём её заранее,
        // чтобы значение по умолчанию не приводило к «папка не найдена».
        let _ = std::fs::create_dir_all(&default_zapret);
        let _ = std::fs::create_dir_all(&zapret_dir);
        let warning_path = if install_zapret {
            std::path::Path::new(&zapret_dir)
        } else if self.install.is_valid() {
            std::path::Path::new(&self.install.root)
        } else {
            std::path::Path::new(&zapret_dir)
        };
        let initial_warning = zapret_warning_for(warning_path);
        let mut wizard = WizardState {
            zapret_dir,
            tg_dir,
            install_zapret,
            install_tg,
            zapret_warning: initial_warning,
            step,
            preset,
            stage: String::new(),
            progress: 0,
            running: false,
            started: None,
            error: String::new(),
            done: false,
            saved_signature: String::new(),
        };
        self.save_wizard_state(&mut wizard);
        self.pages.wizard = Some(wizard);
    }

    fn save_wizard_state(&mut self, wizard: &mut WizardState) {
        if wizard.done
            || self.shot.is_some()
            || !self.ini.get("SetupDone", "").trim().is_empty()
        {
            return;
        }
        let preset = match wizard.preset {
            SetupPreset::Basic => "basic",
            SetupPreset::Luxury => "luxury",
        };
        let signature = format!(
            "{}|{}|{}|{}|{}|{}",
            wizard.step,
            wizard.zapret_dir,
            wizard.tg_dir,
            wizard.install_zapret,
            wizard.install_tg,
            preset
        );
        if signature == wizard.saved_signature {
            return;
        }
        self.ini.set_bool("WizardStarted", true);
        self.ini
            .set_bool("WizardAdmin", crate::engine::sys::is_admin());
        self.ini.set("WizardStep", &wizard.step.to_string());
        self.ini.set("WizardZapretDir", &wizard.zapret_dir);
        self.ini.set("WizardTgDir", &wizard.tg_dir);
        self.ini
            .set_bool("WizardInstallZapret", wizard.install_zapret);
        self.ini.set_bool("WizardInstallTg", wizard.install_tg);
        self.ini.set("WizardPreset", preset);
        let _ = self.ini.save();
        wizard.saved_signature = signature;
    }

    fn clear_wizard_state(&mut self) {
        for key in [
            "WizardStarted",
            "WizardAdmin",
            "WizardStep",
            "WizardZapretDir",
            "WizardTgDir",
            "WizardInstallZapret",
            "WizardInstallTg",
            "WizardPreset",
        ] {
            self.ini.set(key, "");
        }
        let _ = self.ini.save();
    }

    pub(crate) fn show_wizard(&mut self, ctx: &egui::Context) {
        let Some(mut wizard) = self.pages.wizard.take() else {
            return;
        };
        let p = self.p;
        let mut close = false;
        let mut install = false;
        let mut picked_root: Option<String> = None;
        // Затемняем и блокируем главное окно, пока мастер открыт.
        egui::Area::new(egui::Id::new("wizard-dim"))
            .order(egui::Order::Middle)
            .fixed_pos(egui::pos2(0.0, 0.0))
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                ui.painter().rect_filled(
                    screen,
                    0.0,
                    egui::Color32::from_black_alpha(160),
                );
                ui.allocate_rect(screen, egui::Sense::click());
            });
        egui::Window::new("Первая настройка Zapret Manager")
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(660.0)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1.0_f32, p.border_strong)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Если zapret уже установлен, просто укажите его папку — перейдёте к выбору пресета. Если нет, можно скачать официальную сборку zapret и TG WS Proxy. Для службы и автозапуска выбирайте защищённую папку, например C:\\Program Files\\ZapretManager\\Zapret. Папку также можно изменить позже в «Настройки» → «Папка zapret».",
                    )
                    .size(12.0)
                    .color(p.text_dim),
                );
                ui.add_space(10.0);
                if wizard.step == 0 {
                // zapret
                ui.label(RichText::new("Ускорение (для Discord и YouTube)").size(13.0).strong().color(p.text));
                let status = if self.install.is_valid() {
                    format!(
                        "Уже установлен: {} (версия {})",
                        self.install.root,
                        if self.install.version.is_empty() {
                            "?"
                        } else {
                            &self.install.version
                        }
                    )
                } else {
                    "Не найден — можно скачать и установить сейчас.".to_string()
                };
                ui.label(
                    RichText::new(status)
                        .size(11.5)
                        .color(if self.install.is_valid() { p.success } else { p.warn }),
                );
                if !wizard.zapret_warning.is_empty() {
                    ui.label(
                        RichText::new(&wizard.zapret_warning)
                            .size(11.0)
                            .color(p.warn),
                    );
                }
                if !wizard.install_zapret
                    && !wizard.running
                    && w::ghost(ui, &p, "Указать уже установленную папку…").clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_title("Выберите папку zapret (где лежит service.bat)")
                        .pick_folder()
                    {
                        if let Some(dir) = ZapretInstall::resolve_valid_dir(&dir) {
                            picked_root = Some(dir.to_string_lossy().to_string());
                        } else {
                            self.notify(
                                "В выбранной папке нет service.bat и bin\\winws.exe",
                                LogLevel::Error,
                            );
                        }
                    }
                }

                let install_label = if self.install.is_valid() {
                    "Скачать и установить новую копию в рекомендуемую папку"
                } else {
                    "Скачать и установить (последняя версия)"
                };
                let was_install = wizard.install_zapret;
                w::toggle_row(ui, &p, install_label, "", &mut wizard.install_zapret);
                if was_install != wizard.install_zapret {
                    let path = if wizard.install_zapret {
                        std::path::Path::new(&wizard.zapret_dir)
                    } else {
                        std::path::Path::new(&self.install.root)
                    };
                    wizard.zapret_warning = zapret_warning_for(path);
                }

                if wizard.install_zapret {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Куда установить (родительская папка):").size(11.5).color(p.text_dim));
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut wizard.zapret_dir)
                                .desired_width(360.0),
                        );
                        if edit.changed() {
                            wizard.zapret_warning = zapret_warning_for(
                                std::path::Path::new(wizard.zapret_dir.trim()),
                            );
                        }
                        if w::ghost(ui, &p, "Обзор…").clicked() {
                            if let Some(dir) = rfd::FileDialog::new()
                                .set_title("Куда установить zapret?")
                                .pick_folder()
                            {
                                wizard.zapret_dir = dir.to_string_lossy().to_string();
                                wizard.zapret_warning = zapret_warning_for(&dir);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if w::ghost(ui, &p, "Рекомендуемая папка").clicked() {
                            wizard.zapret_dir = default_zapret_dir();
                            wizard.zapret_warning = zapret_warning_for(
                                std::path::Path::new(&wizard.zapret_dir),
                            );
                        }
                    });
                    if self.install.is_valid() {
                        ui.label(
                            RichText::new(
                                "Текущая копия останется на месте; новая будет установлена в выбранную папку.",
                            )
                            .size(10.5)
                            .color(p.text_dim),
                        );
                    }
                }
                ui.add_space(8.0);
                // tg
                ui.label(RichText::new("TG WS Proxy (ускорение Telegram через WebSocket)").size(13.0).strong().color(p.text));
                let tg_state = &self.pages.tg.state;
                let tg_status = if tg_state.installed {
                    format!(
                        "Уже установлен: {}{}",
                        tg_state.dir.to_string_lossy(),
                        if tg_state.version.is_empty() {
                            String::new()
                        } else {
                            format!(" (версия {})", tg_state.version)
                        }
                    )
                } else {
                    "Не найден. Прокси слушает 127.0.0.1:1443 и сворачивается в трей.".to_string()
                };
                ui.label(
                    RichText::new(tg_status)
                        .size(11.5)
                        .color(if tg_state.installed { p.success } else { p.warn }),
                );
                if !tg_state.installed {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Куда установить:").size(11.5).color(p.text_dim));
                        ui.add(
                            egui::TextEdit::singleline(&mut wizard.tg_dir)
                                .desired_width(360.0),
                        );
                        if w::ghost(ui, &p, "Обзор…").clicked() {
                            if let Some(dir) = rfd::FileDialog::new()
                                .set_title("Куда установить TG WS Proxy?")
                                .pick_folder()
                            {
                                wizard.tg_dir = dir.to_string_lossy().to_string();
                            }
                        }
                    });
                    w::toggle_row(
                        ui,
                        &p,
                        "Скачать и установить (~21 МБ)",
                        "",
                        &mut wizard.install_tg,
                    );
                }
                } else if wizard.running || wizard.done {
                    let preset_name = match wizard.preset {
                        SetupPreset::Basic => "Базовый минимум",
                        SetupPreset::Luxury => "Роскошный максимум",
                    };
                    ui.label(
                        RichText::new(if wizard.done {
                            "Установка и настройка завершены."
                        } else {
                            "Выполняется установка и настройка…"
                        })
                        .size(17.0)
                        .strong()
                        .color(p.text),
                    );
                    ui.label(
                        RichText::new(format!("Выбранный пресет: {}", preset_name))
                            .size(11.5)
                            .color(p.text_dim),
                    );
                    if wizard.done {
                        if !wizard.stage.is_empty() {
                            ui.label(
                                RichText::new(&wizard.stage)
                                    .size(11.5)
                                    .color(p.text_muted),
                            );
                        }
                    } else {
                        let started = wizard
                            .started
                            .map(|s| s.elapsed().as_secs())
                            .unwrap_or(0);
                        let tip = WIZARD_TIPS[(started / 7) as usize % WIZARD_TIPS.len()];
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Подсказка: {}", tip))
                                .size(11.5)
                                .color(p.accent),
                        );
                        ctx.request_repaint_after(std::time::Duration::from_secs(1));
                    }
                } else {
                    ui.label(
                        RichText::new("Как настроить приложение?")
                            .size(15.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "Выберите пресет — мастер сам прогонит тест стратегий \
                             и применит настройки. Потом всё можно изменить вручную.",
                        )
                        .size(11.5)
                        .color(p.text_dim),
                    );
                    ui.add_space(8.0);
                    ui.selectable_value(
                        &mut wizard.preset,
                        SetupPreset::Basic,
                        "Базовый минимум",
                    );
                    ui.label(
                        RichText::new(
                            "Тест всех стратегий, выбор лучшей и установка службы Windows \
                             с этой стратегией. Больше ничего не включает.",
                        )
                        .size(11.5)
                        .color(p.text_dim),
                    );
                    ui.add_space(6.0);
                    ui.selectable_value(
                        &mut wizard.preset,
                        SetupPreset::Luxury,
                        "Роскошный максимум",
                    );
                    ui.label(
                        RichText::new(
                            "Всё из базового + тихий TG WS Proxy без иконки в трее, \
                             сторож сайтов, автозапуск при входе и запуск свёрнутым в трей.",
                        )
                        .size(11.5)
                        .color(p.text_dim),
                    );
                    ui.add_space(8.0);
                    let zapret_summary = if wizard.install_zapret {
                        format!("{} (будет установлен)", wizard.zapret_dir)
                    } else if self.install.is_valid() {
                        self.install.root.clone()
                    } else {
                        "не устанавливать".to_string()
                    };
                    let tg_state = &self.pages.tg.state;
                    let tg_summary = if tg_state.installed {
                        tg_state.dir.to_string_lossy().to_string()
                    } else if wizard.install_tg {
                        format!("{} (будет установлен)", wizard.tg_dir)
                    } else {
                        "не устанавливать".to_string()
                    };
                    ui.label(
                        RichText::new(format!("zapret: {}", zapret_summary))
                            .size(11.0)
                            .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(format!("TG WS Proxy: {}", tg_summary))
                            .size(11.0)
                            .color(p.text_muted),
                    );
                    if !wizard.zapret_warning.is_empty() {
                        ui.label(
                            RichText::new(&wizard.zapret_warning)
                                .size(11.0)
                                .color(p.warn),
                        );
                    }
                }
                ui.add_space(10.0);
                if wizard.running {
                    w::progress_bar(ui, &p, wizard.progress as f32 / 100.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&wizard.stage)
                                .size(11.5)
                                .color(p.text_muted),
                        );
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(format!("{}%", wizard.progress))
                                        .size(11.5)
                                        .color(p.text_dim),
                                );
                            },
                        );
                    });
                    if let Some(started) = wizard.started {
                        let elapsed = started.elapsed().as_secs();
                        let mut text = format!(
                            "Прошло {:02}:{:02}",
                            elapsed / 60,
                            elapsed % 60
                        );
                        if wizard.progress >= 5 && wizard.progress < 100 {
                            let total = elapsed as f64 * 100.0 / wizard.progress as f64;
                            let remain = (total - elapsed as f64).max(0.0) as u64;
                            text.push_str(&format!(
                                " · осталось ~{:02}:{:02}",
                                remain / 60,
                                remain % 60
                            ));
                        }
                        ui.label(RichText::new(text).size(10.5).color(p.text_dim));
                    }
                }
                if !wizard.error.is_empty() {
                    ui.label(RichText::new(&wizard.error).size(12.0).color(p.danger));
                }
                if wizard.done {
                    ui.label(
                        RichText::new("Готово.")
                            .size(12.5)
                            .color(p.success),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if w::secondary(ui, &p, "Свернуть").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    if wizard.done {
                        if w::primary(ui, &p, "Закрыть").clicked() {
                            close = true;
                        }
                    } else if !wizard.running {
                        if wizard.step == 0 {
                            if w::primary(ui, &p, "Далее").clicked() {
                                wizard.step = 1;
                            }
                        } else {
                            if w::secondary(ui, &p, "Назад").clicked() {
                                wizard.step = 0;
                            }
                            if w::primary(ui, &p, "Установить и настроить").clicked() {
                                install = true;
                            }
                        }
                    }
                });
            });
        self.save_wizard_state(&mut wizard);
        if let Some(root) = picked_root {
            self.set_root(&root);
            wizard.install_zapret = false;
            wizard.zapret_warning = zapret_warning_for(std::path::Path::new(&self.install.root));
            wizard.step = 1;
            self.save_wizard_state(&mut wizard);
            self.pages.wizard = Some(wizard);
            self.notify(
                format!("Папка zapret выбрана: {}", self.install.root),
                LogLevel::Ok,
            );
            return;
        }
        if install {
            wizard.running = true;
            wizard.started = Some(std::time::Instant::now());
            wizard.progress = 0;
            wizard.error.clear();
            wizard.stage = "Получение информации о последней версии zapret…".to_string();
            let install_zapret = wizard.install_zapret;
            let install_tg = wizard.install_tg && !tgproxy::get_state(&self.ini).installed;
            let zapret_dir = wizard.zapret_dir.clone();
            let tg_dir = wizard.tg_dir.clone();
            let preset = wizard.preset;
            let existing = self.install.clone();
            if install_zapret {
                // Проверяем путь до скачивания: иначе ошибку («нет прав»,
                // «папки нет») пользователь увидит только после загрузки архива.
                let path = std::path::PathBuf::from(zapret_dir.trim());
                if zapret_dir.trim().is_empty() || !path.is_absolute() {
                    wizard.running = false;
                    wizard.stage.clear();
                    wizard.error =
                        "Укажите полный путь к папке, например C:\\Program Files\\ZapretManager\\Zapret."
                            .to_string();
                    self.save_wizard_state(&mut wizard);
                    self.pages.wizard = Some(wizard);
                    ctx.request_repaint();
                    return;
                }
                if !path.is_dir() {
                    if let Err(e) = std::fs::create_dir_all(&path) {
                        wizard.running = false;
                        wizard.stage.clear();
                        wizard.error =
                            format!("Не удалось создать {}: {}", zapret_dir, e);
                        self.save_wizard_state(&mut wizard);
                        self.pages.wizard = Some(wizard);
                        ctx.request_repaint();
                        return;
                    }
                }
                let probe = path.join(".zapret-write-test");
                match std::fs::write(&probe, b"ok") {
                    Ok(()) => {
                        let _ = std::fs::remove_file(&probe);
                    }
                    Err(e) => {
                        wizard.running = false;
                        wizard.stage.clear();
                        wizard.error = format!("Нет прав на запись в {}: {}", zapret_dir, e);
                        self.save_wizard_state(&mut wizard);
                        self.pages.wizard = Some(wizard);
                        ctx.request_repaint();
                        return;
                    }
                }
            }
            self.pages.wizard = Some(wizard);
            self.spawn_bg(move |tx| {
                let mut errors: Vec<String> = Vec::new();
                let mut warnings: Vec<String> = Vec::new();
                let mut ini = Ini::load(&paths::config_path());
                let mut result_install: Option<ZapretInstall> = if !install_zapret && existing.is_valid() {
                    Some(existing)
                } else {
                    None
                };
                // Общий прогресс: установка zapret 0–45 %, установка TG 45–60 %,
                // тест/служба/тихий режим — оставшиеся 60–100 %.
                let zapret_span = if install_zapret { 45 } else { 0 };
                let tg_span = if install_tg { 15 } else { 0 };
                let preset_offset = zapret_span + tg_span;

                if install_zapret {
                    let parent = std::path::PathBuf::from(&zapret_dir);
                    // Только поддерживаемое ядро 1.x: 2.x и тестовые сборки
                    // мастер не ставит (см. update::latest_supported_zapret).
                    match update::latest_supported_zapret().and_then(|(release, _skipped)| {
                        update::install_fresh(&release, &parent, |percent, stage| {
                            let pct = percent * zapret_span / 100;
                            let _ = tx.send(Msg::Progress("wizard", pct, stage.to_string()));
                        })
                    }) {
                        Ok(install) => {
                            let _ = tx.send(Msg::Installed(Box::new(install.clone())));
                            result_install = Some(install);
                        }
                        Err(e) => errors.push(format!("zapret: {}", e)),
                    }
                }

                if install_tg {
                    let _ = tx.send(Msg::Progress(
                        "wizard",
                        zapret_span,
                        "Установка TG WS Proxy…".to_string(),
                    ));
                    match tgproxy::check_latest() {
                        Ok((tag, _)) => {
                            let tx2 = tx.clone();
                            let result = tgproxy::install(
                                &tag,
                                std::path::Path::new(&tg_dir),
                                &mut ini,
                                |percent, stage| {
                                    let pct = zapret_span + percent * tg_span / 100;
                                    let _ = tx2.send(Msg::Progress("wizard", pct, stage.to_string()));
                                },
                            );
                            if let Err(e) = result {
                                warnings.push(format!("TG WS Proxy: {}", e));
                            }
                        }
                        Err(e) => warnings.push(format!("TG WS Proxy: {}", e)),
                    }
                }

                if let Some(install) = result_install {
                    if install.is_valid() {
                        let mut progress = |percent: u32, stage: &str| {
                            let pct = preset_offset
                                + percent * (100 - preset_offset) / 100;
                            let _ = tx.send(Msg::Progress(
                                "wizard",
                                pct.min(100),
                                stage.to_string(),
                            ));
                        };
                        let (more_warnings, more_errors) =
                            apply_preset(&install, preset, &mut ini, &mut progress);
                        warnings.extend(more_warnings);
                        errors.extend(more_errors);
                    } else {
                        warnings.push(
                            "zapret не найден — пресет применён только к TG и остальным настройкам."
                                .to_string(),
                        );
                    }
                } else {
                    warnings.push(
                        "zapret не установлен — пресет применил только доступные настройки."
                            .to_string(),
                    );
                }

                let _ = ini.save();
                if errors.is_empty() {
                    let mut summary = "Настройка завершена.".to_string();
                    if !warnings.is_empty() {
                        summary.push_str("\nПредупреждения: ");
                        summary.push_str(&warnings.join("; "));
                    }
                    let _ = tx.send(Msg::WizardDone(Ok(summary)));
                } else {
                    let mut summary = errors.join("; ");
                    if !warnings.is_empty() {
                        summary.push_str("; предупреждения: ");
                        summary.push_str(&warnings.join("; "));
                    }
                    let _ = tx.send(Msg::WizardDone(Err(summary)));
                }
            });
        } else if close {
            self.ini.set("SetupDone", &crate::engine::sys::local_now().to_string());
            let _ = self.ini.save();
            self.clear_wizard_state();
            self.pages.wizard = None;
        } else {
            self.pages.wizard = Some(wizard);
        }
    }

    pub(crate) fn handle_wizard_msg(&mut self, result: Result<String, String>) {
        let preset = self
            .pages
            .wizard
            .as_ref()
            .map(|w| w.preset)
            .unwrap_or(SetupPreset::Basic);
        let Some(wizard) = self.pages.wizard.as_mut() else {
            return;
        };
        wizard.running = false;
        match result {
            Ok(message) => {
                wizard.done = true;
                wizard.progress = 100;
                wizard.stage = message;
                // Фоновый поток сохранял manager.ini сам; подхватываем его,
                // чтобы сторож/автозапуск/тема сразу были в актуальном состоянии.
                self.ini = Ini::load(&paths::config_path());
                self.ini.set("SetupDone", &crate::engine::sys::local_now().to_string());
                let _ = self.ini.save();
                self.clear_wizard_state();
                self.pages.sites.guard_enabled = self.ini.get_bool("SiteGuard", false);
                self.pages.sites.guard_auto = self.ini.get_bool("SiteGuardAutoAdd", false);
                self.pages.tg.state = tgproxy::get_state(&self.ini);
                self.pages.tg.quiet_prepared = tgsource::is_prepared();
                self.refresh_state(true);
                self.notify(
                    if preset == SetupPreset::Luxury {
                        "Мастер установки: готово, включён роскошный максимум."
                    } else {
                        "Мастер установки: готово, включён базовый минимум."
                    },
                    LogLevel::Ok,
                );
            }
            Err(error) => {
                wizard.stage = String::new();
                wizard.error = format!("Ошибка: {}", error);
                self.notify(format!("Установка не завершена: {}", error), LogLevel::Error);
            }
        }
        let _ = ZapretInstall::detect("");
    }
}

fn wizard_scope_mismatch(
    admin: bool,
    saved_admin: &str,
    zapret_dir: &str,
    tg_dir: &str,
) -> bool {
    let saved = match saved_admin.trim().to_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    };
    if let Some(saved) = saved {
        if saved != admin {
            return true;
        }
    }

    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let local = local.trim().to_lowercase();
    let in_local = |path: &str| {
        !local.is_empty() && path.trim().to_lowercase().starts_with(&local)
    };
    let mut program_files: Vec<String> = Vec::new();
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Ok(value) = std::env::var(var) {
            let value = value.trim().to_lowercase();
            if !value.is_empty() {
                program_files.push(value);
            }
        }
    }
    let in_program_files = |path: &str| {
        let path = path.trim().to_lowercase();
        program_files.iter().any(|base| path.starts_with(base))
    };

    if admin {
        // Оба пути из профиля — это след ограниченного запуска/снимка.
        in_local(zapret_dir) && in_local(tg_dir)
    } else {
        in_program_files(zapret_dir)
    }
}

fn default_zapret_dir() -> String {
    if crate::engine::sys::is_admin() {
        r"C:\Program Files\ZapretManager\Zapret".to_string()
    } else {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        std::path::Path::new(&local)
            .join("ZapretManager")
            .join("zapret")
            .to_string_lossy()
            .to_string()
    }
}

fn zapret_warning_for(path: &std::path::Path) -> String {
    if !path.is_dir() {
        return String::new();
    }
    if secure::check_zapret_location(path).is_err() {
        return "Эта папка не подходит: временный, сетевой или съёмный путь, \
                либо символическая ссылка. Выберите C:\\Program Files\\ZapretManager\\Zapret."
            .to_string();
    }
    match secure::check_zapret_root(path) {
        Ok(()) => String::new(),
        Err(_) => "Папка не защищена: служба и автозапуск не будут работать. \
                   Выберите C:\\Program Files\\ZapretManager\\Zapret или ограничьте права через icacls."
            .to_string(),
    }
}

fn choose_best_strategy(
    install: &ZapretInstall,
    progress: &mut dyn FnMut(u32, &str),
) -> Result<(StrategyDef, String), String> {
    let groups: Vec<String> = tester::load_targets(&install.utils_dir().join("targets.txt"))
        .into_iter()
        .map(|g| g.name)
        .collect();
    if groups.is_empty() {
        return Err("нет целей в utils\\targets.txt".to_string());
    }
    if install.strategies.is_empty() {
        return Err("стратегии не найдены".to_string());
    }
    let options = TesterOptions {
        timeout_ms: 4000,
        deep_check: false,
        restore_after: false,
    };
    let cancel = || false;
    progress(0, "Тест стратегий: проверка целей без ускорения…");
    let mut rows = tester::run(
        install,
        &groups,
        &options,
        |done, total, name| {
            let pct = if total > 0 {
                (done * 100 / total) as u32
            } else {
                0
            };
            progress(
                pct,
                &format!("Тест стратегий: {}/{} — {}", done, total, name),
            );
        },
        |_| {},
        &cancel,
    );
    tester::sort_rows(&mut rows);
    let _ = tester::save_tsv(&rows, &groups, &options);

    let best = rows
        .iter()
        .find(|row| row.best_candidate() && row.passed() > 0)
        .cloned();
    let strategy = best
        .as_ref()
        .and_then(|row| {
            let by_file = std::path::Path::new(&row.strategy_file)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string());
            by_file
                .as_deref()
                .and_then(|name| install.find_strategy(name))
                .or_else(|| install.find_strategy(row.strategy_name.trim_end_matches(".bat")))
                .cloned()
        })
        .or_else(|| install.default_strategy().cloned())
        .ok_or_else(|| "не нашлась ни одна стратегия".to_string())?;
    let note = best
        .map(|row| format!("{} ({}/{})", row.strategy_name, row.passed(), row.total()))
        .unwrap_or_else(|| format!("{} (тест без результата, взята по умолчанию)", strategy.name));
    Ok((strategy, note))
}

fn apply_preset(
    install: &ZapretInstall,
    preset: SetupPreset,
    ini: &mut Ini,
    progress: &mut dyn FnMut(u32, &str),
) -> (Vec<String>, Vec<String>) {
    let mut warnings: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    ini.set_bool("CloseToTray", true);
    if preset == SetupPreset::Luxury {
        ini.set_bool("StartMinimized", true);
        ini.set_bool("AutostartZapret", true);
        ini.set_bool("AutostartTgProxy", true);
        ini.set_bool("SiteGuard", true);
        ini.set_bool("SiteGuardAutoAdd", false);
    } else {
        ini.set_bool("StartMinimized", false);
        ini.set_bool("AutostartZapret", false);
        ini.set_bool("AutostartTgProxy", false);
        ini.set_bool("SiteGuard", false);
        ini.set_bool("SiteGuardAutoAdd", false);
    }

    if secure::check_zapret_root(std::path::Path::new(&install.root)).is_err() {
        warnings.push(
            "папка zapret не защищена: тест стратегий и установка службы пропущены. \
             Перенесите её в C:\\Program Files\\ZapretManager\\Zapret."
                .to_string(),
        );
    } else {
        progress(2, "Тест стратегий…");
        let pick = match choose_best_strategy(install, &mut |p, stage| {
            progress(2 + p * 63 / 100, stage);
        }) {
            Ok(pair) => Some(pair),
            Err(e) => {
                warnings.push(format!("тест стратегий не выполнен: {}", e));
                install
                    .default_strategy()
                    .cloned()
                    .map(|s| {
                        let note = format!("{} (по умолчанию)", s.name);
                        (s, note)
                    })
            }
        };
        if let Some((strategy, note)) = pick {
            if note.contains("по умолчанию") {
                warnings.push(format!(
                    "тест не выбрал лучшую стратегию — установлена {}",
                    strategy.name
                ));
            }
            progress(70, &format!("Установка службы: {}", note));
            match ZapretOps::new(install.clone()).install_service(&strategy) {
                Ok(_) => {
                    crate::engine::log::ok(format!("Мастер: служба установлена ({})", note));
                    progress(85, "Служба установлена.");
                }
                Err(e) => errors.push(format!("служба: {}", e)),
            }
        } else {
            errors.push("служба не установлена: нет стратегий".to_string());
        }
    }

    if preset == SetupPreset::Luxury {
        progress(86, "Подготовка тихого TG WS Proxy…");
        let tg = tgproxy::get_state(ini);
        if tg.installed {
            if tg.running {
                let _ = tgproxy::stop(&tg.dir);
            }
            if tg.quiet_running {
                let _ = tgsource::stop();
            }
            match tgsource::prepare_latest(|p, stage| {
                progress(86 + p * 9 / 100, stage);
            }) {
                Ok(_) => {
                    tgproxy::set_run_mode(ini, true);
                    let (message, ok) = tgproxy::start(ini);
                    if ok {
                        // quiet-режим сам не создаёт config.json — менеджер уже
                        // сохранил секрет; сразу открываем готовую ссылку в Telegram.
                        let st = tgproxy::get_state(ini);
                        let link = st.link();
                        if !link.is_empty() && !tgproxy::open_in_telegram(&link) {
                            crate::engine::log::warn(
                                "Не удалось автоматически открыть Telegram — ссылка \
                                 останется на странице «TG-прокси».",
                            );
                        }
                    } else {
                        warnings.push(format!("тихий TG WS Proxy: {}", message));
                        // Не оставляем пользователя без прокси: возвращаем exe-режим.
                        tgproxy::set_run_mode(ini, false);
                        let (fallback, fallback_ok) = tgproxy::start(ini);
                        if !fallback_ok {
                            warnings.push(format!("TG WS Proxy: {}", fallback));
                        }
                    }
                }
                Err(e) => {
                    warnings.push(format!("тихий TG WS Proxy: {}", e));
                    let (message, ok) = tgproxy::start(ini);
                    if !ok {
                        warnings.push(format!("TG WS Proxy: {}", message));
                    }
                }
            }
        } else {
            warnings.push("TG WS Proxy не установлен — тихий режим пропущен".to_string());
        }

        let message = autostart::enable(&paths::exe_path(), true);
        progress(97, "Включение сторожа и автозапуска…");
        if !message.starts_with("Автозапуск включён") {
            warnings.push(format!("автозапуск: {}", message));
        }
    }

    progress(100, "Готово");
    (warnings, errors)
}
