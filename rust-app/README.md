# EZ-Track (Rust desktop app)

Replaces the Python CLI in the parent folder and uses the same database.

Built so far: the database layer and cycle rules, and the window with Log a day,
Edit a day, Repeat a day, Trips and History. The other menu items are greyed out until they are built.

Run it from this folder with `cargo run --release`. It reads `.env` from this
folder, the parent folder, or next to the program. **Saving in the window writes
to the database named there.**

| File | What it holds |
| --- | --- |
| `src/cycles.rs` | Which cycle a date belongs to, and its threshold |
| `src/summary.rs` | Totals per cycle, per calendar year and overall |
| `src/model.rs` | Trips and periods, and the rules they must pass |
| `src/db.rs` | All reads and writes; each write is one transaction |
| `src/places.rs` | Place-name suggestions |
| `src/store.rs` | The loaded data, and the thread that talks to the database |
| `src/ui/` | The window: one file per screen, plus shared widgets and colours |
| `src/config.rs` | Settings from `.env` (same names as the CLI) |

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
