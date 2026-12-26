# EZ-Track (SQLite version)

A Windows desktop app that logs bus and train trips in Singapore and shows
whether a monthly concession pass pays for itself. Written in Rust with egui.

It needs no server, account or internet connection. Trips are kept in one file,
`%APPDATA%\EZ-Track\trips.db`, which is created the first time the app starts.
Copy that file to back up your trips. Set `EZTRACK_DB` to use another file.

Run it from this folder with `cargo run --release`. The finished program is
`ez-track.exe` in the build folder. It holds no trips and no login, so it can be
shared. To also keep your Windows user name out of it, and to run on PCs without the Visual
C++ runtime, build it in PowerShell with:

```powershell
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~ -C target-feature=+crt-static"
cargo build --release
Remove-Item Env:RUSTFLAGS
```

A new file starts with one concession period: $122, resetting on the 3rd. Change
it under Concession periods.

| File | What it holds |
| --- | --- |
| `src/cycles.rs` | Which cycle a date belongs to, and its threshold |
| `src/summary.rs` | Totals per cycle, per calendar year and overall |
| `src/model.rs` | Trips and periods, and the rules they must pass |
| `src/db.rs` | All reads and writes; each write is one transaction |
| `src/insights.rs` | Dashboard figures |
| `src/settings.rs` | The font and theme choice, saved in `%APPDATA%\EZ-Track\settings.txt` |
| `src/files.rs` | Excel import and CSV export |
| `src/places.rs` | Place-name suggestions |
| `src/store.rs` | The loaded data, and the thread that talks to the database |
| `src/ui/` | The window: one file per screen, plus shared widgets and colours |
| `src/names.rs` | Tidies place names before they are saved, and matches spellings of the same place |

## Sample trips and screenshots

`cargo run --example demo` writes `demo.db`, with two years of invented trips. Set
`EZTRACK_DB` to it to open it. `cargo run --example screenshots` then redraws the
pictures in `../docs`.

## Fonts

Comic Sans is loaded from Windows, because it may not be shipped with the app;
Comic Neue stands in for it elsewhere. The other fonts are unmodified copies from
the [Google Fonts repository](https://github.com/google/fonts). Each one's
licence is next to it in `assets/fonts`. "Google Sans" is a trademark of Google
LLC, which is not connected with this app.

## Build folder

Build output should stay out of OneDrive. On each computer, create
`.cargo/config.toml` (git-ignored):

```toml
[build]
target-dir = "C:/Users/<you>/AppData/Local/ez-track-sqlite/target"
```

## Tests

`cargo test` runs everything. The database tests use throwaway files in the temp
folder. Set `EZTRACK_SHOTS` to a folder to also save pictures of the screens.
