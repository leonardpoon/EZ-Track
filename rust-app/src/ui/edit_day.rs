//! Change one saved day: add, edit, delete and reorder, then save together.

use chrono::NaiveDate;
use eframe::egui::{
    self, Align, Id, Layout, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, vec2,
};
use rust_decimal::Decimal;

use super::theme::{P, bold, muted};
use super::trip_form::{FormEvent, TripForm, text_field};
use super::widgets::*;
use super::{Action, count, discard_button, long_date, money};
use crate::model::DayEntry;
use crate::store::{Data, Request};

#[derive(Default)]
pub struct EditDay {
    jump: String,
    jump_error: Option<String>,
    editor: Option<Editor>,
    /// A day to open once unsaved changes are dealt with.
    wanted: Option<NaiveDate>,
    confirm_empty: bool,
    saved: bool,
}

struct Editor {
    date: NaiveDate,
    original: Vec<DayEntry>,
    rows: Vec<DayEntry>,
    form: Option<(Slot, TripForm)>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// A new trip before this position.
    Insert(usize),
    Change(usize),
}

impl Editor {
    fn open(data: &Data, date: NaiveDate) -> Editor {
        let original = data.day_entries(date);
        Editor {
            date,
            rows: original.clone(),
            original,
            form: None,
            error: None,
        }
    }

    fn changed(&self) -> bool {
        self.rows != self.original
    }

    fn note(&self, row: &DayEntry) -> &'static str {
        match row.id {
            None => " (new)",
            Some(_) if !self.original.contains(row) => " (changed)",
            Some(_) => "",
        }
    }
}

impl EditDay {
    pub fn unsaved(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| {
            e.changed() || e.form.as_ref().is_some_and(|(_, form)| form.has_text())
        })
    }

    pub fn request(&mut self, date: NaiveDate) {
        self.wanted = Some(date);
    }

    pub fn saved(&mut self) {
        self.saved = true;
    }

    pub fn failed(&mut self, message: String) {
        if let Some(editor) = &mut self.editor {
            editor.error = Some(message);
        }
    }

    /// New data arrived. Keeps a day that still has unsaved changes.
    pub fn refresh(&mut self, data: &Data) {
        if std::mem::take(&mut self.saved) || !self.unsaved() {
            self.reopen(data);
        }
    }

    /// Shows the open day as it is stored now. If all its trips are gone, the
    /// day no longer exists and the newest one opens instead.
    fn reopen(&mut self, data: &Data) {
        let date = self.editor.as_ref().map(|e| e.date);
        self.editor = date
            .filter(|d| !data.day(*d).is_empty())
            .map(|d| Editor::open(data, d));
    }

    pub fn show(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> Option<Action> {
        if let Some(date) = self.wanted {
            if self.editor.as_ref().is_some_and(|e| e.date == date) {
                self.wanted = None;
            } else if !self.unsaved() {
                self.editor = Some(Editor::open(data, date));
                self.wanted = None;
            } else {
                let text = "Opening another day loses the changes you have not saved.";
                match confirm(ui.ctx(), "Discard your changes?", text, "Discard changes") {
                    Some(true) => {
                        self.editor = Some(Editor::open(data, date));
                        self.wanted = None;
                    }
                    Some(false) => self.wanted = None,
                    None => {}
                }
            }
        }
        if self.editor.is_none() {
            self.editor = data.days.first().map(|d| Editor::open(data, d.date));
        }

        let mut save = false;
        let wanted_before = self.wanted;
        ui.add_enabled_ui(!saving, |ui| {
            title(
                ui,
                "Edit a day",
                "Add trips you missed, change or delete them, drag to reorder. Nothing changes until you save.",
            );
            ui.add_space(8.0);
            let width = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui(vec2(240.0, 0.0), |ui| ui.vertical(|ui| self.pick(ui, data)));
                ui.allocate_ui(vec2(width - 256.0, 0.0), |ui| {
                    ui.vertical(|ui| save = self.day(ui, data, saving));
                });
            });
        });

        if self.wanted != wanted_before {
            ui.ctx().request_repaint(); // handled at the top of the next frame
        }

        if save && self.editor.as_ref().is_some_and(|e| e.rows.is_empty()) {
            self.confirm_empty = true;
            save = false;
        }
        if self.confirm_empty {
            let text = "This deletes every trip on this day. It cannot be undone.";
            if let Some(yes) = confirm(ui.ctx(), "Delete the whole day?", text, "Delete all trips")
            {
                self.confirm_empty = false;
                save = yes;
            }
        }
        let editor = self.editor.as_mut().filter(|_| save)?;
        editor.error = None;
        Some(Action::Save(Request::SaveDay {
            date: editor.date,
            original: editor.original.clone(),
            entries: editor.rows.clone(),
        }))
    }

    fn pick(&mut self, ui: &mut Ui, data: &Data) {
        panel(ui, |ui| {
            heading(ui, "Pick a day");
            ui.label("Jump to date");
            let edit = TextEdit::singleline(&mut self.jump).hint_text("DD-MM-YYYY");
            let response = text_field(ui, edit, "Jump to date");
            if response.changed() {
                self.jump_error = None;
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                match parse_date(&self.jump) {
                    None => self.jump_error = Some("Type a date like 25-12-2026.".into()),
                    Some(date) if data.day(date).is_empty() => {
                        self.jump_error = Some(format!("No trips on {}.", long_date(date)));
                    }
                    Some(date) => {
                        self.wanted = Some(date);
                        self.jump.clear();
                    }
                }
            }
            if let Some(error) = &self.jump_error {
                ui.label(RichText::new(error).color(P.under_text));
            }
            let open = self.editor.as_ref().map(|e| e.date);
            ui.spacing_mut().item_spacing.y = 4.0;
            ScrollArea::vertical()
                .max_height(440.0)
                .min_scrolled_height(440.0)
                .show_rows(ui, 36.0, data.days.len(), |ui, range| {
                    for day in &data.days[range] {
                        let text =
                            format!("{} · {}", day.date.format("%a %d-%m-%y"), count(day.trips));
                        ui.scope(|ui| {
                            ui.set_height(36.0);
                            if nav_item_sized(ui, &text, open == Some(day.date)).clicked() {
                                self.wanted = Some(day.date);
                            }
                        });
                    }
                });
        });
    }

    /// Draws the open day. True when Save was clicked.
    fn day(&mut self, ui: &mut Ui, data: &Data, saving: bool) -> bool {
        let mut save = false;
        let mut discard = false;
        panel(ui, |ui| {
            let Some(editor) = &mut self.editor else {
                ui.label(muted("No trips logged yet."));
                return;
            };
            ui.spacing_mut().item_spacing.y = 6.0;
            heading(ui, &long_date(editor.date));

            // While a trip is being typed, the rest of the day stays put.
            let free = editor.form.is_none();
            let list = Id::unique("edit-rows");
            let mut open = None;
            let mut delete = None;
            let mut rects = Vec::new();
            for i in 0..=editor.rows.len() {
                if editor
                    .form
                    .as_ref()
                    .is_some_and(|(slot, _)| *slot == Slot::Insert(i))
                {
                    form_row(ui, editor, data);
                } else if dashed_button(ui, "+ Add missing trip here", free).clicked() {
                    open = Some(Slot::Insert(i));
                }
                let Some(row) = editor.rows.get(i) else { break };
                if editor
                    .form
                    .as_ref()
                    .is_some_and(|(slot, _)| *slot == Slot::Change(i))
                {
                    form_row(ui, editor, data);
                    continue;
                }
                let note = editor.note(row);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
                if row.id.is_none() {
                    dashed_outline(ui, rect);
                } else {
                    let stroke = Stroke::new(1.0, P.control);
                    ui.painter()
                        .rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);
                }
                let [grip, mode, route, fare, buttons] =
                    columns(rect.shrink2(vec2(8.0, 0.0)), [16.0, 60.0, 0.0, 64.0, 124.0]);
                drag_handle(ui, grip, list, i, free);
                cell(ui, mode, |ui| mode_pill(ui, row.details.mode));
                let text = format!("{} to {}{note}", row.details.from, row.details.to);
                cell(ui, route, |ui| ui.add(egui::Label::new(text).truncate()));
                cell_right(ui, fare, |ui| ui.label(money(row.details.fare)));
                cell_right(ui, buttons, |ui| {
                    if small(ui, "Delete", free).clicked() {
                        delete = Some(i);
                    }
                    if small(ui, "Edit", free).clicked() {
                        open = Some(Slot::Change(i));
                    }
                });
                rects.push(rect);
            }
            if free {
                if let Some((from, to)) = reorder(ui, list, &rects) {
                    move_item(&mut editor.rows, from, to);
                }
                if let Some(i) = delete {
                    editor.rows.remove(i);
                }
                if let Some(slot) = open {
                    let form = match slot {
                        Slot::Insert(_) => TripForm::new("edit").focused(),
                        Slot::Change(i) => TripForm::editing("edit", &editor.rows[i].details),
                    };
                    editor.form = Some((slot, form));
                }
            }

            ui.add_space(8.0);
            let total = |rows: &[DayEntry]| rows.iter().map(|r| r.details.fare).sum::<Decimal>();
            let (now, was) = (total(&editor.rows), total(&editor.original));
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let mut text = format!("{} · {}", count(editor.rows.len()), money(now));
                    if now != was {
                        text += &format!(" (was {})", money(was));
                    }
                    ui.label(bold(text, 14.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if saving { "Saving..." } else { "Save changes" };
                        let ready = editor.changed() && editor.form.is_none() && !saving;
                        save = primary(ui, label, ready).clicked();
                        let any = editor.changed() || editor.form.is_some();
                        discard = discard_button(ui, "Discard changes", any);
                    });
                },
            );
            if editor.form.is_some() {
                ui.label(muted("Finish or cancel the open trip before saving."));
            }
            if let Some(error) = &editor.error {
                ui.label(RichText::new(error).color(P.under_text));
            }
        });
        if discard {
            self.reopen(data);
        }
        save
    }
}

fn form_row(ui: &mut Ui, editor: &mut Editor, data: &Data) {
    let Some((slot, form)) = &mut editor.form else {
        return;
    };
    let slot = *slot;
    let label = if matches!(slot, Slot::Insert(_)) {
        "Add"
    } else {
        "Done"
    };
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2));
    let shown = frame.show(ui, |ui| form.show(ui, &data.places, label, true));
    dashed_outline(ui, shown.response.rect);
    match shown.inner {
        Some(FormEvent::Submit(details)) => {
            match slot {
                Slot::Insert(i) => editor.rows.insert(i, DayEntry { id: None, details }),
                Slot::Change(i) => editor.rows[i].details = details,
            }
            editor.form = None;
        }
        Some(FormEvent::Cancel) => editor.form = None,
        None => {}
    }
}

fn nav_item_sized(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    nav_item(ui, text, selected, true)
}
