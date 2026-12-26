# EZ-Track

A Windows desktop app that answers one question for public transport users in
Singapore: **is my monthly concession pass worth it?**

Log your bus and train trips, and EZ-Track adds up the fares for each concession
cycle, compares them with the price of the pass, and shows how much you saved or
how far you are from breaking even.

![The dashboard, with monthly spending against the pass price](docs/dashboard.png)

*All screenshots use invented trips.*

## Features

- **Log a day quickly.** Suggestions as you type, one-click recent routes, or
  start from a past day.
- **Fix any day.** Add a missed trip in the middle, drag to reorder, edit or
  delete. Nothing changes until you save.
- **Cycles that match your pass.** Cycles can reset on any day from 1 to 28, and
  a new price or reset day keeps older months as they were.
- **Tidy place names.** "King Albert Pk Stn" and "king albert park station" are
  the same place, and likely typos are questioned before they are saved.
- **Dashboard.** Spending per cycle, a daily heatmap, top routes, bus against
  train, and year over year.
- **Excel import and CSV export.**
- **Private.** Your trips stay in one file on your computer. No account, server
  or internet connection.

| Log a day | Edit a day |
| --- | --- |
| ![Logging a trip with suggestions](docs/log-a-day.png) | ![Editing a saved day](docs/edit-a-day.png) |

| History | Dark mode |
| --- | --- |
| ![One row per concession cycle](docs/history.png) | ![The dashboard in dark mode](docs/dashboard-dark.png) |

## Download

Get `EZ-Track.exe` from the
[releases page](https://github.com/leonardpoon/transit-concession-tracker/releases)
and open it. There is nothing to install.

The program is not code-signed, so Windows may show "Windows protected your PC".
Choose **More info**, then **Run anyway**, or build it yourself as below.

Your trips are saved in `%APPDATA%\EZ-Track\trips.db`. Copy that file to back
them up.

## Build it yourself

You need [Rust](https://rustup.rs) and, on Windows, the Visual Studio C++ build
tools.

```powershell
git clone -b sqlite https://github.com/leonardpoon/transit-concession-tracker.git
cd transit-concession-tracker\rust-app
cargo run --release
```

To try it with two years of invented trips:

```powershell
cargo run --example demo
$env:EZTRACK_DB = "demo.db"
cargo run --release
```

`cargo test` runs all the tests, including the ones that drive the real window.

## How it is built

- **Rust**, with [egui](https://github.com/emilk/egui) for a native window (no
  browser inside) and [SQLite](https://sqlite.org) through
  [sqlx](https://github.com/launchbadge/sqlx) for storage.
- Database work runs on its own thread, so the window never freezes.
- Every save is a single transaction, and is refused if the day changed since it
  was opened.
- Money is exact: decimals in the app, whole cents in the file.

More detail is in [rust-app/README.md](rust-app/README.md).

## The other versions

This branch keeps trips in a local file. The `rust-app` branch is the same app
with a MySQL or TiDB database, for using it on several computers. The Python
files in this folder are the original command-line version, which the desktop app
replaced; [PROJECT_REPORT.md](PROJECT_REPORT.md) and
[DEPLOYMENT.md](DEPLOYMENT.md) describe that one.
