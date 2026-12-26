# EZ-Track (Rust desktop app)

Replaces the Python CLI in the parent folder and uses the same database.

Run it from this folder with `cargo run --release`. It looks for `.env` in the
current folder, the program's folder, and the folder above each.

To make a release, raise `version` in `Cargo.toml`, then in PowerShell:

```powershell
$env:EZTRACK_BUNDLE_ENV = (Resolve-Path ..\.env).Path
cargo build --release
Remove-Item Env:EZTRACK_BUNDLE_ENV
```

Copy `ez-track.exe` from the build folder to a new `dist\v.X.Y\EZ-Track.exe`.
This builds the database login into the file, so it needs no `.env` and ignores
any it finds. Anyone who has the file can extract the password: never share or
upload it. If the password changes, build a new release. Without the variable,
the login is left out and `.env` is read as above.

**Saving in the window writes
to the database named there.**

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
| `src/config.rs` | Settings from `.env` (same names as the CLI) |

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
target-dir = "C:/Users/<you>/AppData/Local/ez-track/target"
```

## Tests

`cargo test` runs the rule and window tests and needs no database. Set
`EZTRACK_SHOTS` to a folder to also save pictures of the screens.

The database tests need throwaway servers. They only connect to 127.0.0.1 and
never read `.env`. In PowerShell:

```powershell
docker run -d --rm --name eztrack-test-mysql -p 127.0.0.1:33306:3306 --tmpfs /var/lib/mysql -e MYSQL_ROOT_PASSWORD=test mysql:8.0
docker run -d --rm --name eztrack-test-tidb -p 127.0.0.1:34000:4000 pingcap/tidb:v8.5.3

cargo test --test database -- --ignored        # MySQL

$env:EZTRACK_TEST_PORT = "34000"; $env:EZTRACK_TEST_PASSWORD = ""
cargo test --test database -- --ignored        # TiDB
```

`cargo run --example check_live` prints totals from the database in `.env`. It
only reads.
