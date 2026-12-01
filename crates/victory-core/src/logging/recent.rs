//! The latest warnings and errors, for the in-game side console: every one
//! that passed the level filter, whether the console showed it or not.
//! Lines of one kind (see [`super::quiet::shape`]) share an entry that
//! counts them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// A warning or error, and how often its kind came.
#[derive(Clone, Debug)]
pub struct Warning {
    /// The module's last name, a colon, the message and its fields.
    pub text: String,
    pub error: bool,
    pub times: u64,
    pub last: Instant,
}

/// Kinds kept, the newest first.
const KEPT: usize = 8;
/// Characters kept of a line.
const CHARS: usize = 160;

static LATEST: Mutex<Vec<(u64, Warning)>> = Mutex::new(Vec::new());
/// Warnings and errors since the start.
static COUNTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The latest kinds of warning, the newest first.
pub fn latest() -> Vec<Warning> {
    LATEST
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|(_, w)| w.clone())
        .collect()
}

/// Warnings and errors since the start.
pub fn counts() -> (u64, u64) {
    (
        COUNTS[0].load(Ordering::Relaxed),
        COUNTS[1].load(Ordering::Relaxed),
    )
}

/// Keeps `text` as the newest.
pub fn note(text: &str, error: bool, now: Instant) {
    COUNTS[usize::from(error)].fetch_add(1, Ordering::Relaxed);
    let kind = super::quiet::shape(u64::from(error), text);
    let mut latest = LATEST.lock().unwrap_or_else(PoisonError::into_inner);
    let warning = match latest.iter().position(|(k, _)| *k == kind) {
        Some(i) => {
            let (_, mut w) = latest.remove(i);
            (w.text, w.times, w.last) = (text.chars().take(CHARS).collect(), w.times + 1, now);
            w
        }
        None => Warning {
            text: text.chars().take(CHARS).collect(),
            error,
            times: 1,
            last: now,
        },
    };
    latest.insert(0, (kind, warning));
    latest.truncate(KEPT);
}

/// The layer that feeds [`latest`].
pub(super) struct Recent;

impl<S: Subscriber> Layer<S> for Recent {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let meta = event.metadata();
        if *meta.level() > Level::WARN {
            return;
        }
        let module = meta.target().rsplit("::").next().unwrap_or_default();
        let mut text = format!("{module}: ");
        let mut words = String::new();
        event.record(&mut super::quiet::Words(&mut words));
        text.push_str(&words);
        note(&text, *meta.level() == Level::ERROR, Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_counted_and_the_newest_comes_first() {
        let now = Instant::now();
        note("zz_test_device: pipeline method missing slot=1", false, now);
        note("zz_test_device: pipeline method missing slot=2", false, now);
        note("zz_test_pipeline: shader does not translate", false, now);
        let latest = latest();
        let mine: Vec<_> = latest
            .iter()
            .filter(|w| w.text.starts_with("zz_test_"))
            .collect();
        assert_eq!(mine[0].text, "zz_test_pipeline: shader does not translate");
        assert_eq!(mine[1].times, 2);
        assert_eq!(
            mine[1].text,
            "zz_test_device: pipeline method missing slot=2"
        );
    }
}
