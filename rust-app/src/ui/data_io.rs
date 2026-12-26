//! Import trips from Excel, export them to CSV.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use chrono::{Datelike, NaiveDate};
use eframe::egui::{self, Align, Button, Layout, RichText, ScrollArea, Sense, Stroke, Ui, vec2};

use super::theme::{P, bold, muted};
use super::widgets::*;
use super::{Action, count, money};
use crate::error::Error;
use crate::files::{self, Scope, Workbook};
use crate::model::NewTrip;
use crate::store::{Data, Request};

const PREVIEW: [f32; 5] = [60.0, 0.0, 0.0, 56.0, 90.0];

enum FileEvent {
    Opened(PathBuf, Result<Workbook, Error>),
    Exported(Result<PathBuf, String>, usize),
    /// The file dialog was closed without choosing.
    Cancelled,
}

struct Import {
    name: String,
    book: Workbook,
    /// For each trip in the file: does it look already saved?
    repeats: Vec<bool>,
    skip_repeats: bool,
}

impl Import {
    fn chosen(&self) -> Vec<NewTrip> {
        let keep = |(trip, repeat): (&NewTrip, &bool)| {
            (!(self.skip_repeats && *repeat)).then(|| trip.clone())
        };
        self.book
            .trips
            .iter()
            .zip(&self.repeats)
            .filter_map(keep)
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    AllTime,
    Months,
    Years,
}

pub struct ImportExport {
    tab: Tab,
    year: i32,
    months: BTreeSet<(i32, u32)>,
    years: BTreeSet<i32>,
    export_note: Option<Result<String, String>>,
    import: Option<Import>,
    import_error: Option<String>,
    /// A file dialog or file work in progress on another thread.
    busy: Option<mpsc::Receiver<FileEvent>>,
}

impl ImportExport {
    pub fn new(today: NaiveDate) -> ImportExport {
        ImportExport {
            tab: Tab::Months,
            year: today.year(),
            months: BTreeSet::new(),
            years: BTreeSet::new(),
            export_note: None,
            import: None,
            import_error: None,
            busy: None,
        }
    }

    pub fn saved(&mut self) {
        self.import = None;
    }

    pub fn failed(&mut self, message: String) {
        self.import_error = Some(message);
    }

    pub fn refresh(&mut self, data: &Data) {
        if let Some(import) = &mut self.import {
            import.repeats = files::already_saved(&import.book.trips, &data.trips);
        }
    }

    /// Runs file work away from the window, so it never freezes.
    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> FileEvent + Send + 'static) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
        self.busy = Some(receiver);
    }

    fn receive(&mut self, data: &Data) {
        let Some(receiver) = &self.busy else { return };
        let event = match receiver.try_recv() {
            Ok(event) => event,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => FileEvent::Cancelled,
        };
        self.busy = None;
        match event {
            FileEvent::Cancelled => {}
            FileEvent::Opened(path, Ok(mut book)) => {
                for trip in &mut book.trips {
                    trip.details = data.places.tidy(&trip.details);
                }
                self.import_error = None;
                self.import = Some(Import {
                    name: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                    repeats: files::already_saved(&book.trips, &data.trips),
                    book,
                    skip_repeats: true,
                });
            }
            FileEvent::Opened(_, Err(error)) => {
                self.import = None;
                self.import_error = Some(error.to_string());
            }
            FileEvent::Exported(result, trips) => {
                self.export_note = Some(
                    result.map(|path| format!("Exported {} to {}", count(trips), path.display())),
                );
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        self.receive(data);
        let mut action = None;
        ui.add_enabled_ui(!saving && self.busy.is_none(), |ui| {
            title(ui, "Import and export", "");
            ui.add_space(8.0);
            let width = (ui.available_width() - 16.0) / 2.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui(vec2(width, 0.0), |ui| {
                    ui.vertical(|ui| panel(ui, |ui| self.export(ui, data)));
                });
                ui.vertical(|ui| panel(ui, |ui| action = self.import(ui, saving)));
            });
        });
        action
    }

    fn scope(&self) -> Scope {
        match self.tab {
            Tab::AllTime => Scope::AllTime,
            Tab::Months => Scope::Months(self.months.clone()),
            Tab::Years => Scope::Years(self.years.clone()),
        }
    }

    fn export(&mut self, ui: &mut Ui, data: &Data) {
        heading(ui, "Export CSV");
        let before = (self.tab, self.months.len(), self.years.len());
        ui.horizontal(|ui| {
            for (name, tab) in [
                ("All time", Tab::AllTime),
                ("Months", Tab::Months),
                ("Years", Tab::Years),
            ] {
                if choice(ui, name, self.tab == tab).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.add_space(4.0);
        // Cycle years and calendar years can differ at the edges, so use both.
        let mut years: BTreeSet<i32> = data.history.iter().map(|r| r.cycle.month().0).collect();
        years.extend(data.trips.iter().map(|t| t.date.year()));
        match self.tab {
            Tab::AllTime => {
                ui.label(muted("Every trip on record, whatever its date or cycle."));
            }
            Tab::Months => self.pick_months(ui, data, &years),
            Tab::Years => {
                for &year in years.iter().rev() {
                    let trips =
                        files::in_scope(&data.trips, &data.calendar, &Scope::Years([year].into()));
                    let on = self.years.contains(&year);
                    let text = format!("{year} · {}", count(trips.len()));
                    let size = vec2(ui.available_width(), 40.0);
                    if ui.add_sized(size, choice_button(&text, on)).clicked() {
                        toggle(&mut self.years, year);
                    }
                }
                ui.label(muted("A year takes every trip dated 1 Jan to 31 Dec."));
            }
        }
        if before != (self.tab, self.months.len(), self.years.len()) {
            self.export_note = None;
        }

        ui.add_space(4.0);
        let trips = files::in_scope(&data.trips, &data.calendar, &self.scope());
        ui.horizontal(|ui| {
            let ready = !trips.is_empty();
            if primary(ui, "Export CSV", ready).clicked() {
                self.export_note = None;
                match files::to_csv(&trips) {
                    Ok(bytes) => {
                        let rows = trips.len();
                        self.start(ui.ctx(), move || save_csv(bytes, rows));
                    }
                    Err(error) => self.export_note = Some(Err(error.to_string())),
                }
            }
            ui.label(bold(self.describe(trips.len()), 14.0));
        });
        match &self.export_note {
            Some(Ok(text)) => ui.label(RichText::new(text).color(P.met_text)),
            Some(Err(text)) => ui.label(RichText::new(text).color(P.under_text)),
            None => ui.label(muted("One file, oldest trip first.")),
        };
    }

    fn describe(&self, trips: usize) -> String {
        let what = match self.tab {
            Tab::AllTime => "All time".into(),
            Tab::Months if self.months.len() == 1 => "1 month".into(),
            Tab::Months => format!("{} months", self.months.len()),
            Tab::Years if self.years.len() == 1 => "1 year".into(),
            Tab::Years => format!("{} years", self.years.len()),
        };
        format!("{what} · {}", count(trips))
    }

    fn pick_months(&mut self, ui: &mut Ui, data: &Data, years: &BTreeSet<i32>) {
        if !years.contains(&self.year)
            && let Some(last) = years.last()
        {
            self.year = *last;
        }
        ui.horizontal_wrapped(|ui| {
            for &year in years {
                if choice(ui, &year.to_string(), self.year == year).clicked() {
                    self.year = year;
                }
            }
        });
        let size = vec2((ui.available_width() - 16.0) / 3.0, 72.0);
        for quarter in 0..4 {
            ui.horizontal(|ui| {
                for month in quarter * 3 + 1..=quarter * 3 + 3 {
                    self.month_card(ui, data, month, size);
                }
            });
        }
        ui.horizontal(|ui| {
            if small(ui, &format!("Select all of {}", self.year), true).clicked() {
                self.months.extend((1..=12).map(|m| (self.year, m)));
            }
            if small(ui, "Clear", !self.months.is_empty()).clicked() {
                self.months.clear();
            }
        });
        ui.label(muted(
            "A month is one concession cycle, from its reset day.",
        ));
    }

    fn month_card(&mut self, ui: &mut Ui, data: &Data, month: u32, size: egui::Vec2) {
        let key = (self.year, month);
        let on = self.months.contains(&key);
        let cycles = data.calendar.cycles_in_month(self.year, month);
        let (Some(first), Some(last)) = (cycles.first(), cycles.last()) else {
            return;
        };
        let trips = data.between(first.start, last.end).len();
        let name = first.start.format("%B").to_string();

        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &name));
        let active = response.hovered() || response.has_focus();
        let fill = if on || active { P.tint } else { P.panel };
        let line = if on {
            Stroke::new(2.0, P.primary)
        } else {
            Stroke::new(1.0, if active { P.primary } else { P.control })
        };
        ui.painter()
            .rect(rect, 6.0, fill, line, egui::StrokeKind::Inside);
        let inner = rect.shrink2(vec2(10.0, 8.0));
        let layout = Layout::top_down(Align::Min);
        // A separate child, so its text does not move the next card.
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(bold(name, 14.0));
        let mut to = last.end.format("%-d %b").to_string();
        if last.end.year() != self.year {
            to += &format!(" {}", last.end.year());
        }
        let dates = format!("{} to {to}", first.start.format("%-d %b"));
        ui.add(egui::Label::new(RichText::new(dates).size(12.0)).truncate());
        ui.label(muted(count(trips)).size(12.0));
        if response.clicked() {
            toggle(&mut self.months, key);
        }
    }

    fn import(&mut self, ui: &mut Ui, saving: bool) -> Option<Action> {
        heading(ui, "Import from Excel");
        let (zone, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 100.0), Sense::click());
        let text = "Drop an .xlsx or .xlsm file, or browse";
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
        let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
        let fill = if hovering || response.hovered() {
            P.tint
        } else {
            P.inset
        };
        ui.painter().rect_filled(zone, 12.0, fill);
        dashed_outline(ui, zone);
        let font = egui::FontId::proportional(14.0);
        ui.painter().text(
            zone.center(),
            egui::Align2::CENTER_CENTER,
            text,
            font,
            P.ink,
        );

        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if self.busy.is_none() {
            if let Some(path) = dropped {
                self.start(ui.ctx(), move || open(path));
            } else if response.clicked() {
                self.start(ui.ctx(), || {
                    let dialog = rfd::FileDialog::new().add_filter("Excel", &["xlsx", "xlsm"]);
                    dialog.pick_file().map_or(FileEvent::Cancelled, open)
                });
            }
        }
        if let Some(error) = &self.import_error {
            ui.label(RichText::new(error).color(P.under_text));
        }

        let import = self.import.as_mut()?;
        heading(ui, &format!("Preview of {}", import.name));
        let repeats = import.repeats.iter().filter(|r| **r).count();
        if repeats > 0 {
            let text = format!("Leave out {} you already saved", count(repeats));
            ui.checkbox(&mut import.skip_repeats, text);
        }
        let chosen = import.chosen();
        if !chosen.is_empty() {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                table_head(ui, PREVIEW, ["MODE", "FROM", "TO", "FARE", "DATE"]);
                ScrollArea::vertical()
                    .id_salt("preview")
                    .max_height(216.0)
                    .min_scrolled_height(216.0)
                    .show_rows(ui, 36.0, chosen.len(), |ui, range| {
                        chosen[range].iter().for_each(|trip| preview_line(ui, trip));
                    });
            });
        }
        ui.label(format!(
            "Ready: {}. Skipped: {} row{}.",
            count(chosen.len()),
            import.book.skipped.len(),
            if import.book.skipped.len() == 1 {
                ""
            } else {
                "s"
            }
        ));
        if !import.book.skipped.is_empty() {
            let show = egui::CollapsingHeader::new("Show skipped rows").id_salt("skipped");
            show.show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("skipped-rows")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for (place, why) in &import.book.skipped {
                            ui.label(muted(format!("{place}: {why}")));
                        }
                    });
            });
        }
        let mut action = None;
        let mut cancel = false;
        ui.horizontal(|ui| {
            let label = if saving {
                "Importing...".into()
            } else {
                format!("Import {}", count(chosen.len()))
            };
            if primary(ui, &label, !chosen.is_empty() && !saving).clicked() {
                action = Some(Action::Save(Request::InsertTrips(chosen)));
            }
            cancel = secondary(ui, "Cancel", true).clicked();
        });
        if action.is_some() {
            self.import_error = None;
        }
        if cancel {
            self.import = None;
            self.import_error = None;
        }
        action
    }
}

fn open(path: PathBuf) -> FileEvent {
    let book = files::read_workbook(&path);
    FileEvent::Opened(path, book)
}

fn save_csv(bytes: Vec<u8>, trips: usize) -> FileEvent {
    let dialog = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_file_name("transit_export.csv");
    let Some(path) = dialog.save_file() else {
        return FileEvent::Cancelled;
    };
    let result = std::fs::write(&path, bytes).map_err(|error| match error.kind() {
        std::io::ErrorKind::PermissionDenied => {
            "Could not write the file. Is it open in Excel?".to_string()
        }
        _ if error.raw_os_error() == Some(32) => {
            "Could not write the file. Close it in Excel, then try again.".to_string()
        }
        _ => format!("Could not write the file: {error}"),
    });
    FileEvent::Exported(result.map(|()| path), trips)
}

fn toggle<T: Ord>(set: &mut BTreeSet<T>, value: T) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

fn choice_button(text: &str, on: bool) -> Button<'static> {
    let label = if on {
        bold(text, 14.0)
    } else {
        RichText::new(text)
    };
    let button = Button::new(label);
    if on {
        button.fill(P.tint).stroke(Stroke::new(2.0, P.primary))
    } else {
        button
    }
}

fn preview_line(ui: &mut Ui, trip: &NewTrip) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    ui.painter()
        .hline(row.x_range(), row.top(), Stroke::new(1.0, P.border));
    let [mode, from, to, fare, date] = columns(row, PREVIEW);
    let d = &trip.details;
    cell(ui, mode, |ui| mode_pill(ui, d.mode));
    let texts = [
        (from, d.from.clone()),
        (to, d.to.clone()),
        (fare, money(d.fare)),
        (date, trip.date.format("%d-%m-%Y").to_string()),
    ];
    for (rect, text) in texts {
        cell(ui, rect, |ui| ui.add(egui::Label::new(text).truncate()));
    }
}
