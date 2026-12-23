//! Printing the semantic state as it changes.
//!
//! What makes an engine readable is seeing the whole state after every step, so
//! every selector that changes a context prints one block: a heading naming the
//! text that changed it, then the state it produced.
//!
//! Tracing is off by default, so the libraries stay silent; a driver turns it
//! on. It is cheap to leave on: selectors only run when a head reaches the end
//! of its index, so a whole statement produces a handful of blocks.

use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const WIDTH: usize = 64;

type Sink = Box<dyn FnMut(&str) + Send>;

static ENABLED: AtomicBool = AtomicBool::new(false);
static SINK: Mutex<Option<Sink>> = Mutex::new(None);

/// Hand every block to `sink` from here on.
pub fn enable(sink: impl FnMut(&str) + Send + 'static) {
    *SINK.lock().unwrap() = Some(Box::new(sink));
    ENABLED.store(true, Ordering::Relaxed);
}

pub fn disable() {
    ENABLED.store(false, Ordering::Relaxed);
    *SINK.lock().unwrap() = None;
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Print `state` under a heading naming the text that produced it.
///
/// The state is rendered only while tracing is on, which matters because some
/// of it - the running product of a resolver - is expensive to write out.
pub fn state(matched: &str, state: &impl Display) {
    if !is_enabled() {
        return;
    }

    let heading = format!("── {matched:?} ");
    let rule = "─".repeat(WIDTH.saturating_sub(heading.chars().count()));
    let block = format!("{heading}{rule}\n{state}\n");

    if let Some(sink) = SINK.lock().unwrap().as_mut() {
        sink(&block);
    }
}
