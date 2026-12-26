//! The desk. Operate is the thing you glance at in the sim. The other pages
//! are how you set the keys and the microphone before you get in.

use std::sync::atomic::Ordering;

use egui::{Color32, CornerRadius, Layout, RichText, Stroke, TextStyle, Vec2};

use crate::app::{CallsignApp, EditingCommand, LogKind, Page};
use crate::config::{Command, Game, Gesture, Mode, SttEngine};
use crate::cues::CueKind;
use crate::keys;
use crate::phase::{self, Phase};
use crate::release::{self, ReleaseLook, VersionOrder};
use crate::stt;
use crate::theme;

pub fn draw(app: &mut CallsignApp, ui: &mut egui::Ui) {
    let wide = ui.available_width() >= 860.0;
    header(app, ui, wide);
    if wide {
        egui::Panel::left("nav")
            .exact_size(188.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(nav_frame())
            .show(ui, |ui| nav(app, ui, true));
    }
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::BG)
                .inner_margin(egui::Margin::symmetric(22, 18)),
        )
        .show(ui, |ui| match app.page {
            Page::Operate => operate(app, ui),
            Page::Chat => chat_page(app, ui),
            Page::Commands => commands_page(app, ui),
            Page::Setup => setup_page(app, ui),
        });
}

fn header(app: &mut CallsignApp, ui: &mut egui::Ui, wide: bool) {
    egui::Panel::top("header")
        .show_separator_line(false)
        .frame(nav_frame().inner_margin(egui::Margin::symmetric(20, 12)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("CALLSIGN")
                            .font(theme::display_font(26.0))
                            .extra_letter_spacing(1.8)
                            .color(theme::TEXT),
                    );
                    ui.label(
                        RichText::new(app.config.game.label())
                            .size(12.5)
                            .color(theme::FAINT),
                    );
                });
                ui.add_space(18.0);
                segment(ui, &mut app.config.mode);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    let live = app.config.send_keys;
                    let (label, fill, ink) = if live {
                        (
                            "Live keys",
                            theme::AMBER,
                            Color32::from_rgb(0x1a, 0x14, 0x04),
                        )
                    } else {
                        ("Practice", theme::SURFACE_2, theme::MUTED)
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(label).color(ink).size(13.0))
                                .fill(fill)
                                .corner_radius(20)
                                .min_size(Vec2::new(96.0, 30.0)),
                        )
                        .on_hover_text("Opens Setup. This does not switch key output by itself.")
                        .clicked()
                    {
                        app.page = Page::Setup;
                    }
                    ui.add_space(10.0);
                    lamp(ui, lamp_color(app.phase), 6.0);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(phase::title(app.phase))
                            .color(theme::TEXT)
                            .size(14.0),
                    );
                });
            });
            if !wide {
                ui.add_space(8.0);
                ui.horizontal(|ui| nav(app, ui, false));
            }
        });
}

fn nav(app: &mut CallsignApp, ui: &mut egui::Ui, stacked: bool) {
    let pages = [
        (Page::Operate, "Desk"),
        (Page::Chat, "Chat"),
        (Page::Commands, "Commands"),
        (Page::Setup, "Setup"),
    ];
    if stacked {
        ui.add_space(8.0);
        for (page, label) in pages {
            nav_button(app, ui, page, label, true);
            ui.add_space(4.0);
        }
        ui.with_layout(Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Runs beside the sim, on the PC. Not an overlay inside the headset.")
                    .size(12.0)
                    .color(theme::FAINT),
            );
        });
    } else {
        for (page, label) in pages {
            nav_button(app, ui, page, label, false);
        }
    }
}

fn nav_button(app: &mut CallsignApp, ui: &mut egui::Ui, page: Page, label: &str, wide: bool) {
    let selected = app.page == page;
    let fill = if selected {
        theme::AMBER_DIM
    } else {
        Color32::TRANSPARENT
    };
    let ink = if selected { theme::AMBER } else { theme::MUTED };
    let width = if wide { ui.available_width() } else { 0.0 };
    let button = egui::Button::new(RichText::new(label).color(ink).size(14.5))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(8)
        .min_size(Vec2::new(width, 34.0));
    if ui.add(button).clicked() {
        app.page = page;
    }
}

fn operate(app: &mut CallsignApp, ui: &mut egui::Ui) {
    let wide = ui.available_width() > 760.0;
    if wide {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(360.0);
                status_column(app, ui);
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                // This column's log gives up the height. The left one can't scroll.
                update_banner(app, ui);
                outcome_column(app, ui);
            });
        });
    } else {
        egui::ScrollArea::vertical().show(ui, |ui| {
            update_banner(app, ui);
            status_column(app, ui);
            ui.add_space(14.0);
            outcome_column(app, ui);
        });
    }
}

/// Shown on the Desk only when GitHub has a newer release than this copy.
fn update_banner(app: &CallsignApp, ui: &mut egui::Ui) {
    let newer = app
        .release
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .newer()
        .cloned();
    let Some(published) = newer else {
        return;
    };
    theme::card()
        .fill(theme::AMBER_DIM)
        .stroke(Stroke::new(1.0, theme::AMBER))
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("Callsign {} is available.", published.tag))
                            .color(theme::AMBER)
                            .size(15.0),
                    );
                    ui.label(
                        RichText::new(format!("This copy is {}.", release::VERSION))
                            .color(theme::MUTED)
                            .size(13.0),
                    );
                });
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button("Get it on GitHub")
                        .on_hover_text(&published.page)
                        .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&published.page));
                    }
                });
            });
        });
    ui.add_space(12.0);
}

fn status_column(app: &mut CallsignApp, ui: &mut egui::Ui) {
    theme::card().show(ui, |ui| {
        ui.horizontal(|ui| {
            lamp(ui, lamp_color(app.phase), 9.0);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(phase::title(app.phase))
                        .font(theme::display_font(28.0))
                        .color(theme::TEXT),
                );
                ui.label(
                    RichText::new(phase::hint(app.phase, app.shown_gesture() == Gesture::Hold))
                        .color(theme::MUTED)
                        .size(13.5),
                );
            });
        });
        ui.add_space(14.0);
        meter(ui, app.audio.rms());
        ui.add_space(4.0);
        let device = app.audio.device_name().to_string();
        ui.label(
            RichText::new(device)
                .size(12.0)
                .color(theme::FAINT)
                .monospace(),
        );
        if let Some(err) = app.audio.error() {
            ui.label(RichText::new(err).size(12.5).color(theme::RED));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .button("Reopen microphone")
                .on_hover_text("Closes and opens the microphone again. Use it when the meter stops moving.")
                .clicked()
            {
                app.reopen_mic();
            }
            ui.add_space(6.0);
            if ui
                .link(RichText::new("Microphone setup").size(13.0).color(theme::AMBER))
                .on_hover_text("Opens Setup at the Microphone section.")
                .clicked()
            {
                app.page = Page::Setup;
                app.scroll_to_mic = true;
            }
        });
        ui.add_space(14.0);
        let hold = app.shown_gesture() == Gesture::Hold;
        let (label, fill, ink, enabled) = talk_style(app.phase, hold);
        let width = ui.available_width();
        let button = egui::Button::new(
            RichText::new(label)
                .color(ink)
                .size(18.0)
                .font(theme::display_font(22.0))
                .extra_letter_spacing(0.8),
        )
        .fill(fill)
        .corner_radius(12)
        .min_size(Vec2::new(width, 56.0));
        let response = ui.add_enabled(enabled, button);
        let mouse_down = ui.input(|input| input.pointer.primary_down());
        let down = screen_button_down(
            app.screen_owns_gesture(),
            response.is_pointer_button_down_on(),
            mouse_down,
        );
        app.note_screen_button(down);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let capturing = phase::is_capturing(app.phase);
            if ui
                .add_enabled(capturing, egui::Button::new("Send now"))
                .clicked()
            {
                app.force_send();
            }
            let can_cancel = !matches!(app.phase, Phase::Idle | Phase::Dispatching);
            if ui
                .add_enabled(can_cancel, egui::Button::new("Cancel"))
                .clicked()
            {
                app.cancel_gesture();
            }
        });
        ui.add_space(16.0);
        gesture_strip(ui, app.shown_gesture() == Gesture::Hold);
    });
    ui.add_space(12.0);
    theme::card().show(ui, |ui| {
        let binding = match keys::parse_ptt(&app.config.ptt) {
            Ok(chord) => keys::describe_chord(&chord.modifiers, chord.key),
            Err(_) => app.config.ptt.clone(),
        };
        ui.label(
            RichText::new("TALK BUTTON")
                .size(11.0)
                .color(theme::FAINT)
                .extra_letter_spacing(1.1),
        );
        ui.label(RichText::new(binding).color(theme::TEXT).size(16.0));
        if let Some(joy) = &app.config.joystick {
            ui.label(
                RichText::new(format!("or {} button {}", joy.name, joy.button + 1))
                    .color(theme::MUTED)
                    .size(13.0),
            );
        }
        if let Some(err) = app.hotkeys.talk_error() {
            ui.label(RichText::new(err).size(12.5).color(theme::RED));
        }
        let command_key = command_label(&app.config.command_ptt);
        let channel_name = app
            .config
            .chat()
            .active()
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "Chat".into());
        ui.add_space(8.0);
        ui.label(
            RichText::new("CHAT")
                .size(11.0)
                .color(theme::FAINT)
                .extra_letter_spacing(1.1),
        );
        ui.label(RichText::new(channel_name).color(theme::TEXT).size(16.0));
        if command_key.is_some() || app.config.command_joystick.is_some() {
            ui.add_space(8.0);
            ui.label(
                RichText::new("COMMANDS")
                    .size(11.0)
                    .color(theme::FAINT)
                    .extra_letter_spacing(1.1),
            );
            if let Some(label) = command_key {
                ui.label(RichText::new(label).color(theme::TEXT).size(16.0));
            }
            if let Some(joy) = &app.config.command_joystick {
                ui.label(
                    RichText::new(format!("{} button {}", joy.name, joy.button + 1))
                        .color(theme::MUTED)
                        .size(13.0),
                );
            }
        }
        ui.add_space(10.0);
        if app.config.send_keys {
            let title = if app.config.focus_title().trim().is_empty() {
                "the focused window".to_string()
            } else {
                format!("a window titled {}", app.config.focus_title())
            };
            ui.label(
                RichText::new(format!("Live. Keys go to {title}."))
                    .color(theme::AMBER)
                    .size(13.0),
            );
        } else {
            ui.label(
                RichText::new(format!(
                    "Practice mode. Nothing is typed into {}.",
                    app.config.game.label()
                ))
                .color(theme::GREEN)
                .size(13.0),
            );
        }
    });
}

fn outcome_column(app: &mut CallsignApp, ui: &mut egui::Ui) {
    ui.label(
        RichText::new(&app.last_headline)
            .font(theme::display_font(34.0))
            .color(theme::TEXT),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(&app.last_detail)
            .color(theme::MUTED)
            .size(15.0),
    );
    ui.add_space(16.0);
    if app.config.stt.engine == SttEngine::Local
        && !stt::model_is_ready(&app.config.resolved_model_path())
    {
        theme::card().show(ui, |ui| {
            ui.label(RichText::new("No local speech model yet").color(theme::TEXT).size(15.0));
            ui.label(
                RichText::new("Typed lines below still run. Speaking needs the small English model, about 75 MB.")
                    .color(theme::MUTED)
                    .size(13.0),
            );
            ui.add_space(8.0);
            download_row(app, ui);
        });
        ui.add_space(12.0);
    }
    ui.label(
        RichText::new("Try a line without speaking")
            .size(12.5)
            .color(theme::FAINT),
    );
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 78.0).max(120.0);
        let edit = egui::TextEdit::singleline(&mut app.try_line)
            .hint_text("bandits high, two o'clock")
            .desired_width(width)
            .font(TextStyle::Body);
        let mut response = ui.add(edit);
        text_menu(&mut response, &mut app.try_line, Field::Line);
        let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let idle = app.phase == Phase::Idle;
        if (ui.add_enabled(idle, egui::Button::new("Run")).clicked() || enter) && idle {
            app.run_try_line();
        }
    });
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("LOG")
                .size(11.0)
                .color(theme::FAINT)
                .extra_letter_spacing(1.1),
        );
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!app.events.is_empty(), egui::Button::new("Copy log").small())
                .on_hover_text("Copies every line of the log to the clipboard.")
                .clicked()
            {
                let text: String = app
                    .events
                    .iter()
                    .map(|entry| format!("{} {}\n", entry.time, entry.message))
                    .collect();
                ui.ctx().copy_text(text);
            }
        });
    });
    ui.add_space(4.0);
    let height = ui.available_height().max(160.0);
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::LINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(12)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(height - 28.0)
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if app.events.is_empty() {
                        ui.label(RichText::new("The log is empty.").color(theme::FAINT));
                    }
                    for entry in &app.events {
                        let color = match entry.kind {
                            LogKind::System => theme::MUTED,
                            LogKind::Sent => theme::GREEN,
                            LogKind::Cancel => theme::AMBER,
                            LogKind::Problem => theme::RED,
                            LogKind::Heard => theme::TEXT,
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(&entry.time)
                                    .monospace()
                                    .size(12.0)
                                    .color(theme::FAINT),
                            );
                            ui.label(RichText::new(&entry.message).size(13.0).color(color));
                        });
                    }
                });
        });
}

fn chat_page(app: &mut CallsignApp, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        section(ui, "Chat channels");
        let other = app.config.game.other().label();
        ui.label(
            RichText::new(format!(
                "These channels are saved for {} only. {other} keeps its own. All pilots opens with Enter and Friendly chat opens with Right Ctrl+Enter until you change the keys. Type the sides as lctrl and rctrl — a single ctrl would hit the wrong key, and the recorder cannot tell left from right on its own.",
                app.config.game.label()
            ))
            .color(theme::MUTED),
        );
        ui.add_space(12.0);
        let count = app.config.chat().profiles.len();
        for index in 0..count {
            let selected = app.config.chat().profile == index;
            let frame = theme::card().stroke(Stroke::new(
                if selected { 1.5 } else { 1.0 },
                if selected { theme::AMBER } else { theme::LINE },
            ));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    let name = app.config.chat().profiles[index].name.clone();
                    if ui
                        .selectable_label(selected, RichText::new(format!("Use {name}")).color(theme::AMBER))
                        .clicked()
                    {
                        app.config.chat_mut().profile = index;
                    }
                });
                ui.add_space(8.0);
                labeled(ui, "Name", &mut app.config.chat_mut().profiles[index].name);
                labeled(ui, "Open", &mut app.config.chat_mut().profiles[index].open);
                labeled(ui, "Send", &mut app.config.chat_mut().profiles[index].send);
                labeled(ui, "Abort", &mut app.config.chat_mut().profiles[index].abort);
                sequence_preview(ui, &app.config.chat().profiles[index].open);
            });
            ui.add_space(10.0);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::Slider::new(&mut app.config.chat_mut().char_delay_ms, 0u64..=40).text("ms between letters"));
            ui.add(egui::Slider::new(&mut app.config.chat_mut().after_open_ms, 40u64..=400).text("ms after opening chat"));
        });
        ui.add(egui::Slider::new(&mut app.config.chat_mut().max_chars, 40usize..=240).text("character cap"));
        ui.add_space(8.0);
        let idle = app.phase == Phase::Idle;
        if ui
            .add_enabled(idle, egui::Button::new("Send a radio check"))
            .on_hover_text("Runs the words \"radio check\" through the active chat channel.")
            .clicked()
        {
            app.radio_check();
        }
    });
}

fn commands_page(app: &mut CallsignApp, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        section(ui, "Voice to keys");
        let game = app.config.game;
        ui.label(RichText::new(command_intro(game)).color(theme::MUTED));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 92.0).max(140.0);
            let mut response = ui.add(
                egui::TextEdit::singleline(&mut app.command_test)
                    .hint_text("gear up")
                    .desired_width(width),
            );
            text_menu(&mut response, &mut app.command_test, Field::Line);
            let enter =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let idle = app.phase == Phase::Idle;
            if (ui.add_enabled(idle, egui::Button::new("Test")).clicked() || enter) && idle {
                app.run_command_test();
            }
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Add command").clicked() {
                app.add_command();
            }
            if ui.button("Add starter set").clicked() {
                app.add_starter();
            }
            if app.config.game == Game::Korea && ui.button("Load built-in Korea list").clicked() {
                app.load_builtin_korea();
            }
            if ui.button("Add SRS radio commands").clicked() {
                app.add_srs_commands();
            }
            let has_commands = !app.config.commands().is_empty();
            if ui
                .add_enabled(has_commands, egui::Button::new("Remove all"))
                .clicked()
            {
                app.confirm_clear_commands = true;
            }
            if ui.button("Export").clicked() {
                app.export_commands();
            }
        });
        if app.confirm_clear_commands && !app.config.commands().is_empty() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Remove every command?")
                        .color(theme::AMBER)
                        .size(13.5),
                );
                if ui.button("Remove them").clicked() {
                    app.clear_commands();
                }
                if ui.button("Keep").clicked() {
                    app.confirm_clear_commands = false;
                }
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Browse").clicked() {
                app.browse_commands();
            }
            if ui.button("Import").clicked() {
                app.import_commands();
            }
        });
        let mut response = ui.add(
            egui::TextEdit::singleline(&mut app.import_path)
                .hint_text("Path to a command file")
                .desired_width(f32::INFINITY),
        );
        text_menu(&mut response, &mut app.import_path, Field::Line);
        if !app.import_note.is_empty() {
            let color = if app.import_note.contains("isn't") || app.import_note.contains("Couldn't")
            {
                theme::RED
            } else if app.import_note.contains("can't press") {
                theme::AMBER
            } else {
                theme::GREEN
            };
            ui.label(RichText::new(&app.import_note).size(13.0).color(color));
        }
        ui.add_space(14.0);
        ui.label(RichText::new("Search").size(12.0).color(theme::FAINT));
        let mut response = ui.add(
            egui::TextEdit::singleline(&mut app.command_query)
                .hint_text("Name, phrase, or keys")
                .desired_width(f32::INFINITY),
        );
        text_menu(&mut response, &mut app.command_query, Field::Line);
        if response.changed() {
            // Searching for something else folds the command being edited down to
            // its row, so the open card does not push the results off the page.
            let away = app.command_editing.as_ref().and_then(|editing| {
                app.config
                    .commands()
                    .iter()
                    .find(|command| command.id == editing.id)
                    .filter(|command| !command_matches(command, &app.command_query))
                    .map(|command| command.id)
            });
            if let Some(id) = away {
                app.command_open.remove(&id);
            }
        }
        let groups = command_groups(app.config.commands(), app.command_editing.as_ref());
        if !app.command_category.is_empty()
            && !groups.iter().any(|group| group == &app.command_category)
        {
            app.command_category.clear();
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Category").size(12.0).color(theme::FAINT));
            let selected = if app.command_category.is_empty() {
                "All categories".to_string()
            } else {
                app.command_category.clone()
            };
            egui::ComboBox::from_id_salt("command-category")
                .selected_text(selected)
                .width(220.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(app.command_category.is_empty(), "All categories")
                        .clicked()
                    {
                        app.command_category.clear();
                    }
                    for group in &groups {
                        if ui
                            .selectable_label(app.command_category == *group, group)
                            .clicked()
                        {
                            app.command_category = group.clone();
                        }
                    }
                });
        });
        let query = app.command_query.clone();
        let category = app.command_category.clone();
        let visible = visible_commands(
            app.config.commands(),
            &groups,
            &query,
            &category,
            app.command_editing.as_ref(),
        );
        // The command being edited is listed even when it does not match.
        let matched = |command: &Command| {
            (category.is_empty() || command.group == category) && command_matches(command, &query)
        };
        let shown = app
            .config
            .commands()
            .iter()
            .filter(|command| matched(command))
            .count();
        let total = app.config.commands().len();
        let count = if shown == total {
            format!("{total} commands, grouped by category")
        } else {
            format!("{shown} of {total}, grouped by category")
        };
        let listed: usize = visible.iter().map(|(_, indexes)| indexes.len()).sum();
        let count = if listed > shown {
            format!("{count}, plus the one you are editing")
        } else {
            count
        };
        ui.label(RichText::new(count).size(12.5).color(theme::MUTED));
        if shown == 0 {
            ui.label(RichText::new("No command matches that.").color(theme::FAINT));
        }
        let force_open = !query.trim().is_empty() && shown > 0 && shown <= 4;
        let mut remove: Option<u64> = None;
        for (group, indexes) in visible {
            ui.add_space(6.0);
            ui.label(
                RichText::new(group.to_uppercase())
                    .font(theme::display_font(16.0))
                    .extra_letter_spacing(1.2)
                    .color(theme::FAINT),
            );
            ui.add_space(4.0);
            for index in indexes {
                let id = app.config.commands()[index].id;
                let force_open = force_open && matched(&app.config.commands()[index]);
                let open = force_open || app.command_open.contains(&id);
                // A fixed id: `push_id` also counts the widgets above the row, so a
                // field would lose the caret when one of those came or went.
                let row = egui::UiBuilder::new().scope_id(egui::Id::unique(("command-row", id)));
                ui.scope_builder(row, |ui| {
                    command_row(app, ui, index, open, force_open, &mut remove);
                });
                ui.add_space(6.0);
            }
        }
        if let Some(id) = remove {
            app.config.commands_mut().retain(|command| command.id != id);
            app.close_command(id);
        }
    });
}

/// The name and group the list sorts a command by. The one being edited keeps
/// the pair it had when editing began.
fn list_place<'a>(command: &'a Command, editing: Option<&'a EditingCommand>) -> (&'a str, &'a str) {
    match editing {
        Some(editing) if editing.id == command.id => (&editing.name, &editing.group),
        _ => (&command.name, &command.group),
    }
}

/// Every category in use, in display order.
fn command_groups(commands: &[Command], editing: Option<&EditingCommand>) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    for command in commands {
        for group in [command.group.as_str(), list_place(command, editing).1] {
            if !groups.iter().any(|known| known == group) {
                groups.push(group.to_string());
            }
        }
    }
    groups.sort_by(|a, b| {
        group_rank(a)
            .cmp(&group_rank(b))
            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
    });
    groups
}

/// Indexes to list under each category. The command being edited is always
/// included, so a search or category filter cannot hide it part way through.
fn visible_commands(
    commands: &[Command],
    groups: &[String],
    query: &str,
    category: &str,
    editing: Option<&EditingCommand>,
) -> Vec<(String, Vec<usize>)> {
    let mut visible = Vec::new();
    for group in groups {
        let mut indexes: Vec<usize> = commands
            .iter()
            .enumerate()
            .filter(|(_, command)| {
                list_place(command, editing).1 == group
                    && (editing.is_some_and(|editing| editing.id == command.id)
                        || ((category.is_empty() || command.group == category)
                            && command_matches(command, query)))
            })
            .map(|(index, _)| index)
            .collect();
        indexes.sort_by_cached_key(|&index| {
            let command = &commands[index];
            (list_place(command, editing).0.to_lowercase(), command.id)
        });
        if !indexes.is_empty() {
            visible.push((group.clone(), indexes));
        }
    }
    visible
}

fn command_row(
    app: &mut CallsignApp,
    ui: &mut egui::Ui,
    index: usize,
    open: bool,
    force_open: bool,
    remove: &mut Option<u64>,
) {
    let id = app.config.commands()[index].id;
    ui.horizontal(|ui| {
        ui.checkbox(&mut app.config.commands_mut()[index].enabled, "");
        let name = app.config.commands()[index].name.clone();
        let phrases = app.config.commands()[index].phrases.join(", ");
        ui.label(RichText::new(name).color(theme::TEXT))
            .on_hover_text(phrases);
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if !force_open && ui.button(if open { "Close" } else { "Edit" }).clicked() {
                if open {
                    app.close_command(id);
                } else {
                    let command = &app.config.commands()[index];
                    let (name, group) = (command.name.clone(), command.group.clone());
                    app.edit_command(id, name, group);
                }
            }
            ui.label(
                RichText::new(command_keys(&app.config.commands()[index].sequence))
                    .size(12.5)
                    .color(theme::MUTED),
            );
        });
    });
    if open {
        let before = app.config.commands()[index].clone();
        let card = theme::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut app.config.commands_mut()[index].enabled, "Enabled");
                if ui.button("Remove").clicked() {
                    *remove = Some(id);
                }
            });
            let name = labeled(ui, "Name", &mut app.config.commands_mut()[index].name);
            if app.command_jump == Some(id) {
                focus_and_select(ui, &name, &app.config.commands()[index].name);
            }
            labeled(ui, "Group", &mut app.config.commands_mut()[index].group);
            ui.label(
                RichText::new("Phrases, one per line")
                    .size(12.0)
                    .color(theme::FAINT),
            );
            let mut blob = app.config.commands()[index].phrases.join("\n");
            let mut response = ui.add(
                egui::TextEdit::multiline(&mut blob)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            text_menu(&mut response, &mut blob, Field::Multiline);
            let changed = response.changed();
            if changed {
                let phrases: Vec<String> = if blob.is_empty() {
                    vec![String::new()]
                } else {
                    blob.split('\n').map(|line| line.to_string()).collect()
                };
                app.config.commands_mut()[index].phrases = phrases;
            }
            labeled_mono(ui, "Keys", &mut app.config.commands_mut()[index].sequence);
            sequence_preview(ui, &app.config.commands()[index].sequence);
            if app.config.commands()[index].sequence.trim().is_empty() {
                ui.label(
                    RichText::new("Unbound. A match is reported and nothing is typed.")
                        .size(12.5)
                        .color(theme::AMBER),
                );
            }
        });
        if app.command_jump == Some(id) {
            app.command_jump = None;
            card.response.scroll_to_me(Some(egui::Align::Center));
        }
        let after = &app.config.commands()[index];
        if (
            &before.name,
            &before.group,
            &before.phrases,
            &before.sequence,
        ) != (&after.name, &after.group, &after.phrases, &after.sequence)
        {
            app.edit_command(id, before.name, before.group);
        }
    }
}

/// Put the caret in a field with its text selected, so typing replaces it.
fn focus_and_select(ui: &egui::Ui, response: &egui::Response, text: &str) {
    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), response.id).unwrap_or_default();
    set_cursor(&mut state, 0, text.chars().count());
    state.store(ui.ctx(), response.id);
    response.request_focus();
}

fn command_keys(sequence: &str) -> String {
    if sequence.trim().is_empty() {
        return "unbound".into();
    }
    match keys::parse_sequence(sequence) {
        Ok(steps) => keys::describe_sequence(&steps),
        Err(_) => sequence.to_string(),
    }
}

fn command_matches(command: &Command, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let haystack = format!(
        "{} {} {} {}",
        command.name,
        command.group,
        command.phrases.join(" "),
        command.sequence
    )
    .to_lowercase();
    query.split_whitespace().all(|word| haystack.contains(word))
}

fn command_intro(game: Game) -> String {
    let starter = match game {
        Game::Gb => "A new Great Battles list starts from the printed defaults. Weapons start off, and eject and the gun trigger are not in that list.",
        Game::Korea => "A new Korea list is the built-in file callsign-commands-korea.json. The command menu there is Tab. It includes stores, flares, and bailout. Key output still starts off, so nothing is typed until you turn it on.",
    };
    format!(
        "A phrase matches when its words show up in order. Short words have to be exact. This list is saved for {} only. {} keeps its own commands. {starter} Open Controls in the sim and check the keys before you turn key output on.",
        game.label(),
        game.other().label()
    )
}

fn setup_page(app: &mut CallsignApp, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        version_section(app, ui);
        ui.add_space(18.0);
        section(ui, "Game");
        ui.label(
            RichText::new(
                "Commands and chat are stored separately for each game. The talk button, microphone, and speech engine stay shared. Start ready for one sim with callsign -mode korea or callsign -mode gb.",
            )
            .color(theme::MUTED),
        );
        ui.add_space(8.0);
        game_picker(app, ui);
        ui.label(
            RichText::new("The window title further down is saved with this game.")
                .size(12.5)
                .color(theme::FAINT),
        );
        ui.add_space(18.0);
        section(ui, "Talk button");
        ui.label(
            RichText::new(
                "Scroll Lock is the default because IL-2 rarely wants it. The key is claimed globally, and released while you are typing in this window. On a HOTAS, pick a button that is not also bound in the sim. Linux may need your user in the input group before SDL can see the stick.",
            )
            .color(theme::MUTED),
        );
        ui.add_space(8.0);
        labeled(ui, "Keyboard", &mut app.config.ptt);
        match keys::parse_ptt(&app.config.ptt) {
            Ok(chord) => {
                ui.label(
                    RichText::new(keys::describe_chord(&chord.modifiers, chord.key))
                        .color(theme::GREEN)
                        .size(13.0),
                );
            }
            Err(err) => {
                ui.label(RichText::new(err).color(theme::RED).size(13.0));
            }
        }
        ui.add_space(8.0);
        stick_binder(app, ui, crate::app::StickCapture::Talk);
        ui.add_space(10.0);
        ui.label(RichText::new("Gesture").size(12.0).color(theme::FAINT));
        gesture_picker(ui, &mut app.config.chat_gesture);
        ui.label(
            RichText::new(
                "Press twice is press, speak, press again. Hold that second press to cancel. Hold to talk sends when you let go. Chat and Mixed use this. Commands mode uses the commands gesture below.",
            )
            .size(12.5)
            .color(theme::MUTED),
        );
        ui.add_space(16.0);
        section(ui, "Commands button");
        ui.label(
            RichText::new(
                "A second control that always runs Commands, including when the header is set to Chat. Use a different key and a different stick button from the talk control.",
            )
            .color(theme::MUTED),
        );
        ui.add_space(8.0);
        labeled(ui, "Keyboard", &mut app.config.command_ptt);
        match command_label(&app.config.command_ptt) {
            Some(label) => {
                ui.label(RichText::new(label).color(theme::GREEN).size(13.0));
            }
            None if app.config.command_ptt.trim().is_empty() => {
                ui.label(RichText::new("Not set").color(theme::FAINT).size(13.0));
            }
            None => {
                ui.label(
                    RichText::new("That key isn't recognized.").color(theme::RED).size(13.0),
                );
            }
        }
        if let Some(err) = app.hotkeys.command_error() {
            ui.label(RichText::new(err).color(theme::RED).size(13.0));
        }
        ui.add_space(8.0);
        stick_binder(app, ui, crate::app::StickCapture::Command);
        ui.add_space(10.0);
        ui.label(RichText::new("Gesture").size(12.0).color(theme::FAINT));
        gesture_picker(ui, &mut app.config.command_gesture);
        ui.label(
            RichText::new(
                "Hold to talk is hold, speak, release. Press twice matches the talk button, and a long second press still cancels. With the header on Commands, the talk button uses this gesture too.",
            )
            .size(12.5)
            .color(theme::MUTED),
        );
        ui.add_space(8.0);
        ui.add(
            egui::Slider::new(&mut app.config.command_gap_ms, 0u64..=300).text("ms between keys"),
        );
        ui.add(
            egui::Slider::new(&mut app.config.command_lead_ms, 0u64..=400)
                .text("ms before the first key"),
        );
        ui.add(
            egui::Slider::new(&mut app.config.command_hold_ms, 25u64..=250)
                .text("ms each key is held"),
        );
        ui.label(
            RichText::new(
                "Tab, 0, 8 needs a beat between keys so the radio menu can open. A sequence that already says delay:120 keeps that wait. A single key ignores the gap. Raise the hold if another program, such as SRS, misses a key.",
            )
            .size(12.5)
            .color(theme::MUTED),
        );
        ui.add_space(8.0);
        if same_stick(&app.config.joystick, &app.config.command_joystick) {
            ui.label(
                RichText::new("That stick button is also the talk button. The talk button wins.")
                    .color(theme::AMBER)
                    .size(13.0),
            );
        }
        ui.add_space(8.0);
        if let Some(err) = app.sticks.error() {
            ui.label(RichText::new(err).color(theme::RED).size(13.0));
        } else {
            let devices = app.sticks.summary();
            if devices.is_empty() {
                ui.label(RichText::new("No joystick or HOTAS detected.").color(theme::FAINT).size(13.0));
            } else {
                for device in devices {
                    ui.label(RichText::new(device).color(theme::MUTED).size(13.0));
                }
            }
        }
        ui.add_space(18.0);
        section(ui, "Chat channel");
        ui.label(
            RichText::new(
                "One press flips the chat line between All pilots and Friendly. It does not start listening. Use a different key and a different stick button from the talk and commands controls.",
            )
            .color(theme::MUTED),
        );
        ui.add_space(8.0);
        labeled(ui, "Keyboard", &mut app.config.channel_ptt);
        match command_label(&app.config.channel_ptt) {
            Some(label) => {
                ui.label(RichText::new(label).color(theme::GREEN).size(13.0));
            }
            None if app.config.channel_ptt.trim().is_empty() => {
                ui.label(RichText::new("Not set").color(theme::FAINT).size(13.0));
            }
            None => {
                ui.label(
                    RichText::new("That key isn't recognized.").color(theme::RED).size(13.0),
                );
            }
        }
        if let Some(err) = app.hotkeys.channel_error() {
            ui.label(RichText::new(err).color(theme::RED).size(13.0));
        }
        let channel_name = app
            .config
            .chat()
            .active()
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "Chat".into());
        ui.label(
            RichText::new(format!("Now {channel_name}"))
                .color(theme::AMBER)
                .size(13.0),
        );
        ui.add_space(8.0);
        stick_binder(app, ui, crate::app::StickCapture::Channel);
        if same_stick(&app.config.joystick, &app.config.channel_joystick) {
            ui.label(
                RichText::new("That stick button is also the talk button. The talk button wins.")
                    .color(theme::AMBER)
                    .size(13.0),
            );
        }
        if same_stick(&app.config.command_joystick, &app.config.channel_joystick) {
            ui.label(
                RichText::new(
                    "That stick button is also the commands button. The commands button wins.",
                )
                .color(theme::AMBER)
                .size(13.0),
            );
        }
        ui.add_space(18.0);
        let mic_heading = section_response(ui, "Microphone");
        if app.scroll_to_mic {
            app.scroll_to_mic = false;
            mic_heading.scroll_to_me(Some(egui::Align::TOP));
        }
        ui.label(
            RichText::new(
                "The mic stays open so the level meter can move. Samples are kept only while a talk gesture is running.",
            )
            .color(theme::MUTED),
        );
        ui.add_space(8.0);
        let names = app.mic_names.clone();
        let selected = app
            .config
            .audio_device
            .clone()
            .unwrap_or_else(|| "System default".into());
        egui::ComboBox::from_id_salt("mic")
            .selected_text(selected)
            .width(320.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(app.config.audio_device.is_none(), "System default")
                    .clicked()
                {
                    app.config.audio_device = None;
                }
                for name in names {
                    let on = app.config.audio_device.as_deref() == Some(name.as_str());
                    if ui.selectable_label(on, &name).clicked() {
                        app.config.audio_device = Some(name);
                    }
                }
            });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Reopen microphone").clicked() {
                app.reopen_mic();
            }
            if ui.button("Refresh list").clicked() {
                app.refresh_mics();
            }
        });
        meter(ui, app.audio.rms());
        ui.label(
            RichText::new(format!(
                "{} · {} Hz",
                app.audio.device_name(),
                app.audio.sample_rate()
            ))
            .size(12.0)
            .color(theme::FAINT)
            .monospace(),
        );
        if let Some(err) = app.audio.error() {
            ui.label(RichText::new(err).color(theme::RED).size(13.0));
        }
        ui.add_space(18.0);
        section(ui, "Cues");
        ui.checkbox(&mut app.config.cues, "Play tones on the default output");
        ui.add(
            egui::Slider::new(&mut app.config.cue_volume, 0.0..=0.40)
                .fixed_decimals(2)
                .text("volume"),
        );
        if ui.button("Play the listen tone").clicked() {
            app.cues.play(CueKind::Listen, app.config.cue_volume.max(0.08));
        }
        if let Some(err) = app.cues.error() {
            ui.label(RichText::new(err).color(theme::RED).size(13.0));
        }
        ui.label(
            RichText::new("SteamVR usually mirrors the desktop output into the headset.")
                .size(12.5)
                .color(theme::FAINT),
        );
        ui.add_space(18.0);
        section(ui, "Speech");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut app.config.stt.engine, SttEngine::Local, "On this machine");
            ui.selectable_value(&mut app.config.stt.engine, SttEngine::Http, "Speech server");
        });
        #[cfg(not(feature = "whisper"))]
        ui.label(
            RichText::new("This build has no local model compiled in. Use a speech server.")
                .color(theme::AMBER),
        );
        ui.add_space(6.0);
        labeled(ui, "Model file", &mut app.config.stt.model_path);
        let path = app.config.resolved_model_path();
        ui.label(
            RichText::new(format!("{} · {}", path.display(), model_size(&path)))
                .size(12.0)
                .color(theme::FAINT)
                .monospace(),
        );
        ui.label(
            RichText::new("Leave the path empty to use the default file under the data folder. Language en, de, ru, or auto. The English model only understands English.")
                .size(12.5)
                .color(theme::MUTED),
        );
        labeled(ui, "Language", &mut app.config.stt.language);
        ui.add_space(6.0);
        download_row(app, ui);
        ui.add_space(10.0);
        labeled(ui, "Server", &mut app.config.stt.api_base);
        ui.label(RichText::new("API key").size(12.0).color(theme::FAINT));
        let mut response = ui.add(
            egui::TextEdit::singleline(&mut app.config.stt.api_key)
                .password(true)
                .desired_width(f32::INFINITY),
        );
        text_menu(&mut response, &mut app.config.stt.api_key, Field::Secret);
        labeled(ui, "Server model", &mut app.config.stt.api_model);
        ui.add_space(18.0);
        section(ui, "Injection");
        ui.checkbox(
            &mut app.config.send_keys,
            format!("Send keys to {}", app.config.game.label()),
        );
        ui.label(
            RichText::new(
                "Off until you turn it on. Callsign tries to focus a window whose title contains the text below, then checks it still has focus before typing. That title is saved with the game selected above.",
            )
            .color(theme::MUTED)
            .size(13.0),
        );
        labeled(ui, "Window title", app.config.focus_title_mut());
        ui.checkbox(
            &mut app.config.require_focus,
            "Refuse to type if that window is not focused",
        );
        ui.add_space(18.0);
        section(ui, "SRS radio");
        ui.label(
            RichText::new(
                "Commands such as srs:channel:1:5 go straight to the IL2-SRS client on this PC, with no keys. Add SRS radio commands, on the Commands page, makes a set. They follow the switch above that sends keys.",
            )
            .color(theme::MUTED)
            .size(13.0),
        );
        ui.checkbox(
            &mut app.config.srs_wrap_off,
            "Wrap Next Radio is off in SRS",
        );
        ui.label(
            RichText::new(
                "SRS 1.0.6.0 beta 1 and earlier need this to reach a numbered channel. Turn the setting off in SRS first, or Callsign lands on the wrong channel.",
            )
            .color(theme::MUTED)
            .size(13.0),
        );
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut app.config.srs_command_port).range(1..=65535));
            ui.label("SRS command port");
            ui.add_space(12.0);
            ui.add(egui::DragValue::new(&mut app.config.srs_status_port).range(1..=65535));
            ui.label("SRS status port");
        });
        ui.add_space(8.0);
        egui::CollapsingHeader::new("Timing and matching")
            .default_open(false)
            .show(ui, |ui| {
                ui.add(
                    egui::Slider::new(&mut app.config.long_press_ms, 300u64..=1500)
                        .text("hold to cancel, ms"),
                );
                let mut seconds = app.config.max_record_ms as f32 / 1000.0;
                ui.add(egui::Slider::new(&mut seconds, 5.0..=30.0).suffix(" s").text("max recording"));
                app.config.max_record_ms = (seconds * 1000.0).round() as u64;
                ui.add(
                    egui::Slider::new(&mut app.config.silence_rms, 0.002..=0.08)
                        .fixed_decimals(3)
                        .text("silence gate"),
                );
                ui.add(
                    egui::Slider::new(&mut app.config.token_floor, 0.70..=0.98)
                        .fixed_decimals(2)
                        .text("word match floor"),
                );
                ui.add(
                    egui::Slider::new(&mut app.config.command_max_extra, 0usize..=8)
                        .text("extra words, command mode"),
                );
                ui.add(
                    egui::Slider::new(&mut app.config.mixed_max_extra, 0usize..=4)
                        .text("extra words, mixed mode"),
                );
            });
        ui.add_space(16.0);
        if let Some(err) = &app.save_error {
            ui.label(RichText::new(err).color(theme::RED));
        } else {
            ui.label(
                RichText::new(format!("Settings save to {}", crate::config::config_path().display()))
                    .size(12.0)
                    .color(theme::FAINT)
                    .monospace(),
            );
        }
    });
}

fn download_row(app: &mut CallsignApp, ui: &mut egui::Ui) {
    if let Some(download) = &app.download {
        let fraction = download
            .total
            .filter(|total| *total > 0)
            .map(|total| download.bytes as f32 / total as f32)
            .unwrap_or(0.08);
        ui.add(
            egui::ProgressBar::new(fraction.clamp(0.0, 1.0)).text(format!(
                "{} · {}",
                download.label,
                format_bytes(download.bytes)
            )),
        );
        return;
    }
    let busy = false;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!busy, egui::Button::new("Download English model"))
            .clicked()
        {
            app.start_download("English model", stt::MODEL_EN_URL, "ggml-tiny.en.bin");
        }
        if ui
            .add_enabled(!busy, egui::Button::new("Download multilingual model"))
            .clicked()
        {
            app.start_download("Multilingual model", stt::MODEL_MULTI_URL, "ggml-tiny.bin");
        }
    });
}

fn gesture_strip(ui: &mut egui::Ui, hold: bool) {
    let steps = if hold {
        [("1", "Hold and speak"), ("2", "Release to send"), ("", "")]
    } else {
        [
            ("1", "Press and speak"),
            ("2", "Press to send"),
            ("3", "Hold to cancel"),
        ]
    };
    ui.horizontal(|ui| {
        for (number, label) in steps {
            if number.is_empty() {
                continue;
            }
            ui.label(
                RichText::new(number)
                    .font(theme::display_font(18.0))
                    .color(theme::AMBER),
            );
            ui.label(RichText::new(label).size(12.5).color(theme::MUTED));
            ui.add_space(8.0);
        }
    });
    let note = if hold {
        "Let go when the phrase is finished. Cancel still drops a line that is being transcribed."
    } else {
        "A short tick means the next press will send. Hold that press and the line is dropped."
    };
    ui.label(RichText::new(note).size(12.0).color(theme::FAINT));
}

fn game_picker(app: &mut CallsignApp, ui: &mut egui::Ui) {
    let current = app.config.game;
    let mut picked = current;
    egui::ComboBox::from_id_salt("game-select")
        .selected_text(current.label())
        .width(280.0)
        .show_ui(ui, |ui| {
            for game in [Game::Korea, Game::Gb] {
                if ui.selectable_label(picked == game, game.label()).clicked() {
                    picked = game;
                }
            }
        });
    if picked != current {
        app.set_game(picked);
    }
}

fn gesture_picker(ui: &mut egui::Ui, gesture: &mut Gesture) {
    ui.horizontal(|ui| {
        for choice in [Gesture::Tap, Gesture::Hold] {
            let on = *gesture == choice;
            let fill = if on { theme::AMBER_DIM } else { theme::SURFACE };
            let ink = if on { theme::AMBER } else { theme::MUTED };
            if ui
                .add(
                    egui::Button::new(RichText::new(choice.label()).color(ink).size(13.5))
                        .fill(fill)
                        .stroke(Stroke::new(
                            1.0,
                            if on { theme::AMBER } else { theme::LINE },
                        ))
                        .corner_radius(8)
                        .min_size(Vec2::new(0.0, 32.0)),
                )
                .clicked()
            {
                *gesture = choice;
            }
        }
    });
}

fn sequence_preview(ui: &mut egui::Ui, sequence: &str) {
    if sequence.trim().is_empty() {
        return;
    }
    match keys::parse_sequence(sequence) {
        Ok(steps) => {
            ui.label(
                RichText::new(keys::describe_sequence(&steps))
                    .size(12.5)
                    .color(theme::GREEN),
            );
        }
        Err(err) => {
            ui.label(RichText::new(err).size(12.5).color(theme::RED));
        }
    }
}

fn labeled(ui: &mut egui::Ui, label: &str, text: &mut String) -> egui::Response {
    ui.add_space(4.0);
    ui.label(RichText::new(label).size(12.0).color(theme::FAINT));
    let mut response = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
    text_menu(&mut response, text, Field::Line);
    response
}

fn labeled_mono(ui: &mut egui::Ui, label: &str, text: &mut String) {
    ui.add_space(4.0);
    ui.label(RichText::new(label).size(12.0).color(theme::FAINT));
    let mut response = ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .font(TextStyle::Monospace),
    );
    text_menu(&mut response, text, Field::Line);
}

/// Right-click menu for a text field: Cut, Copy, Paste, and Select all.
/// Ctrl+X, Ctrl+C, Ctrl+V, and Ctrl+A also work while the field has focus.
/// A secret field (the API key) can be pasted into but not copied out of.
fn text_menu(response: &mut egui::Response, text: &mut String, field: Field) {
    let secret = field == Field::Secret;
    let id = response.id;
    let mut edited = false;
    response.context_menu(|ui| {
        let ctx = ui.ctx().clone();
        let mut state = egui::text_edit::TextEditState::load(&ctx, id).unwrap_or_default();
        let len = text.chars().count();
        let (start, end) = state
            .cursor
            .char_range()
            .map(|range| {
                let [a, b] = range.sorted_cursors();
                (a.index.0.min(len), b.index.0.min(len))
            })
            .unwrap_or((0, len));
        // With no selection, Copy and Cut act on the whole field.
        let (start, end) = if start == end { (0, len) } else { (start, end) };
        let picked = char_slice(text, start, end);
        let has_text = !picked.is_empty();
        if ui
            .add_enabled(!secret && has_text, egui::Button::new("Cut"))
            .clicked()
        {
            ctx.copy_text(picked.clone());
            replace_chars(text, start, end, "");
            set_cursor(&mut state, start, start);
            state.clone().store(&ctx, id);
            edited = true;
            ui.close();
        }
        if ui
            .add_enabled(!secret && has_text, egui::Button::new("Copy"))
            .clicked()
        {
            ctx.copy_text(picked);
            ui.close();
        }
        if ui.button("Paste").clicked() {
            if let Some(clip) = read_clipboard() {
                // Paste replaces a selection, or goes at the cursor.
                let (from, to) = state
                    .cursor
                    .char_range()
                    .map(|range| {
                        let [a, b] = range.sorted_cursors();
                        (a.index.0.min(len), b.index.0.min(len))
                    })
                    .unwrap_or((len, len));
                let clip = if field == Field::Multiline {
                    clip
                } else {
                    clip.replace(['\r', '\n'], "")
                };
                replace_chars(text, from, to, &clip);
                let caret = from + clip.chars().count();
                set_cursor(&mut state, caret, caret);
                state.clone().store(&ctx, id);
                edited = true;
            }
            ui.close();
        }
        if ui
            .add_enabled(len > 0, egui::Button::new("Select all"))
            .clicked()
        {
            set_cursor(&mut state, 0, len);
            state.clone().store(&ctx, id);
            ctx.memory_mut(|memory| memory.request_focus(id));
            ui.close();
        }
    });
    if edited {
        response.mark_changed();
    }
}

/// What kind of text field the right-click menu is on. A single-line field
/// drops pasted line breaks. A secret field can't be copied out of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Line,
    Multiline,
    Secret,
}

fn set_cursor(state: &mut egui::text_edit::TextEditState, from: usize, to: usize) {
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(from),
        egui::text::CCursor::new(to),
    )));
}

fn char_slice(text: &str, start: usize, end: usize) -> String {
    text.chars().skip(start).take(end.saturating_sub(start)).collect()
}

fn replace_chars(text: &mut String, start: usize, end: usize, with: &str) {
    let byte = |index: usize| {
        text.char_indices()
            .nth(index)
            .map(|(byte, _)| byte)
            .unwrap_or(text.len())
    };
    let (from, to) = (byte(start), byte(end));
    text.replace_range(from..to, with);
}

fn read_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

fn version_section(app: &mut CallsignApp, ui: &mut egui::Ui) {
    section(ui, "Version");
    let look = app
        .release
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    match look {
        ReleaseLook::Checking => {
            ui.label(
                RichText::new(format!(
                    "This copy is {}. Checking the latest GitHub release.",
                    release::VERSION
                ))
                .color(theme::MUTED),
            );
        }
        ReleaseLook::Ready { published, order } => {
            let line = match order {
                VersionOrder::Same => format!(
                    "This copy is {}, the same as the latest GitHub release.",
                    release::VERSION
                ),
                VersionOrder::Behind => format!(
                    "This copy is {}. The latest GitHub release is {}.",
                    release::VERSION,
                    published.tag
                ),
                VersionOrder::Ahead => format!(
                    "This copy is {}. The latest GitHub release is still {}.",
                    release::VERSION,
                    published.tag
                ),
            };
            ui.label(RichText::new(line).color(theme::TEXT));
            if !published.page.is_empty() {
                ui.hyperlink_to("Open the release on GitHub", published.page);
            }
        }
        ReleaseLook::Failed(err) => {
            ui.label(
                RichText::new(format!("This copy is {}. {err}", release::VERSION))
                    .color(theme::AMBER),
            );
        }
    }
    ui.add_space(6.0);
    let busy = app.release_busy.load(Ordering::SeqCst);
    if ui
        .add_enabled(!busy, egui::Button::new("Check again"))
        .clicked()
    {
        app.check_release();
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    let _ = section_response(ui, title);
}

fn section_response(ui: &mut egui::Ui, title: &str) -> egui::Response {
    let response = ui.label(
        RichText::new(title)
            .font(theme::display_font(26.0))
            .color(theme::TEXT),
    );
    ui.add_space(2.0);
    response
}

fn segment(ui: &mut egui::Ui, mode: &mut Mode) {
    ui.horizontal(|ui| {
        for choice in [Mode::Chat, Mode::Mixed, Mode::Command] {
            let on = *mode == choice;
            let fill = if on { theme::AMBER_DIM } else { theme::SURFACE };
            let ink = if on { theme::AMBER } else { theme::MUTED };
            if ui
                .add(
                    egui::Button::new(RichText::new(choice.label()).color(ink).size(13.5))
                        .fill(fill)
                        .stroke(Stroke::new(
                            1.0,
                            if on { theme::AMBER } else { theme::LINE },
                        ))
                        .corner_radius(8)
                        .min_size(Vec2::new(78.0, 30.0)),
                )
                .clicked()
            {
                *mode = choice;
            }
        }
    });
}

/// egui drops a click after 0.8 seconds, while the mouse button is still down.
/// Once the gesture belongs to the desk button, the mouse button is what counts.
fn screen_button_down(owns_press: bool, widget_down: bool, mouse_down: bool) -> bool {
    if owns_press {
        mouse_down
    } else {
        widget_down
    }
}

fn meter(ui: &mut egui::Ui, rms: f32) {
    let gained = (rms * 8.0).clamp(0.0, 1.0);
    let level = gained.powf(0.65);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), theme::SURFACE_2);
    if level > 0.01 {
        let mut fill = rect;
        fill.set_width((rect.width() * level).max(4.0));
        let color = if level > 0.92 {
            theme::RED
        } else {
            theme::GREEN
        };
        painter.rect_filled(fill, CornerRadius::same(4), color);
    }
}

fn lamp(ui: &mut egui::Ui, color: Color32, radius: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(radius * 2.0 + 4.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), radius, color);
}

fn lamp_color(phase: Phase) -> Color32 {
    match phase {
        Phase::Idle => theme::FAINT,
        Phase::Listening { .. } => theme::AMBER,
        Phase::Holding { .. } => theme::RED,
        Phase::Transcribing | Phase::Dispatching => theme::BLUE,
    }
}

fn talk_style(phase: Phase, hold: bool) -> (&'static str, Color32, Color32, bool) {
    let ink = Color32::from_rgb(0x1a, 0x14, 0x04);
    match phase {
        Phase::Idle => ("Talk", theme::AMBER, ink, true),
        Phase::Listening { .. } if hold => (
            "Release",
            theme::GREEN,
            Color32::from_rgb(0x14, 0x18, 0x0c),
            true,
        ),
        Phase::Listening { .. } => (
            "Send",
            theme::GREEN,
            Color32::from_rgb(0x14, 0x18, 0x0c),
            true,
        ),
        Phase::Holding { .. } => (
            "Hold",
            theme::RED,
            Color32::from_rgb(0x1c, 0x0e, 0x0a),
            true,
        ),
        Phase::Transcribing => ("Working", theme::SURFACE_2, theme::TEXT, true),
        Phase::Dispatching => ("Sending", theme::SURFACE_2, theme::MUTED, false),
    }
}

fn nav_frame() -> egui::Frame {
    egui::Frame::new().fill(theme::NAV).inner_margin(12)
}

fn stick_binder(app: &mut CallsignApp, ui: &mut egui::Ui, target: crate::app::StickCapture) {
    ui.push_id(target as u8, |ui| {
        let listening = app.listen_stick == Some(target);
        let listen = if listening {
            "Listening for a button…"
        } else {
            "Listen for a stick button"
        };
        ui.horizontal(|ui| {
            if ui.button(listen).clicked() {
                app.listen_stick = if listening { None } else { Some(target) };
            }
            if ui.button("Clear stick").clicked() {
                match target {
                    crate::app::StickCapture::Talk => app.config.joystick = None,
                    crate::app::StickCapture::Command => app.config.command_joystick = None,
                    crate::app::StickCapture::Channel => app.config.channel_joystick = None,
                }
                if app.listen_stick == Some(target) {
                    app.listen_stick = None;
                }
            }
        });
        let bound = match target {
            crate::app::StickCapture::Talk => app.config.joystick.as_ref(),
            crate::app::StickCapture::Command => app.config.command_joystick.as_ref(),
            crate::app::StickCapture::Channel => app.config.channel_joystick.as_ref(),
        };
        if let Some(joy) = bound {
            ui.label(
                RichText::new(format!("{} · button {}", joy.name, joy.button + 1))
                    .color(theme::TEXT),
            );
        }
    });
}

fn command_label(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    keys::parse_ptt(text)
        .ok()
        .map(|chord| keys::describe_chord(&chord.modifiers, chord.key))
}

fn same_stick(
    talk: &Option<crate::config::JoyBind>,
    command: &Option<crate::config::JoyBind>,
) -> bool {
    match (talk, command) {
        (Some(talk), Some(command)) => {
            talk.button == command.button
                && (talk.guid == command.guid || talk.name == command.name)
        }
        _ => false,
    }
}

fn group_rank(name: &str) -> u8 {
    match name.to_ascii_lowercase().as_str() {
        "radio" => 0,
        "flight" => 1,
        "weapons" => 2,
        _ => 3,
    }
}

fn model_size(path: &std::path::Path) -> String {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > 1_000_000 => format!("{:.0} MB", meta.len() as f64 / 1_048_576.0),
        Ok(_) => "too small to use".into(),
        Err(_) => "not downloaded".into(),
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_chars_counts_characters_not_bytes() {
        let mut text = String::from("ö-key");
        assert_eq!(char_slice(&text, 2, 5), "key");
        replace_chars(&mut text, 1, 2, "+");
        assert_eq!(text, "ö+key");
        replace_chars(&mut text, 5, 5, "!");
        assert_eq!(text, "ö+key!");
        replace_chars(&mut text, 0, 6, "");
        assert!(text.is_empty());
    }

    fn sample(name: &str, group: &str, phrase: &str, sequence: &str) -> Command {
        Command {
            id: 1,
            name: name.into(),
            group: group.into(),
            phrases: vec![phrase.into()],
            sequence: sequence.into(),
            enabled: true,
        }
    }

    #[test]
    fn desk_button_stays_down_after_egui_forgets_the_click() {
        // Widget says up, mouse is still held, and this press started on the desk button.
        assert!(screen_button_down(true, false, true));
        assert!(!screen_button_down(true, false, false));
        assert!(screen_button_down(false, true, true));
        assert!(!screen_button_down(false, false, true));
    }

    #[test]
    fn search_finds_a_command_by_name_phrase_or_keys() {
        let gear = sample("Landing gear", "Flight", "gear up", "g");
        assert!(command_matches(&gear, ""));
        assert!(command_matches(&gear, "  landing  "));
        assert!(command_matches(&gear, "gear up"));
        assert!(command_matches(&gear, "flight g"));
        assert!(!command_matches(&gear, "flaps"));
        assert!(!command_matches(&gear, "gear canopy"));
    }

    fn list(
        commands: &[Command],
        query: &str,
        category: &str,
        editing: Option<&EditingCommand>,
    ) -> Vec<u64> {
        let groups = command_groups(commands, editing);
        visible_commands(commands, &groups, query, category, editing)
            .into_iter()
            .flat_map(|(_, indexes)| indexes)
            .map(|index| commands[index].id)
            .collect()
    }

    #[test]
    fn the_command_being_edited_stays_in_a_search_and_keeps_its_place() {
        let mut commands = vec![
            sample("Airbrake", "Flight", "airbrake", "b"),
            sample("Gear down", "Flight", "gear down", "g"),
            sample("Gear up", "Flight", "gear up", "g"),
            sample("Drop bombs", "Weapons", "drop bombs", "space"),
        ];
        for (id, command) in (1..).zip(commands.iter_mut()) {
            command.id = id;
        }
        assert_eq!(list(&commands, "gear", "", None), [2, 3]);

        let editing = EditingCommand {
            id: 2,
            name: "Gear down".into(),
            group: "Flight".into(),
        };
        // Renamed and regrouped so that nothing about it matches any more.
        commands[1] = Command {
            id: 2,
            ..sample("Zoom", "Views", "zoom", "z")
        };
        assert_eq!(list(&commands, "gear", "", None), [3]);
        assert_eq!(list(&commands, "gear", "", Some(&editing)), [2, 3]);
        assert_eq!(list(&commands, "", "Flight", Some(&editing)), [1, 2, 3]);
        assert_eq!(list(&commands, "bombs", "Weapons", Some(&editing)), [2, 4]);
        // Closed: it is filtered and sorted by its new name and group.
        assert_eq!(list(&commands, "zoom", "", None), [2]);
    }
}
