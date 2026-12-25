//! Concession periods: the target and reset day over time.

use chrono::NaiveDate;
use eframe::egui::{RichText, Sense, Stroke, TextEdit, Ui, vec2};

use super::theme::{P, muted};
use super::trip_form::{parse_money, text_field};
use super::widgets::*;
use super::{Action, money};
use crate::cycles::{CycleCalendar, DEFAULT_RESET_DAY, NEW_PERIOD_THRESHOLD};
use crate::model::{Period, PeriodDetails};
use crate::store::{Data, Request};

const COLUMNS: [f32; 6] = [100.0, 100.0, 80.0, 90.0, 0.0, 56.0];

fn date_text(date: NaiveDate) -> String {
    date.format("%d-%m-%Y").to_string()
}

#[derive(Clone, PartialEq, Eq)]
struct Form {
    start: String,
    end: String,
    reset_day: String,
    threshold: String,
    label: String,
}

impl Form {
    fn blank() -> Form {
        Form {
            start: String::new(),
            end: String::new(),
            reset_day: DEFAULT_RESET_DAY.to_string(),
            threshold: format!("{NEW_PERIOD_THRESHOLD:.2}"),
            label: String::new(),
        }
    }

    fn of(period: &PeriodDetails) -> Form {
        Form {
            start: date_text(period.start),
            end: period.end.map(date_text).unwrap_or_default(),
            reset_day: period.reset_day.to_string(),
            threshold: format!("{:.2}", period.threshold),
            label: period.label.clone().unwrap_or_default(),
        }
    }

    fn read(&self) -> Result<PeriodDetails, String> {
        let date = |text: &str, name: &str| {
            parse_date(text).ok_or(format!("Type the {name} date like 03-01-2027."))
        };
        let end = self.end.trim();
        PeriodDetails {
            start: date(&self.start, "start")?,
            end: if end.is_empty() {
                None
            } else {
                Some(date(end, "end")?)
            },
            reset_day: self.reset_day.trim().parse().unwrap_or(0), // 0 is refused below
            threshold: parse_money(&self.threshold)
                .ok_or("Enter the threshold, for example 122.00.")?,
            label: Some(self.label.clone()),
        }
        .validated()
        .map_err(|e| e.to_string())
    }
}

pub struct Periods {
    form: Form,
    /// The period being edited, or None when adding a new one.
    editing: Option<Period>,
    /// A period to open once unsaved changes are dealt with.
    wanted: Option<Period>,
    error: Option<String>,
}

impl Default for Periods {
    fn default() -> Periods {
        Periods {
            form: Form::blank(),
            editing: None,
            wanted: None,
            error: None,
        }
    }
}

impl Periods {
    pub fn unsaved(&self) -> bool {
        self.form
            != self
                .editing
                .as_ref()
                .map_or_else(Form::blank, |p| Form::of(&p.details))
    }

    pub fn saved(&mut self) {
        *self = Periods::default();
    }

    pub fn failed(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn refresh(&mut self, data: &Data) {
        // Close an untouched period that no longer has the values shown.
        if !self.unsaved()
            && self
                .editing
                .as_ref()
                .is_some_and(|p| !data.periods.contains(p))
        {
            *self = Periods::default();
        }
    }

    fn open(&mut self, period: Period) {
        self.form = Form::of(&period.details);
        self.editing = Some(period);
        self.error = None;
    }

    pub fn show(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        if let Some(period) = self.wanted.take() {
            if !self.unsaved() {
                self.open(period);
            } else {
                let text = "Opening another period loses what you have typed.";
                match confirm(ui.ctx(), "Discard your changes?", text, "Discard changes") {
                    Some(true) => self.open(period),
                    Some(false) => {}
                    None => self.wanted = Some(period),
                }
            }
        }
        let mut action = None;
        ui.add_enabled_ui(!saving, |ui| {
            title(
                ui,
                "Concession periods",
                "Sets the target amount and the day each cycle resets.",
            );
            ui.add_space(8.0);
            let width = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui(vec2(width - 316.0, 0.0), |ui| {
                    ui.vertical(|ui| self.table(ui, data))
                });
                ui.vertical(|ui| action = self.side(ui, data, saving));
            });
        });
        action
    }

    fn table(&mut self, ui: &mut Ui, data: &Data) {
        panel(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            table_head(
                ui,
                COLUMNS,
                ["START", "END", "RESET DAY", "THRESHOLD", "LABEL", ""],
            );
            for period in data.periods.iter().rev() {
                let p = &period.details;
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
                if self.editing.as_ref().is_some_and(|e| e.id == period.id) {
                    ui.painter().rect_filled(row, 0.0, P.tint);
                }
                ui.painter()
                    .hline(row.x_range(), row.top(), Stroke::new(1.0, P.border));
                let [start, end, reset, threshold, label, edit] = columns(row, COLUMNS);
                let texts = [
                    (start, date_text(p.start)),
                    (end, p.end.map_or("(active)".into(), date_text)),
                    (reset, p.reset_day.to_string()),
                    (threshold, money(p.threshold)),
                    (label, p.label.clone().unwrap_or_default()),
                ];
                for (rect, text) in texts.into_iter().filter(|(_, t)| !t.is_empty()) {
                    cell(ui, rect, |ui| {
                        ui.add(eframe::egui::Label::new(text).truncate())
                    });
                }
                if cell(ui, edit, |ui| small(ui, "Edit", true).clicked()) {
                    self.wanted = Some(period.clone());
                    ui.ctx().request_repaint(); // handled at the top of the next frame
                }
            }
        });
    }

    fn side(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        let mut action = None;
        panel(ui, |ui| {
            let editing = self.editing.is_some();
            heading(ui, if editing { "Edit period" } else { "New period" });
            let before = self.form.clone();
            let form = &mut self.form;
            let mut boxes = vec![("Start date", &mut form.start, "DD-MM-YYYY")];
            if editing {
                boxes.push(("End date (blank means active)", &mut form.end, "Active"));
            }
            boxes.push(("Reset day (1 to 28)", &mut form.reset_day, ""));
            boxes.push(("Threshold ($)", &mut form.threshold, ""));
            boxes.push(("Label (optional)", &mut form.label, ""));
            for (name, text, hint) in boxes {
                ui.label(name);
                text_field(ui, TextEdit::singleline(text).hint_text(hint), name);
            }
            if self.form != before {
                self.error = None;
            }
            if let Ok(details) = self.form.read() {
                if !editing {
                    ui.label(muted("Saving closes the active period the day before."));
                    ui.label(muted(effect(data, &details)));
                } else if self.unsaved() {
                    ui.label(muted(
                        "This also changes past cycles that start in this period.",
                    ));
                }
            }
            ui.add_space(4.0);
            let ready = self.unsaved() && !saving;
            let label = match (saving, editing) {
                (true, _) => "Saving...",
                (_, true) => "Save changes",
                (_, false) => "Add period",
            };
            ui.horizontal(|ui| {
                if primary(ui, label, ready).clicked() {
                    match self.form.read() {
                        Ok(details) => {
                            self.error = None;
                            action = Some(Action::Save(match self.editing.clone() {
                                Some(original) => Request::UpdatePeriod { original, details },
                                None => Request::AddPeriod(details),
                            }));
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                if (editing || self.unsaved()) && secondary(ui, "Cancel", true).clicked() {
                    *self = Periods::default();
                }
            });
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(P.under_text));
            }
        });
        action
    }
}

/// Says when a new period's target first applies.
fn effect(data: &Data, new: &PeriodDetails) -> String {
    let mut periods = data.periods.clone();
    periods.push(Period {
        id: 0,
        details: new.clone(),
    });
    let calendar = CycleCalendar::new(&periods);
    let current = calendar.cycle_containing(new.start);
    if current.start == new.start {
        return format!("First cycle: {}.", cycle_dates(&current));
    }
    let first = calendar.cycle_after(&current);
    format!(
        "The cycle in progress, {}, keeps its {} target. First new cycle: {}.",
        cycle_dates(&current),
        money(current.threshold),
        cycle_dates(&first)
    )
}
