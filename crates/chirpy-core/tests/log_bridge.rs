//! A host without a tracing subscriber (the egui app, with its `log` file
//! logger) still receives the core's log lines, under the core's target.

use std::sync::Mutex;

struct Capture(Mutex<Vec<(log::Level, String, String)>>);

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        self.0.lock().unwrap().push((
            record.level(),
            record.target().to_owned(),
            record.args().to_string(),
        ));
    }

    fn flush(&self) {}
}

static CAPTURE: Capture = Capture(Mutex::new(Vec::new()));

#[test]
fn tracing_events_reach_a_log_logger() {
    log::set_logger(&CAPTURE).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    let words =
        chirpy_core::redact::words("fetch https://x/y failed", chirpy_core::redact::is_link);
    tracing::warn!("download failed: {words}");
    let lines = CAPTURE.0.lock().unwrap();
    assert!(
        lines
            .iter()
            .any(|(level, target, text)| *level == log::Level::Warn
                && target.starts_with("log_bridge")
                && text == "download failed: fetch <link> failed"),
        "{lines:?}"
    );
}
