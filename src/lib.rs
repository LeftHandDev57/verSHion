//! verSHion as a library: the whole app UI, host-agnostic.
//!
//! The desktop binary wraps [`App`] in an `eframe::App`; officecraft embeds it as a tab; the
//! web entry drives the same `new_from`/`logic`/`ui` methods. Native-only work (dialogs,
//! filesystem, HTTP, headless hooks) lives behind [`platform`] and [`store`] backends.

pub use vershion_figures::{env_var, env_var_os};

/// Tests only: whether the tests' time limits on a render are checked. The limits are set for optimised code, so they
/// are checked in the slow tier (`cargo test --profile figtest --lib --features slow-tests`); a plain debug
/// `cargo test --lib` skips them, because on a busy machine renders ran past them while giving the right answers.
#[cfg(test)]
pub(crate) const TIMED: bool = cfg!(feature = "slow-tests");

/// Tests only: the meter the time limits are checked on (`cpu::time`), which a busy machine cannot stretch.
#[cfg(test)]
pub(crate) mod cpu;

pub mod ai;
pub mod alphanote;
pub mod app;
pub mod bankexport;
pub mod bankops;
pub mod bankui;
pub mod cropadjust;
pub mod airedraw;
pub mod ditto;
pub mod examui;
pub mod equation;
pub mod equation_text;
pub mod export;
pub mod figfit;
pub mod figure_agent;
pub mod figure_eval;
pub use vershion_figures::figures;
pub mod figuresui;
pub mod handicons;
pub use vershion_figures::fonts;
pub mod gradecore;
pub mod gradework;
pub mod gradeui;
#[cfg(target_arch = "wasm32")]
pub mod helpweb;
pub mod formats;
pub mod answer_check;
pub mod import_eval;
pub mod importui;
pub mod kit;
pub mod pageshell;
pub mod layout;
pub mod model;
pub mod mom;
pub mod momui;
pub mod platform;
pub mod qcheck;
pub mod parked;
pub mod qedit;
pub mod richtext;
pub mod screens;
#[cfg(not(target_arch = "wasm32"))]
pub mod science_molecule;
pub mod share;
pub mod store;
pub mod support;
pub mod theme;
pub mod time;
pub mod tidy;
pub mod wysiwyg;
#[cfg(test)]
pub(crate) mod testclock;

pub use app::{App, Screen, Settings};
