//! Draws the README pictures from `demo.db` (see the `demo` example) into
//! `../docs`, without opening a window.

use std::path::Path;
use std::sync::mpsc;

use chrono::Local;
use eframe::egui::{Key, accesskit::Role};
use egui_kittest::{Harness, kittest::Queryable};
use ez_track::db::Db;
use ez_track::settings::Settings;
use ez_track::store::{Backend, Data, Reply};
use ez_track::ui::App;

fn main() {
    let path = Path::new("demo.db");
    assert!(path.exists(), "run `cargo run --example demo` first");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let data = runtime.block_on(async {
        let db = Db::open(path).await.unwrap();
        Data::new(db.trips().await.unwrap(), db.periods().await.unwrap())
    });

    let (requests, _inbox) = tokio::sync::mpsc::unbounded_channel();
    let (sender, replies) = mpsc::channel();
    let backend = Backend { requests, replies };
    let today = Local::now().date_naive();
    let mut h = Harness::builder()
        .with_size([1280.0, 820.0])
        .wgpu()
        .build_eframe(|cc| App::new(&cc.egui_ctx, backend, today, Settings::default()));
    sender.send(Reply::Loaded(Ok(data))).unwrap();
    h.step();
    h.run();

    let shot = |h: &mut Harness<'static, App>, name: &str| {
        // No mouse in the picture, and nothing looks hovered.
        h.event(eframe::egui::Event::PointerGone);
        h.run();
        let path = Path::new("../docs").join(format!("{name}.png"));
        h.render().unwrap().save(&path).unwrap();
        println!("{}", path.display());
    };
    let click = |h: &mut Harness<'static, App>, label: &str| {
        h.get_by_role_and_label(Role::Button, label).click();
        h.run();
    };
    let type_in = |h: &mut Harness<'static, App>, field: &str, text: &str| {
        h.get_by_role_and_label(Role::TextInput, field).focus();
        h.run();
        h.get_by_role_and_label(Role::TextInput, field)
            .type_text(text);
        h.run();
    };
    std::fs::create_dir_all("../docs").unwrap();

    type_in(&mut h, "From", "Blk 990");
    h.key_press(Key::Enter);
    h.run();
    type_in(&mut h, "To", "Waterway");
    h.key_press(Key::Enter);
    h.run();
    type_in(&mut h, "Fare", "1.19");
    h.key_press(Key::Enter);
    h.run();
    type_in(&mut h, "From", "p");
    shot(&mut h, "log-a-day");
    h.key_press(Key::Escape);
    h.run();

    click(&mut h, "Edit a day");
    shot(&mut h, "edit-a-day");
    click(&mut h, "History");
    shot(&mut h, "history");
    click(&mut h, "Dashboard");
    h.set_size([1280.0, 1560.0].into());
    h.run();
    shot(&mut h, "dashboard");
    click(&mut h, "Dark mode");
    shot(&mut h, "dashboard-dark");
}
