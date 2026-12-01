//! Keeps the console readable: the same line over and over, or a burst of
//! lines from one place in the code, is held back and counted.
//!
//! For each line that passed the level filter:
//! - errors always show;
//! - a line like one shown less than [`Rules::repeat`] ago is held back
//!   ("like": the same place in the code and the same words, numbers aside,
//!   so a frame-rate line every 10 seconds shows every 30);
//! - one place in the code shows at most [`Rules::burst`] lines in
//!   [`Rules::burst_window`]; the rest are held back.
//!
//! The next line shown of a kind first says on a line of its own how many
//! were held back. Only the console is thinned: the side console's list of
//! warnings ([`super::recent`]) sees every one.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Context, Filter};

/// The limits.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// A line like one shown this recently is held back.
    pub repeat: Duration,
    /// Lines one place in the code shows in [`Rules::burst_window`].
    pub burst: u32,
    pub burst_window: Duration,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            repeat: Duration::from_secs(30),
            burst: 5,
            burst_window: Duration::from_secs(10),
        }
    }
}

impl Rules {
    /// The rules `VICTORY_LOG_QUIET`, `VICTORY_LOG_REPEAT_SECS` and
    /// `VICTORY_LOG_BURST` ask for; `None`: every line. Unset, the console
    /// is thinned when standard error is one (`terminal`).
    pub fn from_env(terminal: bool) -> Option<Rules> {
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().to_ascii_lowercase())
        };
        let on = match var("VICTORY_LOG_QUIET").as_deref() {
            Some("0" | "off" | "false" | "no") => false,
            Some("1" | "on" | "true" | "yes") => true,
            _ => terminal,
        };
        if !on {
            return None;
        }
        let mut rules = Rules::default();
        if let Some(secs) = var("VICTORY_LOG_REPEAT_SECS").and_then(|v| v.parse::<u64>().ok()) {
            rules.repeat = Duration::from_secs(secs);
        }
        if let Some(lines) = var("VICTORY_LOG_BURST").and_then(|v| v.parse::<u32>().ok()) {
            rules.burst = lines.max(1);
        }
        Some(rules)
    }
}

/// What to do with a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Show it, after saying how many lines like it (`like`) and how many
    /// more from its place in the code (`place`) were held back since.
    Show {
        like: u64,
        place: u64,
    },
    Hold,
}

/// The rules' memory: when each kind of line was last shown, and each
/// place's lines in its current window.
pub struct Gate {
    rules: Rules,
    shapes: HashMap<u64, Shape>,
    places: HashMap<u64, Place>,
}

struct Shape {
    shown: Instant,
    held: u64,
}

struct Place {
    since: Instant,
    shown: u32,
    held: u64,
}

/// Kinds of line remembered before those not shown within the rules'
/// repeat time are forgotten.
const SHAPES: usize = 4096;

impl Gate {
    pub fn new(rules: Rules) -> Gate {
        Gate {
            rules,
            shapes: HashMap::new(),
            places: HashMap::new(),
        }
    }

    /// A line `text` from `place` (any number naming a place in the code)
    /// at `now`; `always`: shown whatever (errors).
    pub fn admit(&mut self, place: u64, always: bool, text: &str, now: Instant) -> Verdict {
        if always {
            return Verdict::Show { like: 0, place: 0 };
        }
        let shape = shape(place, text);
        if let Some(seen) = self.shapes.get_mut(&shape)
            && now.saturating_duration_since(seen.shown) < self.rules.repeat
        {
            seen.held += 1;
            return Verdict::Hold;
        }
        let here = self.places.entry(place).or_insert(Place {
            since: now,
            shown: 0,
            held: 0,
        });
        if now.saturating_duration_since(here.since) >= self.rules.burst_window {
            (here.since, here.shown) = (now, 0);
        }
        if here.shown >= self.rules.burst {
            here.held += 1;
            return Verdict::Hold;
        }
        here.shown += 1;
        let place_held = std::mem::take(&mut here.held);
        if self.shapes.len() >= SHAPES {
            let repeat = self.rules.repeat;
            self.shapes
                .retain(|_, s| now.saturating_duration_since(s.shown) < repeat);
        }
        let like = self
            .shapes
            .insert(
                shape,
                Shape {
                    shown: now,
                    held: 0,
                },
            )
            .map_or(0, |s| s.held);
        Verdict::Show {
            like,
            place: place_held,
        }
    }
}

/// A line's kind: its place and its words, each run of digits one `#`.
pub fn shape(place: u64, text: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    place.hash(&mut hash);
    let mut digits = false;
    for b in text.bytes() {
        if b.is_ascii_digit() {
            if !digits {
                hash.write_u8(b'#');
            }
            digits = true;
        } else {
            hash.write_u8(b);
            digits = false;
        }
    }
    hash.finish()
}

/// The line that says what was held back before a line from `target`.
pub fn held_note(like: u64, place: u64, target: &str, rules: &Rules) -> String {
    let mut parts = Vec::new();
    if like > 0 {
        let s = if like == 1 { "" } else { "s" };
        parts.push(format!(
            "{like} line{s} like the next one held back (repeats within {} s)",
            rules.repeat.as_secs()
        ));
    }
    if place > 0 {
        parts.push(format!(
            "{place} more lines from {target} held back (over {} in {} s)",
            rules.burst,
            rules.burst_window.as_secs_f64()
        ));
    }
    format!("  ... {}", parts.join("; "))
}

/// The console's filter: [`Gate`] over each event, the notes written to
/// the console's writer.
pub(super) struct Quiet<W> {
    rules: Rules,
    gate: Mutex<Gate>,
    out: W,
}

impl<W> Quiet<W> {
    pub(super) fn new(rules: Rules, out: W) -> Quiet<W> {
        Quiet {
            rules,
            gate: Mutex::new(Gate::new(rules)),
            out,
        }
    }
}

impl<S: Subscriber, W: for<'w> MakeWriter<'w> + 'static> Filter<S> for Quiet<W> {
    fn enabled(&self, _: &Metadata<'_>, _: &Context<'_, S>) -> bool {
        true
    }

    fn event_enabled(&self, event: &Event<'_>, _: &Context<'_, S>) -> bool {
        let meta = event.metadata();
        let mut text = String::new();
        event.record(&mut Words(&mut text));
        let mut place = DefaultHasher::new();
        meta.callsite().hash(&mut place);
        let verdict = self
            .gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .admit(
                place.finish(),
                *meta.level() == Level::ERROR,
                &text,
                Instant::now(),
            );
        match verdict {
            Verdict::Hold => false,
            Verdict::Show { like, place } => {
                if like + place > 0 {
                    let note = held_note(like, place, meta.target(), &self.rules);
                    let _ = writeln!(self.out.make_writer(), "{note}");
                }
                true
            }
        }
    }
}

/// An event's message and fields as one line.
pub(super) struct Words<'a>(pub(super) &'a mut String);

impl tracing::field::Visit for Words<'_> {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.0.insert_str(0, value);
        } else {
            self.0.push_str(&format!(" {}={value}", field.name()));
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0.insert_str(0, &format!("{value:?}"));
        } else {
            self.0.push_str(&format!(" {}={value:?}", field.name()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, secs: f64) -> Instant {
        start + Duration::from_secs_f64(secs)
    }

    #[test]
    fn a_line_like_one_shown_recently_waits_and_is_counted() {
        let t0 = Instant::now();
        let mut gate = Gate::new(Rules::default());
        let line = |n: u32| format!("textures with levels on demand: {n} alive, 4 MB");
        // A line every 5 seconds for a minute, its numbers changing.
        let verdicts: Vec<_> = (0..13)
            .map(|i| gate.admit(7, false, &line(i), at(t0, 5.0 * f64::from(i))))
            .collect();
        let shown: Vec<_> = verdicts
            .iter()
            .enumerate()
            .filter(|(_, v)| **v != Verdict::Hold)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(shown, [0, 6, 12]);
        assert_eq!(verdicts[6], Verdict::Show { like: 5, place: 0 });
        // Other words from the same place are their own kind.
        assert_eq!(
            gate.admit(7, false, "something else", at(t0, 61.0)),
            Verdict::Show { like: 0, place: 0 }
        );
    }

    #[test]
    fn a_burst_from_one_place_shows_its_first_lines() {
        let t0 = Instant::now();
        let mut gate = Gate::new(Rules::default());
        let held = (0..26u8)
            .filter(|i| {
                gate.admit(
                    3,
                    false,
                    &format!("shader {} does not translate", char::from(b'a' + i)),
                    t0,
                ) == Verdict::Hold
            })
            .count();
        assert_eq!(held, 21);
        // Another place is not held back by it.
        assert_eq!(
            gate.admit(4, false, "other", t0),
            Verdict::Show { like: 0, place: 0 }
        );
        // After the window the next line says how many were held back.
        assert_eq!(
            gate.admit(3, false, "shader z2 does not translate", at(t0, 10.0)),
            Verdict::Show { like: 0, place: 21 }
        );
    }

    #[test]
    fn errors_always_show() {
        let t0 = Instant::now();
        let mut gate = Gate::new(Rules::default());
        for _ in 0..20 {
            assert_eq!(
                gate.admit(1, true, "device removed", t0),
                Verdict::Show { like: 0, place: 0 }
            );
        }
    }

    #[test]
    fn digits_are_one_kind_letters_are_not() {
        assert_eq!(
            shape(1, "fps=29.98 frame_ms=33.4"),
            shape(1, "fps=30.00 frame_ms=33.3")
        );
        assert_ne!(shape(1, "hash=02384a60"), shape(1, "hash=5dc3b259"));
        assert_ne!(shape(1, "same"), shape(2, "same"));
    }

    #[test]
    fn rules_from_the_environment_default_to_the_console_only() {
        // (Reads variables nobody sets in the test run.)
        if std::env::var_os("VICTORY_LOG_QUIET").is_none() {
            assert!(Rules::from_env(true).is_some());
            assert!(Rules::from_env(false).is_none());
        }
    }

    #[test]
    fn the_note_says_both_counts() {
        let note = held_note(5, 24, "victory_gpu::device", &Rules::default());
        assert_eq!(
            note,
            "  ... 5 lines like the next one held back (repeats within 30 s); \
             24 more lines from victory_gpu::device held back (over 5 in 10 s)"
        );
    }
}
