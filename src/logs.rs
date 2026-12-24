//! A short in-memory log, shown by the "Show Logs" window.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static START: OnceLock<Instant> = OnceLock::new();
const KEEP: usize = 500;

pub fn add(message: impl AsRef<str>) {
    let seconds = START.get_or_init(Instant::now).elapsed().as_secs();
    let line = format!("{:02}:{:02}  {}", seconds / 60, seconds % 60, message.as_ref());
    let mut lines = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if lines.len() == KEEP {
        lines.remove(0);
    }
    lines.push(line);
}

pub fn text() -> String {
    LINES.lock().unwrap_or_else(|e| e.into_inner()).join("\n")
}

/// The release build has no console, so crashes inside libraries are logged here.
pub fn catch_panics() {
    add("Polyview started");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        add(format!("Internal error: {info}"));
        previous(info);
    }));
}
