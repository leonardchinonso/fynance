## Running the Backend

See `backend/RUNNING.md` for the full setup and run guide: prerequisites, configuration, all CLI subcommands with examples, dev workflow, testing, logging, and troubleshooting.

Two local-dev gotchas worth knowing:

- Never pipe the dev server through a sink like `head`/`tail` (e.g. `cargo run -- serve | head -20`). When the sink exits it closes the pipe and the spawned `fynance` process dies with it, which looks identical to a silent startup crash. Run it backgrounded into a log file and `grep` the log afterwards instead.
- On Windows, a full `cargo test` or `cargo build` cannot relink `backend/target/debug/fynance.exe` while a `cargo run -- serve` instance is using it ("failed to remove file"). While iterating with the server up, validate with `cargo clippy` and `cargo test --lib` (neither relinks the running binary) and restart the server only at deliberate checkpoints.
