//! The From / To / Fare entry row, with place suggestions.

use std::collections::HashSet;

use eframe::egui::{self, Id, Key, Modifiers, Order, Response, Stroke, TextEdit, Ui, vec2};
use rust_decimal::Decimal;

use super::theme::{P, muted};
use super::widgets::{cell, mode_toggle, primary, small};
use crate::model::{Mode, TripDetails};
use crate::names;
use crate::places::{PlaceBook, Places};

/// The fare is the number to get right, so it is drawn larger.
pub const FARE_SIZE: f32 = 18.0;

pub struct TripForm {
    id: Id,
    mode: Mode,
    from: String,
    to: String,
    fare: String,
    error: Option<String>,
    /// Waiting for a yes to "is this right?".
    asking: Option<Question>,
    /// New places the user has already said yes to, as `names::key`.
    approved: HashSet<String>,
    focus: Option<Field>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    From,
    To,
    Fare,
}

struct Question {
    details: TripDetails,
    text: String,
    /// Known places that were probably meant.
    fixes: Vec<(Field, String)>,
}

pub enum FormEvent {
    Submit(TripDetails),
    Cancel,
}

impl TripForm {
    pub fn new(id: &str) -> TripForm {
        TripForm {
            id: Id::unique(id),
            mode: Mode::Bus,
            from: String::new(),
            to: String::new(),
            fare: String::new(),
            error: None,
            asking: None,
            approved: HashSet::new(),
            focus: None,
        }
    }

    pub fn editing(id: &str, details: &TripDetails) -> TripForm {
        TripForm {
            mode: details.mode,
            from: details.from.clone(),
            to: details.to.clone(),
            fare: format!("{:.2}", details.fare),
            ..TripForm::new(id)
        }
    }

    pub fn focused(mut self) -> TripForm {
        self.focus = Some(Field::From);
        self
    }

    pub fn has_text(&self) -> bool {
        ![&self.from, &self.to, &self.fare]
            .iter()
            .all(|t| t.trim().is_empty())
    }

    /// Empties the fields for the next trip and keeps the mode.
    pub fn clear(&mut self) {
        self.from.clear();
        self.to.clear();
        self.fare.clear();
        self.error = None;
        self.asking = None;
    }

    /// Checks the fields. Sets `error` or `asking` when there is no trip yet.
    fn submit(&mut self, book: &PlaceBook) -> Option<TripDetails> {
        self.asking = None;
        self.error = None;
        let places = book.of(self.mode);
        let details = book.tidy(&TripDetails {
            mode: self.mode,
            from: self.from.clone(),
            to: self.to.clone(),
            fare: Decimal::ZERO,
        });
        let checked = details
            .validated()
            .and_then(|details| match parse_money(&self.fare) {
                Some(fare) => TripDetails { fare, ..details }.validated(),
                None => Err(crate::Error::Invalid(
                    "Enter the fare, for example 1.19.".into(),
                )),
            });
        let details = match checked {
            Ok(details) => details,
            Err(error) => {
                self.error = Some(error.to_string());
                return None;
            }
        };
        let mut questions = Vec::new();
        let mut fixes = Vec::new();
        for (field, name) in [(Field::From, &details.from), (Field::To, &details.to)] {
            if places.find(name).is_none() && !self.approved.contains(&names::key(name)) {
                let mut question = if book.all.find(name).is_some() {
                    let mode = self.mode.as_str();
                    format!("\"{name}\" has not been used for a {mode} trip before.")
                } else {
                    format!("\"{name}\" is a new place.")
                };
                if let Some(guess) = places.guess(name) {
                    question += &format!(" Did you mean {guess}?");
                    fixes.push((field, guess));
                }
                if !questions.contains(&question) {
                    questions.push(question);
                }
            }
        }
        if details.same_place() {
            questions.push("Same station for From and To. Is this right?".into());
        }
        if questions.is_empty() {
            return Some(details);
        }
        self.asking = Some(Question {
            details,
            text: questions.join(" "),
            fixes,
        });
        None
    }

    /// Everything on one line, with the buttons at the end. `lay` splits the
    /// line into mode, From, To, fare and buttons.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        places: &PlaceBook,
        action: &str,
        cancel: bool,
        lay: impl Fn(egui::Rect) -> [egui::Rect; 5],
    ) -> Option<FormEvent> {
        let mut cancelled = false;
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 44.0), egui::Sense::hover());
        let [mode, from, to, fare, end] = lay(row);
        let (changed, mut submit) = self.boxes(ui, places, [mode, from, to, fare]);
        cell(ui, end, |ui| {
            submit |= small(ui, action, true).clicked();
            cancelled = cancel && small(ui, "Cancel", true).clicked();
        });
        if cancelled {
            return Some(FormEvent::Cancel);
        }
        self.finish(ui, places, changed, submit)
    }

    /// One box under another with labels, for a side panel.
    pub fn show_stacked(
        &mut self,
        ui: &mut Ui,
        places: &PlaceBook,
        action: &str,
        ready: bool,
    ) -> Option<FormEvent> {
        let rects = ["Mode", "From", "To", "Fare ($)"].map(|name| {
            ui.label(name);
            let size = vec2(ui.available_width(), 34.0);
            ui.allocate_exact_size(size, egui::Sense::hover()).0
        });
        let (changed, entered) = self.boxes(ui, places, rects);
        ui.add_space(4.0);
        let clicked = ui
            .add_enabled_ui(ready, |ui| {
                let width = ui.available_width();
                ui.vertical_centered_justified(|ui| {
                    ui.set_width(width);
                    primary(ui, action, true)
                })
                .inner
            })
            .inner
            .clicked();
        self.finish(ui, places, changed, clicked || (entered && ready))
    }

    /// Draws the mode, From, To and Fare boxes. Returns (changed, Enter in Fare).
    fn boxes(&mut self, ui: &mut Ui, book: &PlaceBook, rects: [egui::Rect; 4]) -> (bool, bool) {
        let [mode, from, to, fare] = rects;
        let mut changed = cell(ui, mode, |ui| mode_toggle(ui, &mut self.mode));
        let places = book.of(self.mode);
        // Wait for the mouse button: letting go of it outside a box ends its focus.
        let mouse_busy = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let focus = if mouse_busy { None } else { self.focus.take() };
        for (field, rect) in [(Field::From, from), (Field::To, to)] {
            let (name, text) = match field {
                Field::From => ("From", &mut self.from),
                _ => ("To", &mut self.to),
            };
            let id = self.id.with(name);
            let outcome = cell(ui, rect, |ui| {
                place_field(ui, id, name, text, places, focus == Some(field), true)
            });
            changed |= outcome.changed;
            if outcome.approved {
                self.approved.insert(names::key(text));
            }
            if outcome.picked {
                self.focus = Some(if field == Field::From {
                    Field::To
                } else {
                    Field::Fare
                });
            }
        }

        let mut submit = false;
        cell(ui, fare, |ui| {
            let edit = TextEdit::singleline(&mut self.fare)
                .id(self.id.with("Fare"))
                .font(egui::FontId::proportional(FARE_SIZE))
                .hint_text("Fare");
            let response = text_field(ui, edit, "Fare");
            if focus == Some(Field::Fare) {
                response.request_focus();
            }
            changed |= response.changed();
            submit = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        });
        (changed, submit)
    }

    /// Checks a submitted trip, and shows any problem or question.
    fn finish(
        &mut self,
        ui: &mut Ui,
        places: &PlaceBook,
        changed: bool,
        submit: bool,
    ) -> Option<FormEvent> {
        let mut event = None;
        if changed {
            self.error = None;
            self.asking = None;
        }
        if submit {
            event = self.submit(places).map(FormEvent::Submit);
        }
        if let Some(error) = &self.error {
            ui.label(egui::RichText::new(error).color(P.under_text));
        }
        let mut fix = None;
        if let Some(Question {
            details,
            text,
            fixes,
        }) = &self.asking
        {
            let mut answer = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(text);
                for (field, name) in fixes {
                    if small(ui, &format!("Use {name}"), true).clicked() {
                        fix = Some((*field, name.clone()));
                    }
                }
                let yes = if fixes.is_empty() {
                    "Yes, use it"
                } else {
                    "Keep as typed"
                };
                if small(ui, yes, true).clicked() {
                    answer = Some(true);
                }
                if small(ui, "No, change it", true).clicked() {
                    answer = Some(false);
                }
            });
            match answer {
                Some(true) => {
                    self.approved
                        .extend([names::key(&details.from), names::key(&details.to)]);
                    event = Some(FormEvent::Submit(details.clone()));
                    self.asking = None;
                }
                Some(false) => {
                    self.asking = None;
                    self.focus = Some(Field::From);
                }
                None => {}
            }
        }
        if let Some((field, name)) = fix {
            if field == Field::From {
                self.from = name;
            } else {
                self.to = name;
            }
            event = self.submit(places).map(FormEvent::Submit);
        }
        if self.focus.is_some() {
            ui.ctx().request_repaint();
        }
        event
    }

    /// True when the boxes no longer hold exactly this trip.
    pub fn differs(&self, details: &TripDetails) -> bool {
        self.mode != details.mode
            || self.from.trim() != details.from.trim()
            || self.to.trim() != details.to.trim()
            || parse_money(&self.fare) != Some(details.fare)
    }

    pub fn focus_from(&mut self) {
        self.focus = Some(Field::From);
    }
}

pub fn parse_money(text: &str) -> Option<Decimal> {
    text.trim().trim_start_matches('$').trim().parse().ok()
}

/// A 34px text box that fills its cell and has a name for screen readers.
pub fn text_field(ui: &mut Ui, edit: TextEdit<'_>, name: &str) -> Response {
    let size = vec2(ui.available_width(), 34.0);
    let edit = edit
        .margin(egui::Margin::symmetric(8, 4))
        .align(egui::Align2::LEFT_CENTER);
    let response = ui.add_sized(size, edit);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(name));
    response
}

#[derive(Default)]
pub struct PlaceOutcome {
    changed: bool,
    /// A suggestion was chosen, so move on to the next field.
    picked: bool,
    /// The choice was "Add as a new place".
    approved: bool,
}

/// Eight lines; the rest scroll.
const LIST_HEIGHT: f32 = 240.0;

/// A text box with place suggestions under it.
pub fn place_field(
    ui: &mut Ui,
    id: Id,
    name: &str,
    text: &mut String,
    places: &Places,
    focus: bool,
    allow_new: bool,
) -> PlaceOutcome {
    let mut outcome = PlaceOutcome::default();
    if focus {
        ui.memory_mut(|m| m.request_focus(id));
    }
    // What is offered: (value, note, is a new place).
    let options = |text: &str| {
        let mut options: Vec<(String, String, bool)> = places
            .suggest(text)
            .into_iter()
            .map(|s| {
                let note = if s.guess {
                    "did you mean?".into()
                } else {
                    super::count(s.place.uses)
                };
                (s.place.name, note, false)
            })
            .collect();
        if allow_new && !text.trim().is_empty() && places.find(text).is_none() {
            options.push((text.trim().into(), String::new(), true));
        }
        options
    };

    // (list closed with Esc or by choosing, highlighted line)
    let state_id = id.with("list");
    let (mut closed, mut at) = ui
        .data(|d| d.get_temp::<(bool, usize)>(state_id))
        .unwrap_or_default();
    let mut list = options(text);
    let mut chosen = None;
    let mut moved = false;
    if ui.memory(|m| m.has_focus(id)) && !closed && !list.is_empty() {
        at = at.min(list.len() - 1);
        // Taken before the text box sees them, so Enter does not leave the field.
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                at = (at + 1) % list.len();
                moved = true;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                at = (at + list.len() - 1) % list.len();
                moved = true;
            }
            if i.consume_key(Modifiers::NONE, Key::Enter) {
                chosen = Some(at);
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                closed = true;
            }
        });
    }

    let keys = egui::EventFilter {
        vertical_arrows: true,
        escape: true,
        horizontal_arrows: true,
        tab: false,
    };
    let hint = format!("{name}...");
    let response = text_field(
        ui,
        TextEdit::singleline(text)
            .id(id)
            .hint_text(hint)
            .event_filter(keys),
        name,
    );
    if response.changed() {
        outcome.changed = true;
        list = options(text);
        (closed, at) = (false, 0);
    }
    if response.gained_focus() || response.clicked() {
        (closed, at) = (false, 0);
    }

    // Losing focus counts for one more frame: clicking a line does that.
    if (response.has_focus() || response.lost_focus())
        && !closed
        && !list.is_empty()
        && chosen.is_none()
    {
        let popup = egui::Area::new(id.with("popup"))
            .order(Order::Foreground)
            .fixed_pos(response.rect.left_bottom() + vec2(0.0, 2.0))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.set_width(response.rect.width().max(240.0));
                        // A bar beside the lines, so using it never picks one.
                        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                        let known = list.iter().filter(|(_, _, new)| !new).count();
                        egui::ScrollArea::vertical()
                            .id_salt("places")
                            .max_height(LIST_HEIGHT)
                            .min_scrolled_height(LIST_HEIGHT)
                            .show(ui, |ui| {
                                for (i, (value, note, _)) in list[..known].iter().enumerate() {
                                    let on = i == at;
                                    if suggestion_line(ui, value, note, on, on && moved) {
                                        chosen = Some(i);
                                    }
                                }
                            });
                        // Always in view, under the list.
                        if let Some((value, note, _)) = list.get(known) {
                            let label = format!("Add \"{value}\" as a new place");
                            if suggestion_line(ui, &label, note, at == known, false) {
                                chosen = Some(known);
                            }
                        }
                    });
            });
        // Pressing the scroll bar must not close the list.
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if chosen.is_none()
            && response.lost_focus()
            && ui.input(|i| i.pointer.any_down() || i.pointer.any_released())
            && pointer.is_some_and(|p| popup.response.rect.contains(p))
        {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    if let Some((value, _, new)) = chosen.and_then(|i| list.get(i)) {
        outcome.changed |= text != value;
        *text = value.clone();
        outcome.picked = true;
        outcome.approved = *new;
        closed = true;
        ui.memory_mut(|m| m.surrender_focus(id));
    }
    ui.data_mut(|d| d.insert_temp(state_id, (closed, at)));
    outcome
}

/// True as soon as the mouse goes down on it, before the text box loses focus.
fn suggestion_line(ui: &mut Ui, label: &str, note: &str, highlighted: bool, reveal: bool) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if reveal {
        response.scroll_to_me(None);
    }
    if highlighted || response.hovered() {
        ui.painter().rect_filled(rect, 0.0, P.tint);
        if highlighted {
            let bar = egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
            ui.painter()
                .rect(bar, 0.0, P.primary, Stroke::NONE, egui::StrokeKind::Inside);
        }
    }
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let note_width = if note.is_empty() { 0.0 } else { 100.0 };
    let name_rect = inner.with_max_x(inner.right() - note_width);
    cell(ui, name_rect, |ui| {
        ui.add(egui::Label::new(label).truncate())
    });
    super::widgets::cell_right(ui, inner, |ui| ui.label(muted(note).size(12.0)));
    // Lines scrolled out of view cannot be pressed.
    let seen = rect.intersect(ui.clip_rect());
    response.clicked()
        || ui.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer.interact_pos().is_some_and(|p| seen.contains(p))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Trip;

    fn places() -> PlaceBook {
        let details = TripDetails {
            mode: Mode::Bus,
            from: "Clementi".into(),
            to: "Siglap".into(),
            fare: 1.into(),
        };
        let date = "2026-01-01".parse().unwrap();
        PlaceBook::new(&[Trip {
            id: 1,
            number: 1,
            date,
            details,
            created_at: None,
        }])
    }

    fn form(from: &str, to: &str, fare: &str) -> TripForm {
        TripForm {
            from: from.into(),
            to: to.into(),
            fare: fare.into(),
            ..TripForm::new("t")
        }
    }

    #[test]
    fn known_places_keep_their_spelling() {
        let details = form("clementi ", "SIGLAP", "$1.19")
            .submit(&places())
            .unwrap();
        assert_eq!(
            (details.from.as_str(), details.to.as_str()),
            ("Clementi", "Siglap")
        );
        assert_eq!(details.fare, "1.19".parse().unwrap());
        assert!(form("Clementi", "Siglap", "0").submit(&places()).is_some());
    }

    #[test]
    fn bad_input_gives_a_message() {
        for (from, to, fare) in [
            ("", "Siglap", "1"),
            ("Clementi", "Siglap", ""),
            ("Clementi", "Siglap", "-1"),
        ] {
            let mut form = form(from, to, fare);
            assert!(form.submit(&places()).is_none() && form.error.is_some());
        }
    }

    #[test]
    fn new_places_and_loops_need_a_yes() {
        let mut typo = form("Clemnti", "Siglap", "1");
        assert!(typo.submit(&places()).is_none());
        assert!(
            typo.asking
                .as_ref()
                .unwrap()
                .text
                .contains("Did you mean Clementi?")
        );
        typo.approved.insert("clemnti".into());
        assert!(typo.submit(&places()).is_some());

        let mut same = form("Siglap", "siglap", "1.19");
        assert!(same.submit(&places()).is_none());
        assert!(same.asking.unwrap().text.contains("Same station"));
    }
}
