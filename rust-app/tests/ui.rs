//! Drives the real window without a screen or a database: the test plays the
//! part of the database thread. Set EZTRACK_SHOTS to a folder to save pictures.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};

use chrono::NaiveDate;
use eframe::egui::{Key, Modifiers, accesskit::Role};
use egui_kittest::{Harness, kittest::Queryable};
use ez_track::Error;
use ez_track::model::{DayEntry, Mode, Period, PeriodDetails, Trip, TripDetails};
use ez_track::settings::Settings;
use ez_track::store::{Backend, Data, Reply, Request};
use ez_track::ui::App;
use tokio::sync::mpsc as tokio_mpsc;

fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn ride(mode: Mode, from: &str, to: &str, fare: &str) -> TripDetails {
    TripDetails {
        mode,
        from: from.into(),
        to: to.into(),
        fare: fare.parse().unwrap(),
    }
}

/// Made-up trips: the 24th and earlier are logged, the 25th is empty.
fn sample() -> Data {
    let routes = [
        ride(Mode::Bus, "Clementi", "Dover", "0.99"),
        ride(Mode::Train, "Dover", "Buona Vista", "1.19"),
        ride(Mode::Bus, "Buona Vista", "SIM", "1.09"),
    ];
    let mut trips = Vec::new();
    for day in 1..=24 {
        for details in &routes[..2 + day % 2] {
            let n = trips.len() + 1;
            trips.push(Trip {
                id: n as i32,
                number: n,
                date: NaiveDate::from_ymd_opt(2026, 12, day as u32).unwrap(),
                details: details.clone(),
                created_at: None,
            });
        }
    }
    let details = PeriodDetails {
        start: d("2026-12-03"),
        end: None,
        reset_day: 3,
        threshold: 122.into(),
        label: None,
    };
    Data::new(trips, vec![Period { id: 1, details }])
}

/// Drawing pictures from several tests at once crashes some graphics drivers.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Window {
    h: Harness<'static, App>,
    requests: tokio_mpsc::UnboundedReceiver<Request>,
    replies: mpsc::Sender<Reply>,
    /// Last, so it is released after the window is gone.
    _turn: Option<MutexGuard<'static, ()>>,
}

impl Window {
    fn open() -> Window {
        Window::open_with(sample())
    }

    fn open_with(data: Data) -> Window {
        let _turn = std::env::var_os("EZTRACK_SHOTS")
            .map(|_| ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner));
        let (request_tx, requests) = tokio_mpsc::unbounded_channel();
        let (replies, reply_rx) = mpsc::channel();
        let backend = Backend {
            requests: request_tx,
            replies: reply_rx,
        };
        let h = Harness::builder()
            .with_size([1280.0, 820.0])
            .wgpu()
            .build_eframe(|cc| {
                App::new(&cc.egui_ctx, backend, d("2026-12-25"), Settings::default())
            });
        let mut w = Window {
            h,
            requests,
            replies,
            _turn,
        };
        assert!(matches!(w.requests.try_recv(), Ok(Request::Load)));
        w.reply(Reply::Loaded(Ok(data)));
        w
    }

    fn reply(&mut self, reply: Reply) {
        self.replies.send(reply).unwrap();
        self.h.step();
        self.h.run();
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_role_and_label(Role::Button, label).click();
        self.h.run();
    }

    fn click_nth(&mut self, label: &str, n: usize) {
        self.h
            .get_all_by_role_and_label(Role::Button, label)
            .nth(n)
            .unwrap()
            .click();
        self.h.run();
    }

    fn type_in(&mut self, field: &str, text: &str) {
        self.h.get_by_role_and_label(Role::TextInput, field).focus();
        self.h.run();
        self.h
            .get_by_role_and_label(Role::TextInput, field)
            .type_text(text);
        self.h.run();
    }

    fn key(&mut self, key: Key) {
        self.h.key_press(key);
        self.h.run();
    }

    fn sees(&self, text: &str) -> bool {
        self.h.query_all_by_label_contains(text).next().is_some()
    }

    fn saved_day(&mut self) -> (NaiveDate, Vec<DayEntry>, Vec<DayEntry>) {
        match self.requests.try_recv() {
            Ok(Request::SaveDay {
                date,
                original,
                entries,
            }) => (date, original, entries),
            _ => panic!("no save was requested"),
        }
    }

    fn shot(&mut self, name: &str) {
        if let Some(folder) = std::env::var_os("EZTRACK_SHOTS") {
            let path = std::path::Path::new(&folder).join(format!("{name}.png"));
            self.h.render().unwrap().save(path).unwrap();
        }
    }
}

fn froms(entries: &[DayEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.details.from.as_str()).collect()
}

#[test]
fn log_a_day_with_the_keyboard() {
    let mut w = Window::open();
    w.shot("log-empty");
    w.type_in("From", "clem");
    assert!(w.sees("Clementi"));
    w.shot("log-suggestions");
    w.key(Key::Enter); // picks Clementi and moves to To
    w.h.get_by_role_and_label(Role::TextInput, "To")
        .type_text("buona");
    w.h.run();
    w.key(Key::Enter); // picks Buona Vista and moves to Fare
    w.h.get_by_role_and_label(Role::TextInput, "Fare")
        .type_text("1.09");
    w.h.run();
    w.key(Key::Enter); // adds the trip
    assert!(w.sees("1 trip · $1.09"));

    w.click("Train · Dover to Buona Vista · $1.19"); // quick add
    assert!(w.sees("2 trips · $2.28"));
    w.shot("log-rows");
    assert!(
        w.requests.try_recv().is_err(),
        "nothing is written before Save"
    );

    w.click("Save day");
    let (date, original, entries) = w.saved_day();
    assert_eq!((date, original.len()), (d("2026-12-25"), 0));
    assert_eq!(froms(&entries), ["Clementi", "Dover"]);
    assert_eq!(
        entries[0].details,
        ride(Mode::Bus, "Clementi", "Buona Vista", "1.09")
    );

    // A failed save keeps the trips; a good one clears them.
    w.reply(Reply::Saved {
        result: Err(Error::Conflict),
        data: Ok(sample()),
    });
    assert!(w.sees("2 trips · $2.28") && w.sees("somewhere else"));
    w.click("Save day");
    w.saved_day();
    w.reply(Reply::Saved {
        result: Ok(()),
        data: Ok(sample()),
    });
    assert!(w.sees("0 trips") && w.sees("Saved."));
}

#[test]
fn a_new_place_is_only_added_after_a_yes() {
    let mut w = Window::open();
    for (field, text) in [("From", "Clemnti"), ("To", "Dover"), ("Fare", "1")] {
        w.type_in(field, text);
    }
    w.click("Add");
    assert!(w.sees("is a new place. Did you mean Clementi?") && w.sees("0 trips"));
    w.shot("log-new-place");
    w.click("Keep as typed");
    assert!(w.sees("1 trip · $1.00"));
}

#[test]
fn a_suggestion_can_be_clicked() {
    let mut w = Window::open();
    w.type_in("From", "vis");
    w.click("Buona Vista");
    let value = w.h.get_by_role_and_label(Role::TextInput, "From").value();
    assert_eq!(value.as_deref(), Some("Buona Vista"));
    assert!(
        w.h.get_by_role_and_label(Role::TextInput, "To")
            .is_focused()
    );
}

#[test]
fn logging_onto_a_saved_day_adds_after_its_trips() {
    let mut w = Window::open();
    w.click("<");
    assert!(w.sees("2 trips already saved"));
    w.click("Choose day");
    w.shot("log-choose-day");
    w.click("Wed 23-12-2026 · 3 trips · $3.27");
    assert!(w.sees("3 new trips · $3.27"));
    w.shot("log-saved-day");
    w.click("Save day");
    let (date, original, entries) = w.saved_day();
    assert_eq!(
        (date, original.len(), entries.len()),
        (d("2026-12-24"), 2, 5)
    );
    assert_eq!(entries[..2], original[..]);
    assert!(entries[2..].iter().all(|e| e.id.is_none()));
}

#[test]
fn edit_a_day_adds_in_the_middle_changes_and_deletes() {
    let mut w = Window::open();
    w.click("Edit a day");
    w.click("Wed 23-12-26 · 3 trips");
    w.click_nth("+ Add missing trip here", 1);
    w.type_in("From", "SIM");
    w.key(Key::Enter);
    w.type_in("To", "Clementi");
    w.key(Key::Enter);
    w.type_in("Fare", "0");
    w.shot("edit-form");
    w.key(Key::Enter);
    assert!(w.sees("SIM to Clementi (new)"));
    w.click_nth("Delete", 3);
    w.shot("edit-rows");

    // Another day cannot be opened by accident while there are changes.
    w.click("Tue 22-12-26 · 2 trips");
    assert!(w.sees("Discard your changes?"));
    w.shot("edit-confirm");
    w.click("Keep editing");

    w.click("Save changes");
    let (date, original, entries) = w.saved_day();
    assert_eq!((date, original.len()), (d("2026-12-23"), 3));
    assert_eq!(froms(&entries), ["Clementi", "SIM", "Dover"]);
    assert_eq!((entries[0].id, entries[1].id), (original[0].id, None));
}

#[test]
fn rows_can_be_dragged() {
    let mut w = Window::open();
    w.click("Edit a day");
    w.click("Wed 23-12-26 · 3 trips");
    let from = w.h.get_by_label("Move trip 1").rect().center();
    let below = w.h.get_by_label("Move trip 3").rect().center() + eframe::egui::vec2(0.0, 15.0);
    w.h.drag_at(from);
    w.h.step();
    w.h.hover_at(from + eframe::egui::vec2(0.0, 20.0));
    w.h.step();
    w.h.hover_at(below);
    w.h.step();
    w.shot("edit-drag");
    w.h.drop_at(below);
    w.h.run();
    w.click("Save changes");
    let (_, _, entries) = w.saved_day();
    assert_eq!(froms(&entries), ["Dover", "Buona Vista", "Clementi"]);
}

#[test]
fn deleting_a_whole_day_asks_first() {
    let mut w = Window::open();
    w.click("Edit a day");
    w.click_nth("Delete", 1);
    w.click_nth("Delete", 0);
    w.click("Save changes");
    assert!(w.requests.try_recv().is_err());
    w.click("Delete all trips");
    let (date, _, entries) = w.saved_day();
    assert_eq!((date, entries.len()), (d("2026-12-24"), 0));
}

#[test]
fn a_half_edited_trip_counts_as_unsaved() {
    let mut w = Window::open();
    w.click("Edit a day");
    w.click_nth("Edit", 0);
    w.type_in("Fare", "5");
    w.click("Wed 23-12-26 · 3 trips");
    assert!(w.sees("Discard your changes?"));
    w.click_nth("Discard changes", 1); // the dialog's, not the page's
    assert!(w.sees("Wed 23-12-2026"));
}

#[test]
fn trips_can_be_searched_edited_and_deleted() {
    let mut w = Window::open();
    w.click("Trips");
    assert!(w.sees("60 trips · $65.40"));
    w.shot("trips-all");
    w.type_in("Location", "sim");
    assert!(w.sees("12 trips · $13.08"));
    w.type_in("From date", "20-12-2026");
    assert!(w.sees("2 trips · $2.18"));

    w.click("Trip 58"); // Buona Vista to SIM on the 23rd
    assert!(w.sees("Edit trip #58"));
    w.shot("trips-edit");
    w.h.get_by_role_and_label(Role::TextInput, "Fare").focus();
    w.h.run();
    w.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    w.h.run();
    w.type_in("Fare", "2.50");
    w.click("Save");
    match w.requests.try_recv() {
        Ok(Request::UpdateTrip {
            original,
            date,
            details,
        }) => {
            assert_eq!((original.id, date), (58, d("2026-12-23")));
            assert_eq!(details, ride(Mode::Bus, "Buona Vista", "SIM", "2.50"));
        }
        _ => panic!("no update was requested"),
    }
    // Refused: the edit stays open with a message.
    w.reply(Reply::Saved {
        result: Err(Error::Conflict),
        data: Ok(sample()),
    });
    assert!(w.sees("changed somewhere else") && w.sees("Edit trip #58"));

    w.click("Trip 53");
    assert!(w.sees("Discard your changes?"));
    w.click_nth("Discard changes", 1);
    assert!(w.sees("Edit trip #53"));
    w.click("Delete trip");
    assert!(w.requests.try_recv().is_err(), "deleting asks first");
    w.shot("trips-delete");
    w.click("Delete it");
    assert!(
        matches!(w.requests.try_recv(), Ok(Request::DeleteTrip { original }) if original.id == 53)
    );
    w.reply(Reply::Saved {
        result: Ok(()),
        data: Ok(sample()),
    });
    assert!(w.sees("Click a trip to edit it."));
    w.click("Reset");
    assert!(w.sees("60 trips"));
}

#[test]
fn history_shows_cycles_and_opens_their_trips() {
    let mut w = Window::open();
    w.click("History");
    // 1 and 2 December belong to the November cycle.
    assert!(w.sees("3 Nov to 2 Dec 2026") && w.sees("$5.45"));
    assert!(w.sees("3 Dec to 2 Jan 2027") && w.sees("-$62.05"));
    w.click("December 2026");
    assert!(w.sees("55 trips"));
    w.shot("history");
    w.h.get_by_label("Open in Trips to edit").click();
    w.h.run();
    assert!(w.sees("55 trips · $59.95"));
}

#[test]
fn a_day_can_be_repeated_onto_several_dates() {
    let mut w = Window::open();
    w.click("Repeat a day");
    w.h.get_by_role_and_label(Role::RadioButton, "Wed 23-12-2026")
        .click();
    w.h.run();
    for day in ["28", "29", "24", "29"] {
        w.click(day); // the second click on 29 takes it off again
    }
    assert!(w.sees("6 trips across 2 days · $6.54"));
    assert!(w.sees("Already has trips: 24 Dec."));
    w.shot("repeat");
    w.click("Save all");
    let Ok(Request::SaveDays(days)) = w.requests.try_recv() else {
        panic!("no save was requested")
    };
    let sizes: Vec<_> = days
        .iter()
        .map(|c| (c.date, c.original.len(), c.entries.len()))
        .collect();
    assert_eq!(sizes, [(d("2026-12-24"), 2, 5), (d("2026-12-28"), 0, 3)]);
    assert_eq!(days[0].entries[..2], days[0].original[..]);
    w.reply(Reply::Saved {
        result: Ok(()),
        data: Ok(sample()),
    });
    assert!(w.sees("0 trips across 0 days"));
}

#[test]
fn a_period_can_be_added_and_edited() {
    let mut w = Window::open();
    w.click("Concession periods");
    w.type_in("Start date", "10-01-2027");
    assert!(w.sees("3 Jan to 2 Feb 2027, keeps its $122.00 target"));
    assert!(w.sees("First new cycle: 3 Feb to 2 Mar 2027"));
    w.type_in("Label (optional)", "Cheaper pass");
    w.shot("periods-new");
    w.click("Add period");
    match w.requests.try_recv() {
        Ok(Request::AddPeriod(p)) => {
            assert_eq!((p.start, p.reset_day), (d("2027-01-10"), 3));
            assert_eq!(p.label.as_deref(), Some("Cheaper pass"));
        }
        _ => panic!("no new period was requested"),
    }
    let refused = Error::Invalid("This overlaps another period.".into());
    w.reply(Reply::Saved {
        result: Err(refused),
        data: Ok(sample()),
    });
    assert!(w.sees("This overlaps another period."));

    w.click("Edit");
    assert!(w.sees("Discard your changes?"));
    w.click("Discard changes");
    assert!(w.sees("Edit period"));
    w.type_in("End date (blank means active)", "31-01-2026");
    w.click("Save changes");
    assert!(w.sees("The end date cannot be before the start date."));
    assert!(w.requests.try_recv().is_err());
    w.click("Cancel");
    assert!(w.sees("New period"));
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl eframe::egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn an_excel_file_can_be_dropped_and_imported() {
    let mut w = Window::open();
    w.click("Import and export");
    let path = common::sample_workbook("ui");
    w.h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(path.clone())));
    w.h.step();
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        w.h.step();
        if w.sees("Preview of") {
            break;
        }
    }
    std::fs::remove_file(path).unwrap();
    w.h.run();
    // Clementi to Dover on the 23rd is in the sample data already.
    assert!(w.sees("Leave out 1 trip you already saved"));
    assert!(w.sees("Ready: 2 trips. Skipped: 3 rows."));
    w.h.get_by_label("Show skipped rows").click();
    w.h.run();
    assert!(w.sees("Dec 2026, row 7"));
    w.shot("import");
    w.click("Import 2 trips");
    let Ok(Request::InsertTrips(trips)) = w.requests.try_recv() else {
        panic!("no import")
    };
    assert_eq!(
        trips
            .iter()
            .map(|t| t.details.from.as_str())
            .collect::<Vec<_>>(),
        ["Dover", "Siglap"]
    );
    w.reply(Reply::Saved {
        result: Ok(()),
        data: Ok(sample()),
    });
    assert!(!w.sees("Preview of"));
}

#[test]
fn export_counts_months_by_cycle_and_years_by_date() {
    let mut w = Window::open();
    w.click("Import and export");
    for month in ["November", "December"] {
        w.h.get_by_role_and_label(Role::CheckBox, month).click();
        w.h.run();
    }
    assert!(w.sees("2 months · 60 trips"));
    w.shot("export");
    w.h.get_by_role_and_label(Role::CheckBox, "November")
        .click();
    w.h.run();
    assert!(w.sees("1 month · 55 trips"));
    w.click("Years");
    w.click("2026 · 60 trips");
    assert!(w.sees("1 year · 60 trips"));
    w.click("All time");
    assert!(w.sees("All time · 60 trips"));
}

#[test]
fn the_dashboard_adds_up_and_filters_by_year() {
    let mut w = Window::open();
    w.click("Dashboard");
    assert!(w.sees("$65.40") && w.sees("0 / 2") && w.sees("$32.70"));
    assert!(w.sees("last 2 cycles") && w.sees("Clementi to Dover"));
    assert!(w.sees("60% (36)") && w.sees("40% (24)"));
    w.h.set_size([1280.0, 1560.0].into());
    w.h.run();
    w.shot("dashboard");
    w.h.get_by_role_and_label(Role::ComboBox, "Year").click();
    w.h.run();
    w.click("2026");
    assert!(w.sees("Monthly spending, 2026") && w.sees("Daily spending, 2026"));
}

#[test]
fn the_dashboard_tiles_follow_the_year() {
    let trips = [
        ("2026-12-03", "91"),
        ("2027-01-02", "5"), // still the December cycle
        ("2027-01-03", "20"),
    ];
    let trips = trips.into_iter().enumerate().map(|(i, (date, fare))| Trip {
        id: i as i32,
        number: i + 1,
        date: d(date),
        details: ride(Mode::Bus, "Clementi", "Dover", fare),
        created_at: None,
    });
    let mut w = Window::open_with(Data::new(trips.collect(), Vec::new()));
    w.click("Dashboard");
    let tiles = |w: &Window, values: [&str; 5]| {
        for value in values {
            let found = w.h.query_all_by_label(value).count();
            assert!(found > 0, "no tile shows {value}");
        }
        assert!(w.sees("$96.00 / $81.00"), "this cycle never changes");
    };
    tiles(&w, ["$116.00", "$15.00", "1 / 2", "3", "$58.00"]);
    for (year, values) in [
        ("2026", ["$91.00", "$15.00", "1 / 1", "1", "$96.00"]),
        ("2027", ["$25.00", "$0.00", "0 / 1", "2", "$20.00"]),
        ("All years", ["$116.00", "$15.00", "1 / 2", "3", "$58.00"]),
    ] {
        w.h.get_by_role_and_label(Role::ComboBox, "Year").click();
        w.h.run();
        w.click(year);
        tiles(&w, values);
    }
}

/// Three years of made-up trips with two periods, to see the charts full.
fn three_years() -> Data {
    let mut trips = Vec::new();
    for (i, date) in d("2024-04-20").iter_days().take(980).enumerate() {
        let busy = [0, 4, 5, 3, 5, 4, 1][i % 7] + usize::from(i % 11 == 0) * 3;
        for n in 0..if i % 97 > 88 { 0 } else { busy } {
            let (mode, from, to, fare) = [
                (
                    Mode::Bus,
                    "Opp Clementi Stn Exit A",
                    "Suntec Convention Centre",
                    "0.99",
                ),
                (Mode::Train, "Dover", "Buona Vista", "1.19"),
                (Mode::Bus, "Buona Vista", "SIM", "1.09"),
                (Mode::Train, "SIM", "Clementi", "1.52"),
            ][(n + i / 60) % 4];
            let number = trips.len() + 1;
            let details = ride(mode, from, to, fare);
            trips.push(Trip {
                id: number as i32,
                number,
                date,
                details,
                created_at: None,
            });
        }
    }
    let period = |id, start: &str, end: Option<&str>, threshold: i64| Period {
        id,
        details: PeriodDetails {
            start: d(start),
            end: end.map(d),
            reset_day: 3,
            threshold: threshold.into(),
            label: None,
        },
    };
    let periods = vec![
        period(1, "2024-04-03", Some("2026-07-02"), 81),
        period(2, "2026-07-03", None, 122),
    ];
    Data::new(trips, periods)
}

#[test]
fn the_dashboard_copes_with_years_of_trips() {
    let mut w = Window::open();
    w.reply(Reply::Loaded(Ok(three_years())));
    w.click("Dashboard");
    w.h.set_size([1280.0, 1560.0].into());
    w.h.run();
    assert!(w.sees("last 12 cycles"));
    w.shot("dashboard-full");
    w.h.get_by_role_and_label(Role::ComboBox, "Year").click();
    w.h.run();
    w.click("2025");
    w.h.set_size([1000.0, 820.0].into());
    w.h.run();
    w.shot("dashboard-year-narrow");
    w.click("Import and export");
    w.shot("export-full");
}

#[test]
fn every_screen_works_in_dark_mode_and_every_font() {
    let mut w = Window::open();
    w.click("Dark mode");
    for (screen, shot) in [
        ("Log a day", "dark-log"),
        ("Edit a day", "dark-edit"),
        ("Repeat a day", "dark-repeat"),
        ("Trips", "dark-trips"),
        ("History", "dark-history"),
        ("Dashboard", "dark-dashboard"),
        ("Concession periods", "dark-periods"),
        ("Import and export", "dark-files"),
    ] {
        w.click(screen);
        let height = if screen == "Dashboard" { 1560.0 } else { 820.0 };
        w.h.set_size([1280.0, height].into());
        w.h.run();
        w.shot(shot);
    }
    w.click("Light mode");
    w.click("Trips");
    for font in [
        "Apple",
        "Google Sans",
        "Roboto",
        "Meta",
        "OpenAI",
        "Claude",
        "Comic Sans",
    ] {
        w.h.get_by_role_and_label(Role::ComboBox, "Font").click();
        w.h.run();
        w.click(font);
        assert_eq!(w.h.state().settings().font.label(), font);
        w.shot(&format!("font-{font}"));
    }
}

#[test]
fn a_failed_load_can_be_retried() {
    let mut w = Window::open();
    w.reply(Reply::Loaded(Err(Error::Config(
        "DB_HOST is not set".into(),
    ))));
    assert!(w.sees("DB_HOST is not set"));
    w.click("Try again");
    assert!(matches!(w.requests.try_recv(), Ok(Request::Load)));
}

#[test]
fn only_places_of_the_chosen_mode_are_offered() {
    let mut w = Window::open();
    let offered =
        |w: &Window, name: &str| w.h.query_all_by_role_and_label(Role::Button, name).count() > 0;
    w.h.get_by_role_and_label(Role::TextInput, "From").focus();
    w.h.run();
    for name in ["Clementi", "Dover", "Buona Vista", "SIM"] {
        assert!(offered(&w, name), "{name} is a bus stop");
    }
    w.shot("log-bus-places");
    w.click("Train");
    w.h.get_by_role_and_label(Role::TextInput, "From").focus();
    w.h.run();
    assert!(offered(&w, "Dover") && offered(&w, "Buona Vista"));
    assert!(!offered(&w, "Clementi") && !offered(&w, "SIM"));
}

#[test]
fn a_typo_can_be_fixed_with_one_click() {
    let mut w = Window::open();
    for (field, text) in [("From", "Clemnti"), ("To", "Dover"), ("Fare", "1")] {
        w.type_in(field, text);
    }
    w.click("Add");
    w.click("Use Clementi");
    assert!(w.sees("1 trip · $1.00"));
    w.click("Save day");
    assert_eq!(froms(&w.saved_day().2), ["Clementi"]);
}

#[test]
fn today_goes_back_to_the_current_date() {
    let mut w = Window::open();
    for _ in 0..3 {
        w.click("<");
    }
    assert!(w.sees("Tue 22-12-2026"));
    w.click("Today");
    assert!(w.sees("Fri 25-12-2026") && !w.sees("Tue 22-12-2026"));
}

#[test]
fn a_long_place_list_scrolls_with_the_arrow_keys() {
    let trips = (1..=60).map(|n| Trip {
        id: n,
        number: n as usize,
        date: d("2026-12-20"),
        details: ride(Mode::Bus, &format!("Stop {n:02}"), "Dover", "1"),
        created_at: None,
    });
    let mut w = Window::open_with(Data::new(trips.collect(), Vec::new()));
    w.type_in("From", "stop");
    for _ in 0..30 {
        w.key(Key::ArrowDown);
    }
    w.shot("log-long-list");
    let line = w.h.get_by_role_and_label(Role::Button, "Stop 31").rect();
    let field = w.h.get_by_role_and_label(Role::TextInput, "From").rect();
    assert!(line.top() >= field.bottom() && line.bottom() <= field.bottom() + 250.0);
    assert!(w.sees("Add \"stop\" as a new place"));
    w.key(Key::Enter);
    let value = w.h.get_by_role_and_label(Role::TextInput, "From").value();
    assert_eq!(value.as_deref(), Some("Stop 31"));
}
