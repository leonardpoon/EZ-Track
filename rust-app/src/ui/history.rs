//! One row per concession cycle, newest first.

use chrono::NaiveDate;
use eframe::egui::{self, Align, ComboBox, Layout, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use rust_decimal::Decimal;

use super::theme::{P, bold, muted};
use super::trips::trip_line;
use super::widgets::*;
use super::{Action, count, money};
use crate::store::Data;
use crate::summary::{CycleSummary, Totals};

const COLUMNS: [f32; 8] = [0.0, 0.0, 90.0, 90.0, 60.0, 50.0, 50.0, 80.0];

#[derive(Default)]
pub struct History {
    year: Option<i32>,
    /// Start date of the cycle whose trips are shown.
    open: Option<NaiveDate>,
}

impl History {
    pub fn show(&mut self, ui: &mut Ui, data: &Data) -> Option<Action> {
        let mut action = None;
        let mut years: Vec<i32> = data
            .history
            .iter()
            .rev()
            .map(|r| r.cycle.month().0)
            .collect();
        years.dedup();
        ui.horizontal(|ui| {
            title(
                ui,
                "History",
                "One row per concession cycle. Click a row to see its trips.",
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let name = |y: Option<i32>| y.map_or("All years".into(), |y| y.to_string());
                let filter = ComboBox::from_id_salt("history-year")
                    .selected_text(bold(name(self.year), 14.0))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.year, None, name(None));
                        for year in years {
                            ui.selectable_value(&mut self.year, Some(year), name(Some(year)));
                        }
                    });
                ui.ctx()
                    .accesskit_node_builder(filter.response.id, |node| node.set_label("Year"));
            });
        });
        ui.add_space(8.0);
        let shown: Vec<&CycleSummary> = data
            .history
            .iter()
            .rev()
            .filter(|r| self.year.is_none_or(|y| y == r.cycle.month().0))
            .collect();
        panel(ui, |ui| {
            if shown.is_empty() {
                ui.label(muted("No trips logged yet."));
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let names = [
                "MONTH", "CYCLE", "TOTAL", "PROFIT", "TRIPS", "BUS", "TRAIN", "FAVOURED",
            ];
            table_head(ui, COLUMNS, names);
            for row in shown {
                let open = self.open == Some(row.cycle.start);
                if cycle_line(ui, row, open).clicked() {
                    self.open = (!open).then_some(row.cycle.start);
                }
                if open {
                    self.details(ui, data, row, &mut action);
                }
            }
        });
        action
    }

    fn details(&self, ui: &mut Ui, data: &Data, row: &CycleSummary, action: &mut Option<Action>) {
        egui::Frame::new()
            .fill(P.inset)
            .inner_margin(12)
            .show(ui, |ui| {
                let trips = data.between(row.cycle.start, row.cycle.end);
                ui.horizontal(|ui| {
                    ui.label(muted(count(trips.len())));
                    if ui.link("Open in Trips to edit").clicked() {
                        *action = Some(Action::OpenTrips(row.cycle.start, row.cycle.end));
                    }
                });
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .id_salt(row.cycle.start)
                    .max_height(320.0)
                    .min_scrolled_height(320.0)
                    .auto_shrink([false, true])
                    .show_rows(ui, 40.0, trips.len(), |ui, range| {
                        for i in range {
                            trip_line(ui, &trips[trips.len() - 1 - i], false);
                        }
                    });
            });
    }
}

fn favoured(totals: &Totals) -> &'static str {
    match totals.bus.cmp(&totals.train) {
        std::cmp::Ordering::Greater => "Bus",
        std::cmp::Ordering::Less => "Train",
        std::cmp::Ordering::Equal => "Tied",
    }
}

fn cycle_line(ui: &mut Ui, row: &CycleSummary, open: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let month = row.cycle.start.format("%B %Y").to_string();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &month));
    if open || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 0.0, P.tint);
    }
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, P.border));
    let profit = row.profit();
    let (sign, color) = if profit >= Decimal::ZERO {
        ("+", P.met_text)
    } else {
        ("", P.under_text)
    };
    let t = &row.totals;
    let texts = [
        if open {
            bold(month, 14.0)
        } else {
            RichText::new(month)
        },
        RichText::new(cycle_dates(&row.cycle)),
        RichText::new(money(t.spent)),
        RichText::new(format!("{sign}{}", money(profit))).color(color),
        RichText::new(t.trips().to_string()),
        RichText::new(t.bus.to_string()),
        RichText::new(t.train.to_string()),
        RichText::new(favoured(t)),
    ];
    for (rect, text) in columns(rect, COLUMNS).into_iter().zip(texts) {
        cell(ui, rect, |ui| ui.add(egui::Label::new(text).truncate()));
    }
    response
}
