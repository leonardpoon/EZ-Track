//! The EZ-Track window.

mod dashboard;
mod data_io;
mod edit_day;
mod history;
mod log_day;
mod periods;
mod repeat_day;
pub mod theme;
mod trip_form;
mod trips;
mod widgets;

use chrono::NaiveDate;
use eframe::egui::{self, RichText, ScrollArea, ViewportCommand};

use crate::error::Error;
use crate::settings::{Font, Settings};
use crate::store::{Backend, Data, Reply, Request};
use dashboard::Dashboard;
use data_io::ImportExport;
use edit_day::EditDay;
use history::History;
use log_day::LogDay;
use periods::Periods;
use repeat_day::RepeatDay;
use theme::P;
use trips::Trips;
use widgets::{confirm, nav_item, panel, primary, secondary, title};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    LogDay,
    EditDay,
    RepeatDay,
    Trips,
    History,
    Dashboard,
    Periods,
    ImportExport,
}

const MENU: [(&str, Screen); 8] = [
    ("Log a day", Screen::LogDay),
    ("Edit a day", Screen::EditDay),
    ("Repeat a day", Screen::RepeatDay),
    ("Trips", Screen::Trips),
    ("History", Screen::History),
    ("Dashboard", Screen::Dashboard),
    ("Concession periods", Screen::Periods),
    ("Import and export", Screen::ImportExport),
];

/// What a screen asks the app to do.
enum Action {
    Save(Request),
    OpenDay(NaiveDate),
    /// Show the Trips screen for these dates.
    OpenTrips(NaiveDate, NaiveDate),
}

pub struct App {
    backend: Backend,
    data: Option<Data>,
    load_error: Option<String>,
    /// The screen whose save is running.
    saving: Option<Screen>,
    /// A one-line message about the last save.
    notice: Option<String>,
    screen: Screen,
    log: LogDay,
    edit: EditDay,
    repeat: RepeatDay,
    trips: Trips,
    history: History,
    dashboard: Dashboard,
    periods: Periods,
    files: ImportExport,
    settings: Settings,
    closing: bool,
    close_anyway: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, backend: Backend, today: NaiveDate, settings: Settings) -> App {
        theme::apply(ctx, &settings);
        let _ = backend.requests.send(Request::Load);
        App {
            backend,
            data: None,
            load_error: None,
            saving: None,
            notice: None,
            screen: Screen::LogDay,
            log: LogDay::new(today),
            edit: EditDay::default(),
            repeat: RepeatDay::new(today),
            trips: Trips::default(),
            history: History::default(),
            dashboard: Dashboard::new(today),
            periods: Periods::default(),
            files: ImportExport::new(today),
            settings,
            closing: false,
            close_anyway: false,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn receive(&mut self) {
        while let Ok(reply) = self.backend.replies.try_recv() {
            match reply {
                Reply::Loaded(Ok(data)) => self.set_data(data),
                Reply::Loaded(Err(error)) => self.load_error = Some(error.to_string()),
                Reply::Saved { result, data } => {
                    let screen = self.saving.take();
                    self.notice = result.is_ok().then(|| "Saved.".to_string());
                    // Before the new data, so a saved day reloads and a failed one is kept.
                    match (screen, result) {
                        (Some(screen), Ok(())) => self.saved(screen),
                        (Some(screen), Err(error)) => self.failed(screen, &error),
                        (None, _) => {}
                    }
                    match data {
                        Ok(data) => self.set_data(data),
                        Err(error) => self.load_error = Some(error.to_string()),
                    }
                }
            }
        }
    }

    fn saved(&mut self, screen: Screen) {
        match screen {
            Screen::LogDay => self.log.saved(),
            Screen::EditDay => self.edit.saved(),
            Screen::RepeatDay => self.repeat.saved(),
            Screen::Trips => self.trips.saved(),
            Screen::Periods => self.periods.saved(),
            Screen::ImportExport => self.files.saved(),
            Screen::History | Screen::Dashboard => {}
        }
    }

    fn failed(&mut self, screen: Screen, error: &Error) {
        let conflict = matches!(error, Error::Conflict);
        let text = |on_conflict: &str| {
            if conflict {
                on_conflict.to_string()
            } else {
                error.to_string()
            }
        };
        match screen {
            Screen::LogDay => self.log.failed(text(
                "This day got new trips from somewhere else. They are shown above now. \
                 Check them, then save again.",
            )),
            Screen::EditDay => self.edit.failed(text(
                "This day was changed somewhere else, so nothing was saved. \
                 Discard your changes to see the current trips.",
            )),
            Screen::RepeatDay => self.repeat.failed(text(
                "One of these dates was changed somewhere else, so nothing was saved. \
                 The dots are up to date now. Check them, then save again.",
            )),
            Screen::Trips => self.trips.failed(text(
                "This trip was changed somewhere else, so nothing was saved. \
                 Discard your changes, then open it again.",
            )),
            Screen::Periods => self.periods.failed(text(
                "This period was changed somewhere else, so nothing was saved. \
                 Cancel, then open it again.",
            )),
            Screen::ImportExport => self.files.failed(error.to_string()),
            Screen::History | Screen::Dashboard => {}
        }
    }

    fn set_data(&mut self, data: Data) {
        self.load_error = None;
        self.edit.refresh(&data);
        self.trips.refresh(&data);
        self.dashboard.refresh();
        self.periods.refresh(&data);
        self.files.refresh(&data);
        self.data = Some(data);
    }

    fn unsaved(&self) -> bool {
        self.saving.is_some()
            || self.log.unsaved()
            || self.edit.unsaved()
            || self.trips.unsaved()
            || self.periods.unsaved()
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) {
        ctx.request_repaint();
        match action {
            Action::Save(request) => {
                self.notice = None;
                if self.backend.requests.send(request).is_ok() {
                    self.saving = Some(self.screen);
                } else {
                    self.load_error = Some("The database thread stopped. Restart EZ-Track.".into());
                }
            }
            Action::OpenDay(date) => {
                self.notice = None;
                self.screen = Screen::EditDay;
                self.edit.request(date);
            }
            Action::OpenTrips(from, to) => {
                self.notice = None;
                self.screen = Screen::Trips;
                self.trips.between(from, to);
            }
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(theme::bold("EZ-Track", 18.0));
        });
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (name, screen) in MENU {
            let selected = screen == self.screen;
            if nav_item(ui, name, selected).clicked() && !selected {
                self.screen = screen;
                self.notice = None;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            self.look(ui)
        });
    }

    /// The quiet row at the bottom: font and light or dark.
    fn look(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        ui.horizontal(|ui| {
            let quiet = |text: &str| RichText::new(text).size(12.0).color(P.muted);
            ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
            ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
            let picker = egui::ComboBox::from_id_salt("font")
                .width(110.0)
                .height(400.0) // all fonts at once, without scrolling
                .selected_text(quiet(self.settings.font.label()))
                .show_ui(ui, |ui| {
                    for font in Font::ALL {
                        ui.selectable_value(&mut self.settings.font, font, font.label());
                    }
                });
            ui.ctx()
                .accesskit_node_builder(picker.response.id, |node| node.set_label("Font"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = if self.settings.dark {
                    "Light mode"
                } else {
                    "Dark mode"
                };
                let size = egui::vec2(28.0, 26.0);
                let button = ui
                    .add(egui::Button::new("").min_size(size))
                    .on_hover_text(name);
                widgets::theme_icon(ui, button.rect.center(), self.settings.dark);
                ui.ctx()
                    .accesskit_node_builder(button.id, |node| node.set_label(name));
                if button.clicked() {
                    self.settings.dark = !self.settings.dark;
                }
            });
        });
        if self.settings != before {
            self.settings.save();
            theme::apply(ui.ctx(), &self.settings);
            ui.ctx().request_repaint();
        }
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = self.load_error.clone() {
            panel(ui, |ui| {
                title(ui, "Could not load your trips", "");
                ui.label(RichText::new(error).color(P.under_text));
                ui.label(
                    "Check your internet connection, and that TiDB Cloud allows this computer.",
                );
                if primary(ui, "Try again", true).clicked() {
                    self.load_error = None;
                    let _ = self.backend.requests.send(Request::Load);
                }
            });
            ui.add_space(16.0);
        }
        let Some(data) = &self.data else {
            if self.load_error.is_none() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading your trips...");
                });
            }
            return;
        };
        if let Some(notice) = &self.notice {
            ui.label(RichText::new(notice).color(P.met_text));
            ui.add_space(8.0);
        }
        let saving = self.saving.is_some();
        let action = match self.screen {
            Screen::LogDay => self.log.show(ui, data, saving),
            Screen::EditDay => self.edit.show(ui, data, saving),
            Screen::RepeatDay => self.repeat.show(ui, data, saving),
            Screen::Trips => self.trips.show(ui, data, saving),
            Screen::History => self.history.show(ui, data),
            Screen::Dashboard => {
                self.dashboard.show(ui, data);
                None
            }
            Screen::Periods => self.periods.show(ui, data, saving),
            Screen::ImportExport => self.files.show(ui, data, saving),
        };
        if let Some(action) = action {
            self.act(ui.ctx(), action);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive();
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_anyway && self.unsaved() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.closing = true;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let side = egui::Frame::new().fill(P.panel).inner_margin(16);
        egui::Panel::left("menu")
            .exact_size(208.0)
            .resizable(false)
            .frame(side)
            .show(ui, |ui| self.menu(ui));
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::new().fill(P.page))
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(24)
                        .show(ui, |ui| self.body(ui));
                });
            });

        if self.closing {
            let text = "You have changes that are not saved. Closing now loses them.";
            match confirm(
                ui.ctx(),
                "Close without saving?",
                text,
                "Close without saving",
            ) {
                Some(true) => {
                    self.close_anyway = true;
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                Some(false) => self.closing = false,
                None => {}
            }
        }
    }
}

/// "3 trips" or "1 trip".
fn count(trips: usize) -> String {
    format!("{trips} trip{}", if trips == 1 { "" } else { "s" })
}

fn money(amount: rust_decimal::Decimal) -> String {
    if amount.is_sign_negative() {
        format!("-${:.2}", -amount)
    } else {
        format!("${amount:.2}")
    }
}

fn long_date(date: NaiveDate) -> String {
    date.format("%a %d-%m-%Y").to_string()
}

fn discard_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    secondary(ui, text, enabled).clicked()
}
