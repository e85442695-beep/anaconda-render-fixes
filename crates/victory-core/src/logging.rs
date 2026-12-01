//! One tracing setup for every binary.
//!
//! Filter with `VICTORY_LOG` (falls back to `RUST_LOG`), e.g.
//! `VICTORY_LOG=victory_loader=trace,info`. Debug and trace output exist
//! only in builds with the `diagnostics` feature; a plain release build
//! logs info and above whatever the filter asks for.
//!
//! The console is kept readable ([`quiet`]): a line like one shown in the
//! last 30 seconds, or a sixth line from one place in the code within 10
//! seconds, is held back and counted, and the next line of its kind says
//! how many were. Errors always show. On by default when standard error is
//! a console window; output redirected to a file keeps every line.
//! `VICTORY_LOG_QUIET=0` shows every line in the console too, `=1` thins a
//! file as well; `VICTORY_LOG_REPEAT_SECS` (30) and `VICTORY_LOG_BURST` (5)
//! change the two limits.
//!
//! Warnings and errors are also kept for the in-game side console
//! ([`recent`]), held back or not.

pub mod quiet;
pub mod recent;

use std::io::IsTerminal;

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

pub fn init(default_level: &str) {
    let filter = std::env::var("VICTORY_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(v).ok())
        .unwrap_or_else(|| EnvFilter::new(default_level));
    let rules = quiet::Rules::from_env(std::io::stderr().is_terminal());
    let _ = subscriber(filter, rules, std::io::stderr).try_init();
}

/// The layers [`init`] sets up, writing to `out`; `rules`: `None` shows
/// every line.
fn subscriber<W>(
    filter: EnvFilter,
    rules: Option<quiet::Rules>,
    out: W,
) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'w> MakeWriter<'w> + Clone + Send + Sync + 'static,
{
    let quiet = rules.map(|rules| quiet::Quiet::new(rules, out.clone()));
    tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(recent::Recent)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_writer(out)
                .with_filter(quiet),
        )
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// What was written, shared with the writer.
    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'w> MakeWriter<'w> for Captured {
        type Writer = Captured;
        fn make_writer(&'w self) -> Captured {
            self.clone()
        }
    }

    fn lines(rules: Option<quiet::Rules>, emit: impl FnOnce()) -> Vec<String> {
        let out = Captured::default();
        let subscriber = subscriber(EnvFilter::new("info"), rules, out.clone());
        tracing::subscriber::with_default(subscriber, emit);
        let bytes = out.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(plain)
            .collect()
    }

    /// A line without its colours.
    fn plain(line: &str) -> String {
        let mut out = String::new();
        let mut rest = line;
        while let Some(at) = rest.find('\x1b') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            rest = rest.find('m').map_or("", |m| &rest[m + 1..]);
        }
        out.push_str(rest);
        out
    }

    fn spam() {
        for frame in 0..40 {
            tracing::info!(frame, "textures with levels on demand: 19 alive");
        }
        // The same words but a number: held back as repeats.
        for slot in 0..29 {
            tracing::warn!(slot, "a pipeline creation method that is not implemented");
        }
        // Different words from one place: a burst.
        for name in ["vs", "ps", "cs", "gs", "hs", "ds", "ms", "as"] {
            tracing::warn!("shader {name} does not translate");
        }
        tracing::error!("device removed");
        tracing::error!("device removed");
    }

    #[test]
    fn quiet_console_holds_back_repeats_and_says_so() {
        let shown = lines(Some(quiet::Rules::default()), spam);
        let text = shown.join("\n");
        assert_eq!(
            shown
                .iter()
                .filter(|l| l.contains("levels on demand"))
                .count(),
            1,
            "{text}"
        );
        assert_eq!(
            shown
                .iter()
                .filter(|l| l.contains("creation method"))
                .count(),
            1,
            "{text}"
        );
        // One place in the code: five lines, then held back.
        assert_eq!(
            shown
                .iter()
                .filter(|l| l.contains("does not translate"))
                .count(),
            5,
            "{text}"
        );
        // Errors always show.
        assert_eq!(
            shown
                .iter()
                .filter(|l| l.contains("device removed"))
                .count(),
            2,
            "{text}"
        );
        assert!(
            !text.contains("held back"),
            "nothing came after the held lines: {text}"
        );
    }

    #[test]
    fn every_line_without_rules() {
        let shown = lines(None, spam);
        assert_eq!(shown.len(), 40 + 29 + 8 + 2);
    }

    #[test]
    fn the_next_line_of_its_kind_counts_what_was_held_back() {
        let rules = quiet::Rules {
            repeat: std::time::Duration::ZERO,
            burst: 2,
            burst_window: std::time::Duration::from_millis(50),
        };
        let shown = lines(Some(rules), || {
            // One place in the code.
            let warn = |slot: u32| tracing::warn!(slot, "pipeline method missing");
            (0..6).for_each(warn);
            std::thread::sleep(std::time::Duration::from_millis(80));
            warn(6);
        });
        assert_eq!(shown.len(), 4, "{shown:#?}");
        assert!(
            shown[2].contains("4 more lines from victory_core::logging::tests held back"),
            "{shown:#?}"
        );
        assert!(shown[3].contains("slot=6"), "{shown:#?}");
        assert!(recent::counts().0 >= 7);
    }
}
