//! Time limits for figure redraws during an import.
//!
//! A redraw is a chain of model calls (source reading, drawing turns, reviewer). One stuck figure
//! must not cost the whole document its questions, so each redraw runs under a deadline and every
//! model call it makes checks that deadline first. When it has passed, the call fails with
//! [`TIME_LIMIT`] and the question keeps its cropped picture. The deadline is per thread and only
//! set while a figure redraw runs, so page reading is never affected.

#[cfg(not(target_arch = "wasm32"))]
use std::{cell::Cell, time::{Duration, Instant}};

/// The error a model call returns once its figure's time is up.
pub const TIME_LIMIT: &str = "The figure redraw reached its time limit; the cropped picture was kept.";

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
    static HIT: Cell<bool> = const { Cell::new(false) };
}

/// Seconds one figure redraw may take (`VERSHION_FIGURE_SECONDS`).
#[cfg(not(target_arch = "wasm32"))]
pub fn per_figure() -> Duration {
    Duration::from_secs(env_secs("VERSHION_FIGURE_SECONDS", 480))
}

/// Seconds all figure redraws of one page may take together (`VERSHION_FIGURE_PAGE_SECONDS`).
/// Figures not started by then keep their crops.
#[cfg(not(target_arch = "wasm32"))]
pub fn per_page() -> Duration {
    Duration::from_secs(env_secs("VERSHION_FIGURE_PAGE_SECONDS", 780))
}

/// Figure redraws of one page that run at the same time (`VERSHION_FIGURE_PARALLEL`).
#[cfg(not(target_arch = "wasm32"))]
pub fn parallel() -> usize {
    crate::env_var("VERSHION_FIGURE_PARALLEL").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| *n > 0).unwrap_or(3)
}

#[cfg(not(target_arch = "wasm32"))]
fn env_secs(name: &str, default: u64) -> u64 {
    crate::env_var(name).ok().and_then(|v| v.trim().parse::<u64>().ok()).filter(|n| *n > 0).unwrap_or(default)
}

/// Runs `f` with a deadline on this thread; returns its result and whether the deadline stopped a call.
#[cfg(not(target_arch = "wasm32"))]
pub fn with_deadline<R>(deadline: Instant, f: impl FnOnce() -> R) -> (R, bool) {
    struct Reset(Option<Instant>);
    impl Drop for Reset {
        fn drop(&mut self) { DEADLINE.with(|d| d.set(self.0)); }
    }
    let _reset = Reset(DEADLINE.with(|d| d.replace(Some(deadline))));
    HIT.with(|h| h.set(false));
    let r = f();
    (r, HIT.with(|h| h.replace(false)))
}

/// Whether this thread is running a figure redraw (its deadline is set). Always false on wasm.
pub fn in_redraw() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return DEADLINE.with(|d| d.get()).is_some();
    #[cfg(target_arch = "wasm32")]
    false
}

/// Called before every model call: an error once this thread's figure deadline has passed.
pub fn check() -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    if DEADLINE.with(|d| d.get()).is_some_and(|d| Instant::now() >= d) {
        HIT.with(|h| h.set(true));
        return Err(TIME_LIMIT.to_string());
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn a_passed_deadline_fails_model_calls_only_inside_the_redraw() {
        assert!(check().is_ok());
        let past = Instant::now() - Duration::from_secs(1);
        let (r, hit) = with_deadline(past, check);
        assert_eq!(r.unwrap_err(), TIME_LIMIT);
        assert!(hit);
        assert!(check().is_ok(), "the deadline is cleared after the redraw");
        let (r, hit) = with_deadline(Instant::now() + Duration::from_secs(60), check);
        assert!(r.is_ok() && !hit);
        assert!(!in_redraw());
        assert!(with_deadline(Instant::now() + Duration::from_secs(60), in_redraw).0);
    }
}
