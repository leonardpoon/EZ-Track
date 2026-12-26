//! Search every trip, then edit or delete one.

use chrono::NaiveDate;
use eframe::egui::{self, Id, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, vec2};
use rust_decimal::Decimal;

use super::theme::{P, bold, muted};
use super::trip_form::{FormEvent, TripForm, place_field, text_field};
use super::widgets::*;
use super::{Action, count, long_date, money};
use crate::model::{Mode, Trip};
use crate::names;
use crate::store::{Data, Request};

const COLUMNS: [f32; 5] = [120.0, 64.0, 0.0, 0.0, 70.0];
const ROW: f32 = 40.0;

#[derive(Clone, Default, PartialEq, Eq)]
struct Filters {
    place: String,
    mode: Option<Mode>,
    from: String,
    to: String,
}

impl Filters {
    /// None when a date box holds something that is not a date yet.
    fn date(text: &str) -> Result<Option<NaiveDate>, ()> {
        if text.trim().is_empty() {
            Ok(None)
        } else {
            parse_date(text).map(Some).ok_or(())
        }
    }

    /// Positions of the matching trips, newest first. A date box that is not
    /// a valid date is ignored; the screen says so.
    fn apply(&self, trips: &[Trip]) -> Vec<usize> {
        let place = names::clean(&self.place).to_lowercase();
        let place_key = names::key(&self.place);
        // Any spelling of the place counts, so "Park" also finds "Pk".
        let here = |name: &str| {
            name.to_lowercase().contains(&place)
                || (!place_key.is_empty() && names::key(name).contains(&place_key))
        };
        let from = Self::date(&self.from).unwrap_or(None);
        let to = Self::date(&self.to).unwrap_or(None);
        let matches = |t: &Trip| {
            self.mode.is_none_or(|m| m == t.details.mode)
                && from.is_none_or(|d| t.date >= d)
                && to.is_none_or(|d| t.date <= d)
                && (place.is_empty() || here(&t.details.from) || here(&t.details.to))
        };
        (0..trips.len())
            .rev()
            .filter(|&i| matches(&trips[i]))
            .collect()
    }
}

struct Results {
    filters: Filters,
    rows: Vec<usize>,
    spent: Decimal,
}

struct Selected {
    original: Trip,
    date: NaiveDate,
    form: TripForm,
    error: Option<String>,
}

impl Selected {
    fn new(trip: &Trip) -> Selected {
        Selected {
            original: trip.clone(),
            date: trip.date,
            form: TripForm::editing("trip", &trip.details),
            error: None,
        }
    }

    fn changed(&self) -> bool {
        self.date != self.original.date || self.form.differs(&self.original.details)
    }
}

#[derive(Default)]
pub struct Trips {
    filters: Filters,
    /// Kept until the filters or the data change.
    results: Option<Results>,
    selected: Option<Selected>,
    /// A trip to open once unsaved changes are dealt with.
    wanted: Option<Trip>,
    confirm_delete: bool,
    to_top: bool,
}

impl Trips {
    pub fn unsaved(&self) -> bool {
        self.selected.as_ref().is_some_and(Selected::changed)
    }

    pub fn saved(&mut self) {
        self.selected = None;
    }

    pub fn failed(&mut self, message: String) {
        if let Some(selected) = &mut self.selected {
            selected.error = Some(message);
        }
    }

    pub fn refresh(&mut self, data: &Data) {
        self.results = None;
        if !self.unsaved() {
            // Same trip with its current values, or nothing if it is gone.
            let id = self.selected.take().map(|s| s.original.id);
            self.selected = data
                .trips
                .iter()
                .find(|t| Some(t.id) == id)
                .map(Selected::new);
        }
    }

    /// Shows only the trips between two dates.
    pub fn between(&mut self, from: NaiveDate, to: NaiveDate) {
        let text = |d: NaiveDate| d.format("%d-%m-%Y").to_string();
        self.filters = Filters {
            from: text(from),
            to: text(to),
            ..Filters::default()
        };
        self.to_top = true;
    }

    pub fn show(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        if let Some(trip) = self.wanted.take() {
            if !self.unsaved() {
                self.selected = Some(Selected::new(&trip));
            } else {
                let text = "Opening another trip loses the changes you have not saved.";
                match confirm(ui.ctx(), "Discard your changes?", text, "Discard changes") {
                    Some(true) => self.selected = Some(Selected::new(&trip)),
                    Some(false) => {}
                    None => self.wanted = Some(trip),
                }
            }
        }

        let mut action = None;
        ui.add_enabled_ui(!saving, |ui| {
            title(
                ui,
                "Trips",
                "Search, then click a row to edit or delete it.",
            );
            ui.add_space(4.0);
            self.search(ui, data);
            ui.add_space(8.0);
            if self
                .results
                .as_ref()
                .is_none_or(|r| r.filters != self.filters)
            {
                let rows = self.filters.apply(&data.trips);
                let spent = rows.iter().map(|&i| data.trips[i].details.fare).sum();
                self.results = Some(Results {
                    filters: self.filters.clone(),
                    rows,
                    spent,
                });
                self.to_top = true;
            }
            let width = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui(vec2(width - 276.0, 0.0), |ui| {
                    ui.vertical(|ui| self.table(ui, data));
                });
                ui.vertical(|ui| action = self.edit(ui, data, saving));
            });
        });

        if self.confirm_delete {
            let text = "This cannot be undone.";
            if let Some(yes) = confirm(ui.ctx(), "Delete this trip?", text, "Delete it") {
                self.confirm_delete = false;
                if yes {
                    let original = self.selected.as_ref()?.original.clone();
                    action = Some(Action::Save(Request::DeleteTrip { original }));
                }
            }
        }
        action
    }

    fn search(&mut self, ui: &mut Ui, data: &Data) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
        let widths = [240.0, 170.0, 130.0, 130.0, 80.0, 0.0];
        let [place, mode, from, to, reset, _] = columns(row, widths);
        let names = ["Location", "Mode", "From date", "To date"];
        for (rect, name) in [place, mode, from, to].into_iter().zip(names) {
            cell(ui, rect.with_max_y(rect.top() + 18.0), |ui| ui.label(name));
        }
        let boxed = |rect: Rect| rect.with_min_y(rect.bottom() - 34.0);
        cell(ui, boxed(place), |ui| {
            let id = Id::unique("search-place");
            place_field(
                ui,
                id,
                "Location",
                &mut self.filters.place,
                self.filters
                    .mode
                    .map_or(&data.places.all, |mode| data.places.of(mode)),
                false,
                false,
            );
        });
        cell(ui, boxed(mode), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (name, option) in [
                ("All", None),
                ("Bus", Some(Mode::Bus)),
                ("Train", Some(Mode::Train)),
            ] {
                if choice(ui, name, self.filters.mode == option).clicked() {
                    self.filters.mode = option;
                }
            }
        });
        for (rect, name, text) in [
            (from, "From date", &mut self.filters.from),
            (to, "To date", &mut self.filters.to),
        ] {
            cell(ui, boxed(rect), |ui| {
                text_field(ui, TextEdit::singleline(text).hint_text("DD-MM-YYYY"), name)
            });
        }
        cell(ui, boxed(reset), |ui| {
            if secondary(ui, "Reset", self.filters != Filters::default()).clicked() {
                self.filters = Filters::default();
            }
        });
        let dates = [&self.filters.from, &self.filters.to];
        if dates.iter().any(|t| Filters::date(t).is_err()) {
            let text = "Type dates like 25-12-2026. Unfinished dates are ignored.";
            ui.label(RichText::new(text).color(P.under_text));
        }
    }

    fn table(&mut self, ui: &mut Ui, data: &Data) {
        let Some(results) = &self.results else { return };
        let open = self.selected.as_ref().map(|s| s.original.id);
        let mut clicked = None;
        panel(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            table_head(ui, COLUMNS, ["DATE", "MODE", "FROM", "TO", "FARE"]);
            let height = (ui.ctx().content_rect().height() - 300.0).max(240.0);
            let mut area = ScrollArea::vertical()
                .id_salt("trips")
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, true]);
            if std::mem::take(&mut self.to_top) {
                area = area.vertical_scroll_offset(0.0);
            }
            area.show_rows(ui, ROW, results.rows.len(), |ui, range| {
                for &i in &results.rows[range] {
                    let trip = &data.trips[i];
                    if trip_line(ui, trip, open == Some(trip.id)).clicked() {
                        clicked = Some(trip.clone());
                    }
                }
            });
            ui.add_space(12.0);
            ui.label(bold(
                format!("{} · {}", count(results.rows.len()), money(results.spent)),
                14.0,
            ));
        });
        if let Some(trip) = clicked.filter(|t| open != Some(t.id)) {
            self.wanted = Some(trip);
            ui.ctx().request_repaint(); // handled at the top of the next frame
        }
    }

    fn edit(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        let mut action = None;
        let mut close = false;
        panel(ui, |ui| {
            let Some(selected) = &mut self.selected else {
                heading(ui, "Edit trip");
                ui.label(muted("Click a trip to edit it."));
                return;
            };
            heading(ui, &format!("Edit trip #{}", selected.original.number));
            ui.label("Date");
            date_button(ui, "trip-date", &mut selected.date);
            let ready = selected.changed() && !saving;
            let label = if saving { "Saving..." } else { "Save" };
            if let Some(FormEvent::Submit(details)) =
                selected.form.show_stacked(ui, &data.places, label, ready)
            {
                selected.error = None;
                action = Some(Action::Save(Request::UpdateTrip {
                    original: selected.original.clone(),
                    date: selected.date,
                    details,
                }));
            }
            if wide_button(ui, "Delete trip", P.under_text, P.under).clicked() {
                self.confirm_delete = true;
            }
            let label = if selected.changed() {
                "Discard changes"
            } else {
                "Close"
            };
            close = wide_button(ui, label, P.ink, P.control).clicked();
            if let Some(error) = &selected.error {
                ui.label(RichText::new(error).color(P.under_text));
            }
        });
        if close {
            self.selected = None;
        }
        action
    }
}

/// One clickable table line, also used by History.
pub fn trip_line(ui: &mut Ui, trip: &Trip, selected: bool) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let trip_name = format!("Trip {}", trip.number);
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &trip_name));
    if selected || response.hovered() {
        ui.painter().rect_filled(row, 0.0, P.tint);
    }
    ui.painter()
        .hline(row.x_range(), row.top(), Stroke::new(1.0, P.border));
    let [date, mode, from, to, fare] = columns(row, COLUMNS);
    cell(ui, date, |ui| ui.label(long_date(trip.date)));
    cell(ui, mode, |ui| mode_pill(ui, trip.details.mode));
    for (rect, text) in [(from, &trip.details.from), (to, &trip.details.to)] {
        cell(ui, rect, |ui| ui.add(egui::Label::new(text).truncate()));
    }
    cell(ui, fare, |ui| ui.label(money(trip.details.fare)));
    response
}

fn wide_button(ui: &mut Ui, text: &str, ink: egui::Color32, line: egui::Color32) -> egui::Response {
    let button = egui::Button::new(bold(text, 14.0).color(ink)).stroke(Stroke::new(1.0, line));
    ui.add_sized(vec2(ui.available_width(), 36.0), button)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TripDetails;

    fn trips() -> Vec<Trip> {
        let list = [
            ("2026-12-01", Mode::Bus, "Clementi", "Dover"),
            ("2026-12-02", Mode::Train, "Dover", "Buona Vista"),
            ("2026-12-03", Mode::Bus, "SIM", "Opp Clementi Stn"),
        ];
        let make = |(i, (date, mode, from, to)): (usize, &(&str, Mode, &str, &str))| Trip {
            id: i as i32,
            number: i + 1,
            date: date.parse().unwrap(),
            details: TripDetails {
                mode: *mode,
                from: (*from).into(),
                to: (*to).into(),
                fare: 1.into(),
            },
            created_at: None,
        };
        list.iter().enumerate().map(make).collect()
    }

    #[test]
    fn filters_combine_and_newest_is_first() {
        let find = |f: Filters| f.apply(&trips());
        let base = Filters::default();
        assert_eq!(find(base.clone()), [2, 1, 0]);
        assert_eq!(
            find(Filters {
                place: " clementi".into(),
                ..base.clone()
            }),
            [2, 0]
        );
        assert_eq!(
            find(Filters {
                mode: Some(Mode::Train),
                ..base.clone()
            }),
            [1]
        );
        let days = Filters {
            from: "02-12-2026".into(),
            to: "02-12-2026".into(),
            ..base.clone()
        };
        assert_eq!(find(days), [1]);
        assert_eq!(
            find(Filters {
                from: "02-12".into(),
                ..base
            }),
            [2, 1, 0],
            "unfinished date"
        );
    }
}
