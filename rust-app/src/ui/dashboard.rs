//! Spending at a glance. Charts are drawn by hand to match the design.

use chrono::{Datelike, NaiveDate, Weekday};
use eframe::egui::{
    self, Align, Align2, Color32, ComboBox, CornerRadius, FontId, Layout, Pos2, Rect, RichText,
    Sense, Stroke, Ui, pos2, vec2,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};

use super::theme::{P, bold, muted};
use super::widgets::*;
use super::{count, long_date, money};
use crate::insights::{self, Overall, Route};
use crate::model::Mode;
use crate::store::{Data, DayTotal};
use crate::summary::{CycleSummary, Totals, cycle_summary};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

type Years = std::collections::BTreeMap<i32, [Option<Decimal>; 12]>;

/// Everything shown, kept until the year or the data changes.
struct Figures {
    year: Option<i32>,
    overall: Overall,
    cycles: Vec<CycleSummary>,
    modes: Totals,
    routes: Vec<Route>,
    days: Vec<DayTotal>,
    heat: (NaiveDate, NaiveDate),
    years: Years,
}

impl Figures {
    fn new(data: &Data, year: Option<i32>, last_trip: NaiveDate) -> Figures {
        let whole = |y: i32| {
            (
                NaiveDate::from_ymd_opt(y, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(y, 12, 31).unwrap(),
            )
        };
        let trips = match year.map(whole) {
            Some((from, to)) => data.between(from, to),
            None => &data.trips[..],
        };
        let cycles = match year {
            Some(year) => data
                .history
                .iter()
                .filter(|c| c.cycle.month().0 == year)
                .cloned()
                .collect(),
            None => data.history[data.history.len().saturating_sub(12)..].to_vec(),
        };
        let in_year = |d: &&DayTotal| year.is_none_or(|y| d.date.year() == y);
        Figures {
            year,
            overall: Overall::new(&data.history, trips, year),
            cycles,
            modes: trips.iter().collect(),
            routes: insights::top_routes(trips, 5),
            days: insights::top_days(data.days.iter().filter(in_year), 5),
            heat: insights::heat_range(year, last_trip),
            years: insights::months_by_year(&data.trips),
        }
    }
}

pub struct Dashboard {
    today: NaiveDate,
    year: Option<i32>,
    figures: Option<Figures>,
}

impl Dashboard {
    pub fn new(today: NaiveDate) -> Dashboard {
        Dashboard {
            today,
            year: None,
            figures: None,
        }
    }

    pub fn refresh(&mut self) {
        self.figures = None;
    }

    pub fn show(&mut self, ui: &mut Ui, data: &Data) {
        let Some(last_trip) = data.trips.last().map(|t| t.date) else {
            title(ui, "Dashboard", "");
            ui.label(muted("No trips logged yet."));
            return;
        };
        if self.figures.as_ref().is_none_or(|f| f.year != self.year) {
            self.figures = Some(Figures::new(data, self.year, last_trip));
        }
        let f = self.figures.as_ref().unwrap();
        let mut year = self.year;
        ui.horizontal(|ui| {
            title(
                ui,
                "Dashboard",
                "Spent and trips use the calendar year. Saved, covered and average use cycles starting in it.",
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let name = |y: Option<i32>| y.map_or("All years".into(), |y| y.to_string());
                let filter = ComboBox::from_id_salt("dashboard-year")
                    .selected_text(bold(name(year), 14.0))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut year, None, name(None));
                        for y in f.years.keys().rev() {
                            ui.selectable_value(&mut year, Some(*y), name(Some(*y)));
                        }
                    });
                ui.ctx()
                    .accesskit_node_builder(filter.response.id, |node| node.set_label("Year"));
            });
        });
        ui.spacing_mut().item_spacing.y = 16.0;
        cycle_card(
            ui,
            &cycle_summary(&data.trips, data.calendar.cycle_containing(self.today)),
        );
        tiles(ui, &f.overall);

        let wide = ui.available_width() - 316.0;
        two_columns(
            ui,
            wide,
            |ui| {
                heading(
                    ui,
                    &match f.year {
                        Some(year) => format!("Monthly spending, {year}"),
                        None => format!("Monthly spending, last {} cycles", f.cycles.len()),
                    },
                );
                cycle_bars(ui, &f.cycles);
                ui.label(
                    muted("Green met the target, red did not. A month is one cycle.").size(12.0),
                );
            },
            |ui| {
                heading(ui, "Bus vs train (trips)");
                donut(ui, &f.modes);
            },
        );
        two_columns(
            ui,
            wide,
            |ui| {
                heading(
                    ui,
                    &match f.year {
                        Some(year) => format!("Daily spending, {year}"),
                        None => "Daily spending, last 12 months".into(),
                    },
                );
                heatmap(ui, data, f.heat);
                ui.add_space(8.0);
                heading(ui, "Highest spend days");
                top_days(ui, &f.days);
            },
            |ui| {
                heading(ui, "Top routes");
                top_routes(ui, &f.routes);
            },
        );
        panel(ui, |ui| {
            heading(ui, "Year over year");
            year_lines(ui, &f.years);
            ui.label(muted("Calendar months, 1st to last day.").size(12.0));
        });
        self.year = year;
    }
}

/// A wide panel and a 300px one side by side.
fn two_columns(ui: &mut Ui, wide: f32, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(16.0, 8.0);
        ui.allocate_ui(vec2(wide, 0.0), |ui| ui.vertical(|ui| panel(ui, left)));
        ui.vertical(|ui| panel(ui, right));
    });
}

fn tiles(ui: &mut Ui, all: &Overall) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
    let tiles = [
        ("TOTAL SPENT", thousands(&money(all.totals.spent))),
        ("TOTAL SAVED", thousands(&money(all.saved))),
        (
            "MONTHS COVERED",
            format!("{} / {}", all.covered, all.cycles),
        ),
        ("TOTAL TRIPS", thousands(&all.totals.trips().to_string())),
        ("AVG PER MONTH", thousands(&money(all.average()))),
    ];
    for (rect, (name, value)) in columns(row, [0.0; 5]).into_iter().zip(tiles) {
        let border = Stroke::new(1.0, P.border);
        ui.painter()
            .rect(rect, 12.0, P.panel, border, egui::StrokeKind::Inside);
        let inner = rect.shrink2(vec2(16.0, 14.0));
        let layout = Layout::top_down(Align::Min);
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(muted(name).size(12.0));
        ui.label(bold(value, 21.0));
    }
}

/// "$5589.58" to "$5,589.58"
fn thousands(text: &str) -> String {
    let whole = text.find('.').unwrap_or(text.len());
    let digits = text[..whole].chars().filter(char::is_ascii_digit).count();
    let mut left = digits;
    let mut out = String::new();
    for c in text[..whole].chars() {
        out.push(c);
        if c.is_ascii_digit() {
            left -= 1;
            if left > 0 && left.is_multiple_of(3) {
                out.push(',');
            }
        }
    }
    out + &text[whole..]
}

/// Rounded; formatting a Decimal with fewer places would cut it off instead.
fn whole_dollars(amount: Decimal) -> String {
    let rounded = amount.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    format!("${rounded:.0}")
}

fn number(amount: Decimal) -> f32 {
    amount.to_f32().unwrap_or(0.0)
}

fn text(ui: &Ui, at: Pos2, align: Align2, text: impl ToString, size: f32, color: Color32) {
    ui.painter()
        .text(at, align, text, FontId::proportional(size), color);
}

fn cycle_bars(ui: &mut Ui, cycles: &[CycleSummary]) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 250.0), Sense::hover());
    let highest = cycles
        .iter()
        .flat_map(|c| [c.totals.spent, c.cycle.threshold])
        .max();
    let top = number(highest.unwrap_or_default()).max(1.0);
    let base = area.bottom() - 24.0;
    // Room above for the amounts, and on the right for the target's label.
    let height = |v: Decimal| number(v) / top * (area.height() - 24.0 - 22.0);
    let slot = (area.width() - 44.0) / cycles.len().max(1) as f32;
    let mut target = Vec::new();
    let mut labels = Vec::new();
    for (i, row) in cycles.iter().enumerate() {
        let x = area.left() + slot * (i as f32 + 0.5);
        let bar_top = base - height(row.totals.spent);
        let half = (slot * 0.33).min(28.0);
        let bar = Rect::from_min_max(pos2(x - half, bar_top), pos2(x + half, base));
        let met = row.profit() >= Decimal::ZERO;
        ui.painter()
            .rect_filled(bar, 4.0, if met { P.met } else { P.under });
        let month = row.cycle.start.month0() as usize;
        text(
            ui,
            pos2(x, base + 5.0),
            Align2::CENTER_TOP,
            MONTHS[month],
            12.0,
            P.muted,
        );
        let target_y = base - height(row.cycle.threshold);
        target.push(pos2(x, target_y));
        // Sit above the target line when the bar ends just under it.
        let near = bar_top > target_y && bar_top - target_y < 18.0;
        let y = if near { target_y } else { bar_top } - 4.0;
        labels.push((pos2(x, y), whole_dollars(row.totals.spent)));

        let hover = Rect::from_x_y_ranges(x - slot / 2.0..=x + slot / 2.0, area.y_range());
        let response = ui.interact(
            hover,
            ui.scope_id().with(("bar", row.cycle.start)),
            Sense::hover(),
        );
        response.on_hover_ui_at_pointer(|ui| {
            ui.label(bold(row.cycle.start.format("%B %Y").to_string(), 14.0));
            ui.label(cycle_dates(&row.cycle));
            ui.label(format!(
                "{} of {}",
                money(row.totals.spent),
                money(row.cycle.threshold)
            ));
            ui.label(count(row.totals.trips()));
        });
    }
    let dashes = egui::Shape::dashed_line(&target, Stroke::new(2.0, P.threshold), 6.0, 4.0);
    ui.painter().extend(dashes);
    if let (Some(at), Some(row)) = (target.last(), cycles.last()) {
        let label = format!("Target\n{}", whole_dollars(row.cycle.threshold));
        let at = pos2(area.right(), at.y);
        text(ui, at, Align2::RIGHT_CENTER, label, 12.0, P.threshold_text);
    }
    for (at, label) in labels {
        text(ui, at, Align2::CENTER_BOTTOM, label, 11.0, P.ink);
    }
}

fn donut(ui: &mut Ui, modes: &Totals) {
    let total = modes.trips();
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::hover());
    let (center, radius) = (area.center(), 72.0);
    let share = modes.bus as f32 / total.max(1) as f32;
    let arc = |from: f32, to: f32, color| {
        let steps = ((to - from) * 120.0).ceil().max(1.0) as usize;
        let point = |i: usize| {
            let turn = from + (to - from) * i as f32 / steps as f32;
            let angle = (turn - 0.25) * std::f32::consts::TAU;
            center + radius * egui::Vec2::angled(angle)
        };
        let line = (0..=steps).map(point).collect();
        ui.painter()
            .add(egui::Shape::line(line, Stroke::new(30.0, color)));
    };
    if modes.train > 0 {
        arc(share, 1.0, P.train);
    }
    if modes.bus > 0 {
        arc(0.0, share, P.bus);
    }
    let label = thousands(&total.to_string());
    let galley = ui.painter().layout_no_wrap(label, bold_font(24.0), P.ink);
    ui.painter()
        .galley(center - galley.size() / 2.0, galley, P.ink);
    let bus = (share * 100.0).round();
    ui.horizontal(|ui| {
        ui.label(bold("Bus", 14.0).color(P.bus));
        ui.label(format!("{bus:.0}% ({})", thousands(&modes.bus.to_string())));
        ui.label(bold("Train", 14.0).color(P.train));
        ui.label(format!(
            "{:.0}% ({})",
            100.0 - bus,
            thousands(&modes.train.to_string())
        ));
    });
}

/// One square a day, a column a week, Sunday at the top.
fn heatmap(ui: &mut Ui, data: &Data, (from, to): (NaiveDate, NaiveDate)) {
    let grid_start = from.week(Weekday::Sun).first_day();
    let weeks = (to - grid_start).num_days() / 7 + 1;
    let left = 30.0;
    let step = ((ui.available_width() - left) / weeks as f32).min(16.0);
    let size = vec2(ui.available_width(), 18.0 + step * 7.0);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut spent = std::collections::HashMap::new();
    for day in data.days.iter().filter(|d| from <= d.date && d.date <= to) {
        spent.insert(day.date, day);
    }
    let highest = spent.values().map(|d| d.spent).max().unwrap_or_default();
    for (row, name) in [(0.0, "Sun"), (2.0, "Tue"), (4.0, "Thu"), (6.0, "Sat")] {
        let at = pos2(area.left(), area.top() + 18.0 + step * (row + 0.5));
        text(ui, at, Align2::LEFT_CENTER, name, 11.0, P.muted);
    }
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut hovered = None;
    for date in from.iter_days().take_while(|d| *d <= to) {
        let days = (date - grid_start).num_days();
        let corner = area.min
            + vec2(
                left + step * (days / 7) as f32,
                18.0 + step * (days % 7) as f32,
            );
        let square = Rect::from_min_size(corner, vec2(step - 2.0, step - 2.0));
        let day = spent.get(&date).copied();
        let level = insights::heat_level(day.map_or(Decimal::ZERO, |d| d.spent), highest);
        ui.painter()
            .rect_filled(square, CornerRadius::same(3), P.heat[level]);
        if date.day() == 1 {
            let at = pos2(corner.x, area.top());
            let month = MONTHS[date.month0() as usize];
            text(ui, at, Align2::LEFT_TOP, month, 11.0, P.muted);
        }
        if pointer.is_some_and(|p| square.expand(1.0).contains(p)) {
            hovered = Some((date, day));
        }
    }
    if let Some((date, day)) = hovered {
        ui.interact(area, ui.scope_id().with("heat"), Sense::hover())
            .on_hover_ui_at_pointer(|ui| {
                ui.label(bold(long_date(date), 14.0));
                ui.label(match day {
                    Some(day) => format!("{} · {}", money(day.spent), count(day.trips)),
                    None => "No trips".into(),
                });
            });
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(muted("More").size(11.0));
        for color in P.heat.iter().rev() {
            let (square, _) = ui.allocate_exact_size(vec2(11.0, 11.0), Sense::hover());
            ui.painter()
                .rect_filled(square, CornerRadius::same(3), *color);
        }
        ui.label(muted("Less").size(11.0));
    });
}

fn top_days(ui: &mut Ui, days: &[DayTotal]) {
    const COLUMNS: [f32; 3] = [0.0, 100.0, 80.0];
    ui.spacing_mut().item_spacing.y = 0.0;
    table_head(ui, COLUMNS, ["DATE", "SPENT", "TRIPS"]);
    for day in days {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        ui.painter()
            .hline(row.x_range(), row.top(), Stroke::new(1.0, P.border));
        let texts = [long_date(day.date), money(day.spent), day.trips.to_string()];
        for (rect, text) in columns(row, COLUMNS).into_iter().zip(texts) {
            cell(ui, rect, |ui| ui.label(text));
        }
    }
}

fn top_routes(ui: &mut Ui, routes: &[Route]) {
    let most = routes.first().map_or(1, |r| r.trips) as f32;
    for route in routes {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let name = format!("{} to {}", route.from, route.to);
            ui.add(egui::Label::new(&name).truncate())
                .on_hover_text(&name);
            let note = format!("{} · {}", count(route.trips), route.mode.as_str());
            ui.label(RichText::new(note).size(12.0).color(P.muted));
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            ui.painter().rect_filled(bar, 4.0, P.track);
            let part = bar.with_max_x(bar.left() + bar.width() * route.trips as f32 / most);
            let color = if route.mode == Mode::Bus {
                P.bus
            } else {
                P.train
            };
            ui.painter().rect_filled(part, 4.0, color);
        });
        ui.add_space(4.0);
    }
}

fn year_lines(ui: &mut Ui, years: &Years) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::hover());
    let highest = years
        .values()
        .flatten()
        .flatten()
        .max()
        .copied()
        .unwrap_or_default();
    // Gridlines at round amounts, about four of them.
    let top = number(highest).max(1.0);
    let step = [10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0]
        .into_iter()
        .find(|s| top / s <= 5.0)
        .unwrap_or(5000.0);
    let base = area.bottom() - 24.0;
    let scale = (area.height() - 24.0 - 10.0) / top;
    let mut line = 0.0;
    while line <= top {
        let y = base - line * scale;
        let across = area.left() + 40.0..=area.right();
        ui.painter().hline(across, y, Stroke::new(1.0, P.border));
        text(
            ui,
            pos2(area.left(), y),
            Align2::LEFT_CENTER,
            format!("${line:.0}"),
            11.0,
            P.muted,
        );
        line += step;
    }
    let slot = (area.width() - 40.0) / 12.0;
    let x = |month: usize| area.left() + 40.0 + slot * (month as f32 + 0.5);
    for (month, name) in MONTHS.iter().enumerate() {
        text(
            ui,
            pos2(x(month), base + 5.0),
            Align2::CENTER_TOP,
            name,
            12.0,
            P.muted,
        );
    }
    // Newest year first, so it always has the main colour and is drawn on top.
    let colors = [P.primary, P.muted, P.threshold, P.train, P.bus];
    let shown: Vec<_> = years.iter().rev().zip(colors).collect();
    for ((_, months), color) in shown.iter().rev() {
        let mut line = Vec::new();
        for month in 0..=12 {
            if let Some(Some(spent)) = months.get(month) {
                let at = pos2(x(month), base - number(*spent) * scale);
                ui.painter().circle_filled(at, 3.0, *color);
                line.push(at);
            } else if !line.is_empty() {
                // A month without trips breaks the line.
                let part = std::mem::take(&mut line);
                ui.painter()
                    .add(egui::Shape::line(part, Stroke::new(2.5, *color)));
            }
        }
    }
    for (month, name) in MONTHS.iter().enumerate() {
        let hover = Rect::from_x_y_ranges(
            x(month) - slot / 2.0..=x(month) + slot / 2.0,
            area.y_range(),
        );
        let response = ui.interact(hover, ui.scope_id().with(("month", month)), Sense::hover());
        response.on_hover_ui_at_pointer(|ui| {
            ui.label(bold(*name, 14.0));
            for ((year, months), color) in &shown {
                if let Some(spent) = months[month] {
                    ui.label(RichText::new(format!("{year}: {}", money(spent))).color(*color));
                }
            }
        });
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for ((year, _), color) in shown.iter().rev() {
            let (mark, _) = ui.allocate_exact_size(vec2(18.0, 3.0), Sense::hover());
            ui.painter().rect_filled(mark, 0.0, *color);
            ui.label(year.to_string());
            ui.add_space(10.0);
        }
    });
}

fn bold_font(size: f32) -> FontId {
    FontId::new(size, super::theme::bold_family())
}

#[cfg(test)]
mod tests {
    use super::{thousands, whole_dollars};

    #[test]
    fn bar_labels_are_rounded() {
        let got = ["59.95", "5.45", "80.50"].map(|t| whole_dollars(t.parse().unwrap()));
        assert_eq!(got, ["$60", "$5", "$81"]);
    }

    #[test]
    fn thousands_are_grouped() {
        let got = ["$5589.58", "$81.00", "1234567", "-$1000.00", "999"].map(thousands);
        assert_eq!(
            got,
            ["$5,589.58", "$81.00", "1,234,567", "-$1,000.00", "999"]
        );
    }
}
