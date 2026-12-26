//! Copy one day's trips onto other dates.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use rust_decimal::Decimal;

use super::theme::{P, bold, muted};
use super::widgets::*;
use super::{Action, count, long_date, money};
use crate::model::{DayChange, DayEntry};
use crate::store::{Data, Request};

const COLUMNS: [f32; 4] = [24.0, 0.0, 60.0, 80.0];

pub struct RepeatDay {
    source: Option<NaiveDate>,
    month: NaiveDate,
    dates: BTreeSet<NaiveDate>,
    error: Option<String>,
}

impl RepeatDay {
    pub fn new(today: NaiveDate) -> RepeatDay {
        RepeatDay {
            source: None,
            month: first_of_month(today),
            dates: BTreeSet::new(),
            error: None,
        }
    }

    pub fn saved(&mut self) {
        self.dates.clear();
        self.error = None;
    }

    pub fn failed(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn show(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        // The newest day to start with, or again if the chosen one was deleted.
        if self.source.is_none_or(|d| data.day(d).is_empty()) {
            self.source = data.days.first().map(|d| d.date);
        }
        let mut action = None;
        ui.add_enabled_ui(!saving, |ui| {
            title(
                ui,
                "Repeat a day",
                "Copy one day of trips onto other dates.",
            );
            ui.add_space(8.0);
            let width = (ui.available_width() - 16.0) / 2.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui(vec2(width, 0.0), |ui| ui.vertical(|ui| self.pick(ui, data)));
                ui.vertical(|ui| self.targets(ui, data));
            });
            ui.add_space(8.0);
            panel(ui, |ui| action = self.finish(ui, data, saving));
        });
        action
    }

    fn pick(&mut self, ui: &mut Ui, data: &Data) {
        panel(ui, |ui| {
            heading(ui, "1. Pick a past day");
            if data.days.is_empty() {
                ui.label(muted("No trips logged yet."));
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            table_head(ui, COLUMNS, ["", "DATE", "TRIPS", "TOTAL"]);
            ScrollArea::vertical()
                .id_salt("repeat-days")
                .max_height(216.0)
                .min_scrolled_height(216.0)
                .show_rows(ui, 36.0, data.days.len(), |ui, range| {
                    for day in &data.days[range] {
                        let on = self.source == Some(day.date);
                        let (row, response) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                        let name = long_date(day.date);
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &name)
                        });
                        if on || response.hovered() || response.has_focus() {
                            ui.painter().rect_filled(row, 6.0, P.tint);
                        }
                        let [dot, date, trips, total] = columns(row, COLUMNS);
                        let ring = Stroke::new(1.5, if on { P.primary } else { P.control });
                        ui.painter().circle_stroke(dot.center(), 7.0, ring);
                        if on {
                            ui.painter().circle_filled(dot.center(), 4.0, P.primary);
                        }
                        cell(ui, date, |ui| ui.label(name));
                        cell(ui, trips, |ui| ui.label(day.trips.to_string()));
                        cell(ui, total, |ui| ui.label(money(day.spent)));
                        if response.clicked() {
                            self.source = Some(day.date);
                        }
                    }
                });
            let Some(source) = self.source else { return };
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(muted(format!("Trips on {}", long_date(source))));
            for trip in data.day(source) {
                ui.horizontal(|ui| {
                    mode_pill(ui, trip.details.mode);
                    let d = &trip.details;
                    let text = format!("{} to {} · {}", d.from, d.to, money(d.fare));
                    ui.add(egui::Label::new(text).truncate());
                });
            }
        });
    }

    fn targets(&mut self, ui: &mut Ui, data: &Data) {
        panel(ui, |ui| {
            heading(ui, "2. Click the dates to copy to");
            let size = vec2((ui.available_width() - 6.0 * 6.0) / 7.0, 36.0);
            let look = |day: NaiveDate| DayLook {
                on: self.dates.contains(&day),
                dot: !data.day(day).is_empty(),
                boxed: true,
            };
            if let Some(day) = calendar(ui, &mut self.month, size, 6.0, look)
                && !self.dates.remove(&day)
            {
                self.dates.insert(day);
            }
            ui.label(muted("A dot marks a date that already has trips."));
        });
    }

    fn finish(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        let trips = self.source.map_or(&[][..], |d| data.day(d));
        let days = self.dates.len();
        let spent: Decimal = trips.iter().map(|t| t.details.fare).sum();
        let mut action = None;
        let bar = vec2(ui.available_width(), 36.0);
        ui.allocate_ui_with_layout(bar, Layout::left_to_right(Align::Center), |ui| {
            let plural = if days == 1 { "" } else { "s" };
            let text = format!(
                "{} across {days} day{plural} · {}",
                count(trips.len() * days),
                money(spent * Decimal::from(days))
            );
            ui.label(bold(text, 14.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if saving { "Saving..." } else { "Save all" };
                let ready = days > 0 && !trips.is_empty() && !saving;
                if primary(ui, label, ready).clicked() {
                    self.error = None;
                    let copy = |date: &NaiveDate| {
                        let original = data.day_entries(*date);
                        let copies = trips.iter().map(|t| DayEntry {
                            id: None,
                            details: data.places.tidy(&t.details),
                        });
                        let entries = original.iter().cloned().chain(copies).collect();
                        DayChange {
                            date: *date,
                            original,
                            entries,
                        }
                    };
                    let changes = self.dates.iter().map(copy).collect();
                    action = Some(Action::Save(Request::SaveDays(changes)));
                }
                if secondary(ui, "Clear dates", days > 0).clicked() {
                    self.dates.clear();
                }
            });
        });
        let taken: Vec<String> = self
            .dates
            .iter()
            .filter(|d| !data.day(**d).is_empty())
            .map(|d| d.format("%-d %b").to_string())
            .collect();
        if !taken.is_empty() {
            let text = format!(
                "Already has trips: {}. The copies are added after them.",
                taken.join(", ")
            );
            ui.label(RichText::new(text).color(P.threshold_text));
        }
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(P.under_text));
        }
        action
    }
}
