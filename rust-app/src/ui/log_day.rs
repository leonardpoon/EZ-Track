//! Home screen: every trip for one date, saved together.

use chrono::{Days, NaiveDate};
use eframe::egui::{self, Align, Id, Layout, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use rust_decimal::Decimal;

use super::theme::{P, bold, muted};
use super::trip_form::{FormEvent, TripForm};
use super::widgets::*;
use super::{Action, count, discard_button, long_date, money};
use crate::model::{DayEntry, TripDetails};
use crate::store::{Data, Request};
use crate::summary::cycle_summary;

const COLUMNS: [f32; 6] = [16.0, 64.0, 0.0, 0.0, 70.0, 78.0];

pub struct LogDay {
    date: NaiveDate,
    /// New trips, not saved yet. They follow the date when it is changed.
    rows: Vec<TripDetails>,
    form: TripForm,
    error: Option<String>,
    choosing: bool,
}

impl LogDay {
    pub fn new(today: NaiveDate) -> LogDay {
        LogDay {
            date: today,
            rows: Vec::new(),
            form: TripForm::new("log"),
            error: None,
            choosing: false,
        }
    }

    pub fn unsaved(&self) -> bool {
        !self.rows.is_empty() || self.form.has_text()
    }

    pub fn saved(&mut self) {
        self.rows.clear();
        self.error = None;
    }

    pub fn failed(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn show(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        let mut action = None;
        ui.add_enabled_ui(!saving, |ui| {
            ui.horizontal(|ui| {
                title(
                    ui,
                    "Log a day",
                    "Add every trip for one date, then save once.",
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary(ui, ">", true).on_hover_text("Next day").clicked() {
                        self.date = self.date + Days::new(1);
                    }
                    date_button(ui, "log-date", &mut self.date);
                    if secondary(ui, "<", true)
                        .on_hover_text("Previous day")
                        .clicked()
                    {
                        self.date = self.date - Days::new(1);
                    }
                });
            });
            ui.add_space(8.0);

            let width = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui(vec2(width - 316.0, 0.0), |ui| {
                    ui.vertical(|ui| action = self.trips(ui, data, saving));
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    self.side(ui, data);
                });
            });
        });
        if self.choosing {
            self.choose_day(ui.ctx(), data);
        }
        action
    }

    fn trips(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        let mut action = None;
        let stored = data.day(self.date);
        panel(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            heading(ui, "Trips for this day");
            if !stored.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(muted(format!(
                        "{} already saved. New ones go after them.",
                        count(stored.len())
                    )));
                    if ui.link("Edit this day").clicked() {
                        action = Some(Action::OpenDay(self.date));
                    }
                });
            }
            table_head(ui, COLUMNS, ["", "MODE", "FROM", "TO", "FARE", ""]);
            for trip in stored {
                trip_row(ui, &trip.details, |ui, _| {
                    ui.label(muted("Saved").size(12.0));
                });
            }
            let list = Id::unique("log-rows");
            let mut remove = None;
            let mut rects = Vec::new();
            for (i, details) in self.rows.iter().enumerate() {
                rects.push(trip_row(ui, details, |ui, grip| {
                    drag_handle(ui, grip, list, i, true);
                    if small(ui, "Remove", true).clicked() {
                        remove = Some(i);
                    }
                }));
            }
            if let Some((from, to)) = reorder(ui, list, &rects) {
                move_item(&mut self.rows, from, to);
            }
            if let Some(i) = remove {
                self.rows.remove(i);
            }

            ui.separator();
            if let Some(FormEvent::Submit(details)) = self.form.show(ui, &data.places, "Add", false)
            {
                self.rows.push(details);
                self.form.clear();
                self.form.focus_from();
                self.error = None;
            }
            ui.add_space(8.0);

            let spent: Decimal = self.rows.iter().map(|r| r.fare).sum();
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let new = if stored.is_empty() { "" } else { " new" };
                    let trips = count(self.rows.len()).replacen(' ', &format!("{new} "), 1);
                    ui.label(bold(format!("{trips} · {}", money(spent)), 14.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ready = !self.rows.is_empty() && !saving;
                        let label = if saving { "Saving..." } else { "Save day" };
                        if primary(ui, label, ready).clicked() {
                            action = self.save(data);
                        }
                        if discard_button(ui, "Clear", self.unsaved()) {
                            self.rows.clear();
                            self.form.clear();
                            self.error = None;
                        }
                    });
                },
            );
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(P.under_text));
            }
        });
        action
    }

    fn save(&mut self, data: &Data) -> Option<Action> {
        if self.form.has_text() {
            self.error = Some(
                "There is a trip you have not added yet. Add it or clear its boxes first.".into(),
            );
            return None;
        }
        let original = data.day_entries(self.date);
        let mut entries = original.clone();
        entries.extend(self.rows.iter().map(|d| DayEntry {
            id: None,
            details: d.clone(),
        }));
        Some(Action::Save(Request::SaveDay {
            date: self.date,
            original,
            entries,
        }))
    }

    fn side(&mut self, ui: &mut Ui, data: &Data) {
        let routes = data.recent_routes(5);
        if !routes.is_empty() {
            panel(ui, |ui| {
                heading(ui, "Quick add a recent route");
                for route in routes {
                    let text = format!(
                        "{} · {} to {} · {}",
                        route.mode.as_str(),
                        route.from,
                        route.to,
                        money(route.fare)
                    );
                    let button = egui::Button::new(&text)
                        .min_size(vec2(ui.available_width(), 36.0))
                        .truncate();
                    if ui.add(button).on_hover_text(&text).clicked() {
                        self.rows.push(route);
                    }
                }
            });
        }
        panel(ui, |ui| {
            heading(ui, "Start from a past day");
            ui.label(muted("Copy its trips here, then adjust."));
            self.choosing |= secondary(ui, "Choose day", !data.days.is_empty()).clicked();
        });
        panel(ui, |ui| {
            let summary = cycle_summary(&data.trips, data.calendar.cycle_containing(self.date));
            let (cycle, spent) = (&summary.cycle, summary.totals.spent);
            heading(ui, "This cycle");
            ui.label(muted(format!(
                "{} to {}",
                cycle.start.format("%-d %b"),
                cycle.end.format("%-d %b %Y")
            )));
            ui.label(bold(
                format!("{} / {}", money(spent), money(cycle.threshold)),
                21.0,
            ));
            let part = f32::try_from(spent / cycle.threshold)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            let met = summary.profit() >= Decimal::ZERO;
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            ui.painter().rect_filled(bar, 4.0, P.track);
            let filled = bar.with_max_x(bar.left() + bar.width() * part);
            ui.painter()
                .rect_filled(filled, 4.0, if met { P.met } else { P.primary });
            if met {
                let saved = format!("Covered! Saved {}", money(summary.profit()));
                ui.label(RichText::new(saved).color(P.met_text));
            } else {
                ui.label(muted(format!("Need {} more", money(-summary.profit()))));
            }
        });
    }

    fn choose_day(&mut self, ctx: &egui::Context, data: &Data) {
        let modal = dialog(Id::unique("choose-day")).show(ctx, |ui| {
            ui.set_width(340.0);
            heading(ui, "Start from a past day");
            let mut picked = None;
            ScrollArea::vertical()
                .max_height(360.0)
                .min_scrolled_height(360.0)
                .show_rows(ui, 32.0, data.days.len(), |ui, range| {
                    for day in &data.days[range] {
                        let text = format!(
                            "{} · {} · {}",
                            long_date(day.date),
                            count(day.trips),
                            money(day.spent)
                        );
                        let button = egui::Button::new(text).stroke(Stroke::NONE);
                        if ui
                            .add_sized(vec2(ui.available_width(), 32.0), button)
                            .clicked()
                        {
                            picked = Some(day.date);
                        }
                    }
                });
            if let Some(date) = picked {
                self.rows
                    .extend(data.day(date).iter().map(|t| t.details.clone()));
            }
            picked.is_some() | secondary(ui, "Cancel", true).clicked()
        });
        if modal.inner || modal.should_close() {
            self.choosing = false;
        }
    }
}

/// One table line. `end` draws the last cell and gets the grip's rectangle.
fn trip_row(ui: &mut Ui, trip: &TripDetails, end: impl FnOnce(&mut Ui, egui::Rect)) -> egui::Rect {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    ui.painter()
        .hline(row.x_range(), row.top(), Stroke::new(1.0, P.border));
    let [grip, mode, from, to, fare, last] = columns(row, COLUMNS);
    cell(ui, mode, |ui| mode_pill(ui, trip.mode));
    for (rect, text) in [(from, &trip.from), (to, &trip.to)] {
        cell(ui, rect, |ui| ui.add(egui::Label::new(text).truncate()));
    }
    cell(ui, fare, |ui| ui.label(money(trip.fare)));
    cell(ui, last, |ui| end(ui, grip));
    row
}
