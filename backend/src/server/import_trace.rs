//! Timing and outcome logging for the bulk-write endpoints, so a slow import
//! can be told apart from a slow lock wait. Emits one `import_done` or
//! `import_failed` INFO line per call and never logs row contents.

use std::sync::MutexGuard;
use std::time::Instant;

use crate::server::error::AppError;
use crate::server::state::AppState;
use crate::storage::Db;

pub struct ImportTrace {
    route: &'static str,
    account: String,
    pub rows_in: u64,
    pub inserted: u64,
    pub duplicate: u64,
    pub dry_run: bool,
    lock_wait_ms: u64,
    db_ms: u64,
}

impl ImportTrace {
    pub fn new(route: &'static str, account: &str, rows_in: usize) -> Self {
        Self {
            route,
            account: if account.is_empty() { "-" } else { account }.to_string(),
            rows_in: rows_in as u64,
            inserted: 0,
            duplicate: 0,
            dry_run: false,
            lock_wait_ms: 0,
            db_ms: 0,
        }
    }

    /// Take the DB mutex, adding the time spent waiting for it.
    pub fn lock<'a>(&mut self, state: &'a AppState) -> MutexGuard<'a, Db> {
        let started = Instant::now();
        let guard = state.db();
        self.lock_wait_ms += started.elapsed().as_millis() as u64;
        guard
    }

    /// Run a database write, adding the time it took.
    pub fn time_db<T>(&mut self, write: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let out = write();
        self.db_ms += started.elapsed().as_millis() as u64;
        out
    }

    pub fn finish<T>(&self, result: &Result<T, AppError>) {
        match result {
            Ok(_) => self.log_done(),
            Err(e) => self.log_failed(e),
        }
    }

    fn log_done(&self) {
        tracing::info!(
            route = self.route,
            account = %self.account,
            rows_in = self.rows_in,
            inserted = self.inserted,
            duplicate = self.duplicate,
            lock_wait_ms = self.lock_wait_ms,
            db_ms = self.db_ms,
            dry_run = self.dry_run,
            "import_done"
        );
    }

    fn log_failed(&self, error: &AppError) {
        tracing::warn!(
            route = self.route,
            account = %self.account,
            rows_in = self.rows_in,
            lock_wait_ms = self.lock_wait_ms,
            db_ms = self.db_ms,
            code = error.code_str(),
            "import_failed"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tempfile::NamedTempFile;

    use super::*;

    fn test_state() -> (AppState, NamedTempFile) {
        let file = NamedTempFile::new().expect("temp file");
        let db = Db::open(file.path()).expect("test db");
        let state = AppState {
            db: Arc::new(Mutex::new(db)),
            progress_channels: Arc::new(Mutex::new(HashMap::new())),
            loopback_only: true,
        };
        (state, file)
    }

    #[test]
    fn empty_account_is_labelled_with_a_dash() {
        assert_eq!(ImportTrace::new("/x", "", 3).account, "-");
        assert_eq!(ImportTrace::new("/x", "monzo", 3).account, "monzo");
    }

    #[test]
    fn lock_wait_counts_time_blocked_on_the_mutex() {
        let (state, _file) = test_state();
        let holder = state.clone();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let _guard = holder.db();
            held_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(150));
        });
        held_rx.recv().unwrap();

        let mut trace = ImportTrace::new("/x", "a", 1);
        let _guard = trace.lock(&state);
        assert!(trace.lock_wait_ms >= 50, "waited {}", trace.lock_wait_ms);
        handle.join().unwrap();
    }

    #[test]
    fn time_db_returns_the_write_result_and_accumulates() {
        let mut trace = ImportTrace::new("/x", "a", 1);
        let out = trace.time_db(|| {
            std::thread::sleep(Duration::from_millis(30));
            7
        });
        assert_eq!(out, 7);
        assert!(trace.db_ms >= 20, "db_ms {}", trace.db_ms);
        trace.time_db(|| std::thread::sleep(Duration::from_millis(30)));
        assert!(trace.db_ms >= 40, "db_ms {}", trace.db_ms);
    }
}
