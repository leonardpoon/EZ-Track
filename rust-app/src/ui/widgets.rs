//! Small building blocks shared by the screens.

use chrono::{Datelike, Days, Months, NaiveDate};
use eframe::egui::{
    self, Align, Align2, Button, CornerRadius, FontId, Id, Layout, Popup, PopupCloseBehavior, Rect,
    Response, Sense, Stroke, Ui, UiBuilder, pos2, vec2,
};

use rust_decimal::Decimal;

use super::theme::{P, bold, muted};
use super::{count, long_date, money};
use crate::cycles::Cycle;
use crate::model::Mode;
use crate::summary::CycleSummary;

pub fn panel<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(P.panel)
        .stroke(Stroke::new(1.0, P.border))
        .corner_radius(12)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn title(ui: &mut Ui, text: &str, hint: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.heading(text);
        if !hint.is_empty() {
            ui.label(muted(hint));
        }
    });
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(bold(text, 15.0));
}

pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let button = Button::new(bold(text, 14.0).color(P.on_primary))
        .fill(P.primary)
        .stroke(Stroke::NONE)
        .min_size(vec2(0.0, 36.0));
    ui.add_enabled(enabled, button)
}

pub fn secondary(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    ui.add_enabled(
        enabled,
        Button::new(bold(text, 14.0)).min_size(vec2(0.0, 36.0)),
    )
}

pub fn small(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    ui.add_enabled(enabled, Button::new(text))
}

/// The dashed "+ Add missing trip here" strip.
pub fn dashed_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let button = Button::new(text).fill(P.inset).stroke(Stroke::NONE);
    let size = vec2(ui.available_width(), 32.0);
    let response = ui
        .add_enabled_ui(enabled, |ui| ui.add_sized(size, button))
        .inner;
    dashed_outline(ui, response.rect);
    response
}

pub fn dashed_outline(ui: &Ui, rect: Rect) {
    let r = rect.shrink(0.5);
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    let line = egui::Shape::dashed_line(&corners, Stroke::new(1.0, P.control), 4.0, 3.0);
    ui.painter().extend(line);
}

pub fn nav_item(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let label = if selected {
        bold(text, 14.0)
    } else {
        egui::RichText::new(text)
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, text));
    let active = selected || response.hovered() || response.has_focus();
    let fill = if active { P.tint } else { P.panel };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    cell(ui, rect.shrink2(vec2(12.0, 0.0)), |ui| ui.label(label));
    response
}

/// Runs `add` inside `rect`, left to right and vertically centred.
pub fn cell<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), add)
        .inner
}

/// Same as `cell`, but filled from the right edge.
pub fn cell_right<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = Layout::right_to_left(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), add)
        .inner
}

/// Splits a row: a fixed width, or 0 for an equal share of what is left.
pub fn columns<const N: usize>(row: Rect, widths: [f32; N]) -> [Rect; N] {
    const GAP: f32 = 8.0;
    let fixed: f32 = widths.iter().sum::<f32>() + GAP * (N as f32 - 1.0);
    let shares = widths.iter().filter(|w| **w == 0.0).count().max(1) as f32;
    let share = ((row.width() - fixed) / shares).max(40.0);
    let mut x = row.left();
    widths.map(|w| {
        let width = if w == 0.0 { share } else { w };
        let rect = Rect::from_min_size(pos2(x, row.top()), vec2(width, row.height()));
        x += width + GAP;
        rect
    })
}

pub fn mode_color(mode: Mode) -> egui::Color32 {
    match mode {
        Mode::Bus => P.bus,
        Mode::Train => P.train,
    }
}

pub fn mode_pill(ui: &mut Ui, mode: Mode) {
    let (rect, _) = ui.allocate_exact_size(vec2(56.0, 22.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(11), mode_color(mode));
    let text = egui::RichText::new(mode.as_str())
        .size(12.0)
        .color(P.on_mode);
    ui.put(rect, egui::Label::new(text));
}

/// Bus and Train side by side; the chosen one is filled.
pub fn mode_toggle(ui: &mut Ui, mode: &mut Mode) -> bool {
    let before = *mode;
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.spacing_mut().button_padding.x = 4.0;
    for option in [Mode::Bus, Mode::Train] {
        let on = *mode == option;
        let mut button = Button::new(if on {
            bold(option.as_str(), 14.0).color(P.on_mode)
        } else {
            egui::RichText::new(option.as_str())
        });
        if on {
            button = button.fill(mode_color(option)).stroke(Stroke::NONE);
        }
        if ui
            .add(button.min_size(vec2(52.0, 34.0)).selected(false))
            .clicked()
        {
            *mode = option;
        }
    }
    *mode != before
}

/// A button showing `date` that opens a month calendar. True when changed.
pub fn date_button(ui: &mut Ui, id: &str, date: &mut NaiveDate) -> bool {
    let button = secondary(ui, &long_date(*date), true);
    let month_id = Id::unique((id, "month"));
    if button.clicked() {
        ui.data_mut(|d| d.insert_temp(month_id, first_of_month(*date)));
    }
    let mut changed = false;
    Popup::from_toggle_button_response(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let mut month = ui
                .data(|d| d.get_temp(month_id))
                .unwrap_or_else(|| first_of_month(*date));
            if let Some(picked) = calendar(ui, &mut month, vec2(34.0, 30.0), 2.0, |day| DayLook {
                on: day == *date,
                dot: false,
                boxed: false,
            }) {
                *date = picked;
                changed = true;
                ui.close();
            }
            ui.data_mut(|d| d.insert_temp(month_id, month));
        });
    changed
}

pub fn first_of_month(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap()
}

/// How the calendar draws one day.
pub struct DayLook {
    pub on: bool,
    pub dot: bool,
    pub boxed: bool,
}

/// One month, Monday first, with arrows to change it. Returns a clicked day.
pub fn calendar(
    ui: &mut Ui,
    month: &mut NaiveDate,
    size: egui::Vec2,
    gap: f32,
    look: impl Fn(NaiveDate) -> DayLook,
) -> Option<NaiveDate> {
    let mut picked = None;
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    ui.set_width(7.0 * size.x + 6.0 * gap);
    ui.horizontal(|ui| {
        if small(ui, "<", true)
            .on_hover_text("Previous month")
            .clicked()
        {
            *month = *month - Months::new(1);
        }
        let name = bold(month.format("%B %Y").to_string(), 14.0);
        ui.add_sized(
            vec2(ui.available_width() - 34.0, 24.0),
            egui::Label::new(name),
        );
        if small(ui, ">", true).on_hover_text("Next month").clicked() {
            *month = *month + Months::new(1);
        }
    });
    let grid_start = *month - Days::new(month.weekday().num_days_from_monday().into());
    ui.horizontal(|ui| {
        for name in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
            ui.add_sized(vec2(size.x, 18.0), egui::Label::new(muted(name).size(12.0)));
        }
    });
    for week in 0..6 {
        ui.horizontal(|ui| {
            for weekday in 0..7 {
                let day = grid_start + Days::new(week * 7 + weekday);
                if day.month() != month.month() {
                    ui.allocate_exact_size(size, Sense::hover());
                    continue;
                }
                let DayLook { on, dot, boxed } = look(day);
                let ink = if on { P.on_primary } else { P.ink };
                let mut button = Button::new(egui::RichText::new(day.day().to_string()).color(ink));
                if on {
                    button = button.fill(P.primary);
                }
                if on || !boxed {
                    button = button.stroke(Stroke::NONE);
                }
                let response = ui.add_sized(size, button);
                if dot {
                    let at = response.rect.center_bottom() - vec2(0.0, 5.0);
                    ui.painter()
                        .circle_filled(at, 2.0, if on { ink } else { P.primary });
                }
                if response.clicked() {
                    picked = Some(day);
                }
            }
        });
    }
    picked
}

/// One of a few options side by side; the chosen one is outlined and tinted.
pub fn choice(ui: &mut Ui, text: &str, on: bool) -> Response {
    let mut button = Button::new(if on {
        bold(text, 14.0)
    } else {
        egui::RichText::new(text)
    });
    if on {
        button = button.fill(P.tint).stroke(Stroke::new(1.5, P.primary));
    }
    ui.add(button.min_size(vec2(48.0, 34.0)))
}

/// "3 Dec to 2 Jan 2027"
pub fn cycle_dates(cycle: &Cycle) -> String {
    format!(
        "{} to {}",
        cycle.start.format("%-d %b"),
        cycle.end.format("%-d %b %Y")
    )
}

/// Spending against the target, across the full width.
pub fn cycle_card(ui: &mut Ui, summary: &CycleSummary) {
    panel(ui, |ui| {
        let (cycle, spent, profit) = (&summary.cycle, summary.totals.spent, summary.profit());
        let met = profit >= Decimal::ZERO;
        heading(ui, &format!("This cycle: {}", cycle_dates(cycle)));
        ui.horizontal(|ui| {
            ui.label(bold(
                format!("{} / {}", money(spent), money(cycle.threshold)),
                21.0,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let trips = count(summary.totals.trips());
                ui.label(if met {
                    let text = format!("Covered! Saved {} · {trips}", money(profit));
                    egui::RichText::new(text).color(P.met_text)
                } else {
                    muted(format!("Need {} more · {trips}", money(-profit)))
                });
            });
        });
        let part = f32::try_from(spent / cycle.threshold)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        ui.painter().rect_filled(bar, 4.0, P.track);
        let filled = bar.with_max_x(bar.left() + bar.width() * part);
        ui.painter()
            .rect_filled(filled, 4.0, if met { P.met } else { P.primary });
    });
}

/// Reads DD-MM-YYYY; also accepts / and single digits.
pub fn parse_date(text: &str) -> Option<NaiveDate> {
    let date = NaiveDate::parse_from_str(&text.trim().replace('/', "-"), "%d-%m-%Y").ok()?;
    (2000..2100).contains(&date.year()).then_some(date)
}

pub fn dialog(id: Id) -> egui::Modal {
    let frame = egui::Frame::new()
        .fill(P.panel)
        .corner_radius(12)
        .inner_margin(20);
    egui::Modal::new(id).frame(frame)
}

/// A yes/no dialog. None while it is still open.
pub fn confirm(ctx: &egui::Context, heading_text: &str, text: &str, yes: &str) -> Option<bool> {
    let modal = dialog(Id::unique(("confirm", heading_text))).show(ctx, |ui| {
        ui.set_width(380.0);
        heading(ui, heading_text);
        ui.label(text);
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let danger = Button::new(bold(yes, 14.0).color(P.under_text))
                .stroke(Stroke::new(1.0, P.under))
                .min_size(vec2(0.0, 36.0));
            let sure = ui.add(danger).clicked();
            let back = secondary(ui, "Keep editing", true).clicked();
            if sure {
                Some(true)
            } else {
                back.then_some(false)
            }
        })
        .inner
    });
    if modal.should_close() {
        Some(false)
    } else {
        modal.inner
    }
}

/// A sun or a crescent moon. Drawn, because most fonts have neither.
pub fn theme_icon(ui: &Ui, center: egui::Pos2, sun: bool) {
    let painter = ui.painter();
    if sun {
        painter.circle_filled(center, 3.5, P.muted);
        for i in 0..8 {
            let ray = egui::Vec2::angled(i as f32 * std::f32::consts::TAU / 8.0);
            painter.line_segment(
                [center + ray * 5.5, center + ray * 8.0],
                Stroke::new(1.3, P.muted),
            );
        }
    } else {
        painter.circle_filled(center, 6.5, P.muted);
        painter.circle_filled(center + vec2(3.5, -2.0), 5.5, P.panel);
    }
}

struct Dragged {
    list: Id,
    index: usize,
}

/// The dotted grip at the start of a row.
pub fn drag_handle(ui: &mut Ui, rect: Rect, list: Id, index: usize, enabled: bool) {
    let color = if enabled { P.control } else { P.border };
    for dx in [-3.0, 3.0] {
        for dy in [-5.0, 0.0, 5.0] {
            ui.painter()
                .circle_filled(rect.center() + vec2(dx, dy), 1.5, color);
        }
    }
    if enabled {
        let response = ui.interact(rect, list.with(("grip", index)), Sense::drag());
        response.widget_info(|| {
            let name = format!("Move trip {}", index + 1);
            egui::WidgetInfo::labeled(egui::Role::Button, true, name)
        });
        response.dnd_set_drag_payload(Dragged { list, index });
        response.on_hover_cursor(egui::CursorIcon::Grab);
    }
}

/// Call after drawing the rows. Shows where a dragged row would land, and
/// returns (from, to) for `move_item` when it is dropped.
pub fn reorder(ui: &Ui, list: Id, rows: &[Rect]) -> Option<(usize, usize)> {
    let dragged = egui::DragAndDrop::payload::<Dragged>(ui.ctx()).filter(|d| d.list == list)?;
    let pointer = ui.input(|i| i.pointer.interact_pos())?;
    let to = rows.iter().filter(|r| r.center().y < pointer.y).count();
    let y = match rows.get(to) {
        Some(row) => row.top(),
        None => rows.last()?.bottom(),
    };
    ui.painter()
        .hline(rows[0].x_range(), y, Stroke::new(2.0, P.primary));
    let row = rows.get(dragged.index)?;
    ui.painter()
        .rect_filled(*row, 6.0, P.primary.gamma_multiply(0.1));
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    ui.input(|i| i.pointer.any_released())
        .then_some((dragged.index, to))
}

/// Moves an item to the gap before position `to`.
pub fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from < items.len() {
        let item = items.remove(from);
        let to = if to > from { to - 1 } else { to };
        items.insert(to.min(items.len()), item);
    }
}

pub fn table_head<const N: usize>(ui: &mut Ui, widths: [f32; N], names: [&str; N]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    for (rect, name) in columns(rect, widths).into_iter().zip(names) {
        let font = FontId::new(12.0, egui::FontFamily::Proportional);
        ui.painter()
            .text(rect.left_center(), Align2::LEFT_CENTER, name, font, P.muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_item_uses_gaps() {
        let moved = |from, to| {
            let mut v = vec!['a', 'b', 'c'];
            move_item(&mut v, from, to);
            v.into_iter().collect::<String>()
        };
        assert_eq!(moved(0, 3), "bca");
        assert_eq!(moved(0, 2), "bac");
        assert_eq!(moved(2, 0), "cab");
        assert_eq!((moved(1, 1), moved(1, 2)), ("abc".into(), "abc".into()));
    }

    #[test]
    fn dates_are_day_first() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 5);
        assert_eq!(parse_date(" 05-12-2026 "), day);
        assert_eq!(parse_date("5/12/2026"), day);
        assert_eq!(parse_date("2026-12-05"), None);
        assert_eq!(parse_date("05-12-26"), None);
    }
}
