// SPDX-License-Identifier: MIT
//! The only crate that depends on the UI toolkit (egui/eframe, cosmic-text): windows, tabs, splits, dialogs, settings pages, themes.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-202, WP-203, WP-301, WP-302, WP-303, WP-307, WP-410, WP-501, WP-503.
//!
//! So far this holds only the WP-004 validation spike.

mod chat_view;

use eframe::egui::{self, Color32, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel};
use egui_extras::{Column, TableBuilder};

struct Spike {
    chat: chat_view::ChatView,
    input: String,
    on_top: bool,
    frameless: bool,
    second: bool,
    settings: bool,
    highlights: Vec<(String, Color32)>,
}

impl Spike {
    fn table(&mut self, ui: &mut egui::Ui) {
        if ui.button("Sort by phrase").clicked() {
            self.highlights.sort_by(|a, b| a.0.cmp(&b.0));
        }
        if ui.button("Add row").clicked() {
            self.highlights.push((String::new(), Color32::YELLOW));
        }
        TableBuilder::new(ui)
            .column(Column::remainder())
            .column(Column::auto())
            .body(|body| {
                body.rows(24.0, self.highlights.len(), |mut row| {
                    if let Some((phrase, colour)) = self.highlights.get_mut(row.index()) {
                        row.col(|ui| {
                            ui.text_edit_singleline(phrase)
                                .on_hover_text("Highlight phrase");
                        });
                        row.col(|ui| {
                            ui.color_edit_button_srgba(colour);
                        });
                    }
                });
            });
    }
}

impl eframe::App for Spike {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("gates").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut self.on_top, "Always on top").changed() {
                    let level = if self.on_top {
                        WindowLevel::AlwaysOnTop
                    } else {
                        WindowLevel::Normal
                    };
                    ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
                }
                if ui.checkbox(&mut self.frameless, "Frameless").changed() {
                    ctx.send_viewport_cmd(ViewportCommand::Decorations(!self.frameless));
                }
                ui.checkbox(&mut self.second, "Second window");
                ui.checkbox(&mut self.settings, "Settings table");
                ui.add(egui::Slider::new(&mut self.chat.emotes, 0..=16).text("emotes per row"));
                let ms = 1000.0 * ctx.input(|input| input.stable_dt);
                ui.label(format!("frame interval {ms:.1} ms"));
            });
        });
        egui::TopBottomPanel::bottom("input").show(ctx, |ui| {
            let edit = egui::TextEdit::singleline(&mut self.input)
                .hint_text("Type a message (test IME here)")
                .desired_width(f32::INFINITY);
            let response = ui.add(edit);
            if response.lost_focus()
                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                && !self.input.is_empty()
            {
                self.chat
                    .push(format!("you: {}", std::mem::take(&mut self.input)));
                response.request_focus();
            }
        });
        if self.settings {
            egui::SidePanel::right("settings").show(ctx, |ui| self.table(ui));
        }
        egui::CentralPanel::default().show(ctx, |ui| self.chat.show(ui));
        if self.second {
            let builder = ViewportBuilder::default()
                .with_title("Second window")
                .with_inner_size([320.0, 200.0]);
            ctx.show_viewport_immediate(ViewportId::from_hash_of("second"), builder, |ctx, _| {
                egui::CentralPanel::default().show(ctx, |ui| ui.label("A second native window"));
                if ctx.input(|input| input.viewport().close_requested()) {
                    self.second = false;
                }
            });
        }
    }
}

/// Opens the WP-004 spike window and returns when it is closed.
///
/// # Errors
/// If the window or the graphics device can't be created.
pub fn run_spike() -> eframe::Result {
    eframe::run_native(
        "Dggerino WP-004 spike",
        eframe::NativeOptions::default(),
        Box::new(|_| {
            Ok(Box::new(Spike {
                chat: chat_view::ChatView::new(),
                input: String::new(),
                on_top: false,
                frameless: false,
                second: false,
                settings: false,
                highlights: vec![("Cyclone".to_owned(), Color32::LIGHT_RED)],
            }))
        }),
    )
}
