//! verSHion's figure generators with no UI: the registry, parameters, SVG renderers and the
//! fonts they measure labels with. The app (`vershion`) re-exports these modules under their old
//! paths (`vershion::figures`, `vershion::fonts`, `vershion::model::FigureSpec`), so nothing
//! that used them changes; a web page can link just this crate (a few MB, no egui).

/// Reads `VERSHION_*`, falling back to the pre-rename `QUESHION_*` for one release so
/// existing QA scripts keep working.
pub fn env_var(name: &str) -> Result<String, std::env::VarError> {
    std::env::var(name)
        .or_else(|first| std::env::var(name.replacen("VERSHION_", "QUESHION_", 1)).map_err(|_| first))
}

pub fn env_var_os(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name)
        .or_else(|| std::env::var_os(name.replacen("VERSHION_", "QUESHION_", 1)))
}

/// Tests only: whether the tests' time limits on a render are checked. The limits are set for optimised code, so they
/// are checked in the slow tier (`cargo test --profile figtest --lib --features slow-tests`); a plain debug
/// `cargo test --lib` skips them, because on a busy machine renders ran past them while giving the right answers.
#[cfg(test)]
pub(crate) const TIMED: bool = cfg!(feature = "slow-tests");

/// Tests only: the meter the time limits are checked on (`cpu::time`), which a busy machine cannot stretch.
#[cfg(test)]
pub(crate) mod cpu;
#[cfg(test)]
pub(crate) mod testclock;

pub mod figures;
pub mod fonts;
pub mod layout;
pub mod model;

/// Tests only: the app's `figure_agent::render_png` (a figure's id and parameter overrides to a flattened PNG), for the
/// tests that dump PNGs; the agent's own parameter vetting is not needed to draw them.
#[cfg(test)]
pub(crate) mod figure_agent {
    pub fn render_png(id: &str, over: &serde_json::Value) -> Result<(crate::model::FigureSpec, Vec<u8>), String> {
        let d = crate::figures::registry().into_iter().find(|d| d.id == id).ok_or_else(|| format!("no figure with id {id:?}"))?;
        let p = crate::figures::params_from_json(&d, over);
        let png = crate::figures::to_png(&d.svg(&p), 1.0).map_err(|e| format!("render failed: {e}"))?;
        Ok((crate::model::FigureSpec { id: d.id.to_string(), params: Default::default() }, png))
    }
}
