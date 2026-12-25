//! The EZ-Track window.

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
use crate::store::{Backend, Data, Reply, Request};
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
    Periods,
    ImportExport,
}

/// The whole menu. Screens that are not built yet have no target.
const MENU: [(&str, Option<Screen>); 8] = [
    ("Log a day", Some(Screen::LogDay)),
    ("Edit a day", Some(Screen::EditDay)),
    ("Repeat a day", Some(Screen::RepeatDay)),
    ("Trips", Some(Screen::Trips)),
    ("History", Some(Screen::History)),
    ("Dashboard", None),
    ("Concession periods", Some(Screen::Periods)),
    ("Import and export", Some(Screen::ImportExport)),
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
    periods: Periods,
    files: ImportExport,
    closing: bool,
    close_anyway: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, backend: Backend, today: NaiveDate) -> App {
        theme::apply(ctx);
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
            periods: Periods::default(),
            files: ImportExport::new(today),
            closing: false,
            close_anyway: false,
        }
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
            Screen::History => {}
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
            Screen::History => {}
        }
    }

    fn set_data(&mut self, data: Data) {
        self.load_error = None;
        self.edit.refresh(&data);
        self.trips.refresh(&data);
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
        for (name, target) in MENU {
            let selected = target == Some(self.screen);
            let response = nav_item(ui, name, selected, target.is_some());
            if let Some(screen) = target {
                if response.clicked() && !selected {
                    self.screen = screen;
                    self.notice = None;
                }
            } else {
                response.on_hover_text("Not built yet");
            }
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
