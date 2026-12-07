//! `CHEAPIMPORT_CLIP_CHECK=1`: no candidate with ink cut off at the canvas edge reaches the judge.
//!
//! Every render the agent makes (an explicit render, the automatic preview of a final, a final)
//! is checked in code with [`crate::figures::clip::find`]. A cut render is then:
//! - refit automatically when the generator has a canvas it can enlarge without changing any
//!   value, scale or label ([`refit`]; geometry-diagram, whose canvas is `width` x `height` and
//!   whose only absolute coordinates are its nodes and free `labels[].at` points). The refit is
//!   kept only when the new render is free of cuts and draws exactly the old ink moved by the
//!   margin added on the left and top ([`crate::figures::clip::translated_only`]); otherwise
//! - reported: a render reply lists every cut item and edge, and a final gets a repair turn
//!   naming them instead of being accepted. With no turn left the attempt fails (the crop is
//!   kept, and the retry loop's next attempt is told why), as does a turn-limit fallback that is
//!   cut.
//!
//! With the flag off nothing here runs: [`Rendered::clip`] and [`Rendered::refit`] stay `None`.

use serde_json::{Value as Json, json};

use super::{Rendered, build_params_context, find, render_context};
use crate::figures::clip::{self, Report};

/// Largest canvas side geometry-diagram accepts (see its `width`/`height` params).
const GEOMETRY_MAX_SIDE: f64 = 1600.0;
/// Gap left between the ink and the canvas edge by a refit, in px.
const REFIT_GAP: f64 = 4.0;

/// `r` (a render of generator `id` from the agent's params `over`) after the canvas check: as
/// it is when nothing is cut; refit when that is possible; else carrying its [`Report`].
pub(super) fn check(id: &str, over: &Json, has_reference: bool, mut r: Rendered) -> Rendered {
    let Some(report) = clip::find(&r.svg).filter(Report::is_clipped) else { return r };
    if let Some(fit) = refit(id, over, has_reference, &r, &report) {
        return fit;
    }
    r.clip = Some(report);
    r
}

/// Margins (left, right, top, bottom) in whole px that bring every cut inside, with a gap.
fn margins(report: &Report) -> [f64; 4] {
    report.overflow().map(|d| if d > 0.0 { (d as f64).ceil() + REFIT_GAP } else { 0.0 })
}

/// The automatic canvas refit, for generators whose canvas can grow without changing what is
/// drawn. `None` when the generator has none, the canvas would exceed its range, or the new
/// render is still cut or differs from the old one by more than the move.
pub(super) fn refit(id: &str, over: &Json, has_reference: bool, r: &Rendered, report: &Report) -> Option<Rendered> {
    if id != "geometry-diagram" { return None; }
    let d = find(id)?;
    let (p, _) = build_params_context(d, over, has_reference);
    let [ml, mr, mt, mb] = margins(report);
    let (w, h) = (p.f("width") + ml + mr, p.f("height") + mt + mb);
    if w > GEOMETRY_MAX_SIDE || h > GEOMETRY_MAX_SIDE { return None; }
    let mut diagram: Json = serde_json::from_str(p.s("diagram")).ok()?;
    if ml > 0.0 || mt > 0.0 {
        let shift = |pt: &mut Json| {
            if let Some([x, y]) = pt.as_array_mut().map(Vec::as_mut_slice) {
                if let (Some(a), Some(b)) = (x.as_f64(), y.as_f64()) { *x = json!(a + ml); *y = json!(b + mt); }
            }
        };
        if let Some(nodes) = diagram.get_mut("nodes").and_then(Json::as_object_mut) {
            nodes.values_mut().for_each(shift);
        }
        if let Some(labels) = diagram.get_mut("labels").and_then(Json::as_array_mut) {
            labels.iter_mut().filter_map(|l| l.get_mut("at")).for_each(shift);
        }
    }
    let mut params = over.as_object().cloned().unwrap_or_default();
    params.insert("width".into(), json!(w));
    params.insert("height".into(), json!(h));
    params.insert("diagram".into(), diagram);
    let params = Json::Object(params);
    let mut fit = render_context(id, &params, has_reference).ok()?;
    if clip::find(&fit.svg).is_none_or(|c| c.is_clipped()) { return None; }
    if !clip::translated_only(&r.svg, &fit.svg, ml as f32, mt as f32) { return None; }
    let moved = if ml > 0.0 || mt > 0.0 { format!(" and every node and free label point moved {ml:.0} px right and {mt:.0} px down") } else { String::new() };
    fit.refit = Some(format!(
        "Canvas refit in code: ink ran past the canvas edge:\n{}\nso the canvas was enlarged from {:.0} x {:.0} to {w:.0} x {h:.0}{moved}. Nothing else changed: the drawing is the same, only its margins grew. These width, height and diagram values are the figure now; use them in your final.",
        clip::describe(report), p.f("width"), p.f("height"),
    ));
    Some(fit)
}

/// The words a render reply gets about the canvas check: the refit made, or the cut ink that
/// keeps the figure from being finished. Empty when there is neither (always, with the flag off).
pub(super) fn reply_text(r: &Rendered) -> String {
    if let Some(refit) = &r.refit {
        return format!("\n{refit}");
    }
    match &r.clip {
        Some(report) => format!("\nCanvas check: this render cuts drawn ink off at the canvas edge, so it cannot be finished as it is:\n{}\n{}", clip::describe(report), FIX_HINT),
        None => String::new(),
    }
}

const FIX_HINT: &str = "Change the parameters so every item lies inside the canvas (a shorter or moved label, a smaller length or offset, another placement or layout option, or a larger canvas or margin when the generator has one), render to check, then finish. Never drop, shorten or change a printed value or label to make it fit.";

/// The repair turn for a final whose render is cut.
pub(super) fn repair_text(report: &Report, turns_left: usize) -> String {
    format!("Not finished: the final figure cuts drawn ink off at the canvas edge, and a cut figure cannot be accepted:\n{}\n{FIX_HINT}\n({turns_left} turns left)", clip::describe(report))
}

/// Why an attempt failed when its figure is still cut with no turn left.
pub(super) fn failure_text(report: &Report) -> String {
    format!("the figure cut drawn ink off at the canvas edge and no turn was left to fix it ({})", clip::describe(report).replace('\n', " "))
}
