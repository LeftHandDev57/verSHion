//! Measurement flags for the cheap-model import. Each flag is read from a `CHEAPIMPORT_*`
//! environment variable (the test harness strips `VERSHION_*`), is on only for the exact value
//! "1", and when unset leaves behaviour and requests exactly as they were.

use serde_json::Value;

/// Parse scope, observation and judge replies more tolerantly (see [`tolerant_object`]) and
/// print a one-line marker with the raw reply when one still fails to parse.
pub const TOLERANT_JSON: &str = "CHEAPIMPORT_TOLERANT_JSON";
/// Fewer and shorter figure-agent attempts (see `figure_agent::AgentBudget`).
pub const FEW_TRIES: &str = "CHEAPIMPORT_FEW_TRIES";
/// Choose likely figure generators in code from the source observation's description and hand
/// the agent their schemas in its first turn (see `figure_agent::cheap_figure`).
pub const TYPE_IN_CODE: &str = "CHEAPIMPORT_TYPE_IN_CODE";
/// Check the observation's printed labels against the figure's own text in code before the
/// judge, and treat a caption that repeats a question line as question text on every side
/// (see `figure_agent::cheap_figure`).
pub const LABEL_CHECK: &str = "CHEAPIMPORT_LABEL_CHECK";
/// Stricter, more informative figure-tool replies: refuse out-of-range or unknown parameter
/// values and repeats of a spec the reviewer rejected, and describe what each render shows
/// (see `figure_agent::strict_tools`).
pub const STRICT_TOOLS: &str = "CHEAPIMPORT_STRICT_TOOLS";
/// A one-line rule for order-, position-, edge- and mode-dependent parameters, and a small
/// example, in every generator schema the figure agent sees (see `figure_agent::field_docs`).
pub const FIELD_DOCS: &str = "CHEAPIMPORT_FIELD_DOCS";
/// Ask the observation step for an optional structured block (generator family, axes, ordered
/// values, instrument readings) and hand the figure agent a starting spec mapped from it in code
/// (see `figure_agent::prefill`).
pub const PREFILL: &str = "CHEAPIMPORT_PREFILL";
/// A forgiving geometry-diagram front end: inline coordinates, defaults, rectangles and polygons,
/// and every problem reported at once (see `figures::geometry_diagram::friendly`).
pub const GEO_FRIENDLY: &str = "CHEAPIMPORT_GEO_FRIENDLY";

/// Check every figure-agent candidate in code for ink cut off at the canvas edge (see
/// `crate::figures::clip`): refit it automatically where only the canvas changes, else give the
/// agent a repair turn naming each cut item and edge, and never pass a cut candidate to the
/// judge. Also lets the free-body diagram widen its canvas for labels that run past it (see
/// `figure_agent::clip_check`).
pub const CLIP_CHECK: &str = "CHEAPIMPORT_CLIP_CHECK";

/// After a page's first redraw pass, redraw each figure that failed (reviewer mismatch, decline,
/// error, cut ink with no turn left; not one stopped by the page time limit) once more from
/// scratch, with a fresh source reading and a fresh agent conversation, inside the same figure
/// and page deadlines (see `crate::ai::redraw_figures`).
pub const RETRY_FAILED: &str = "CHEAPIMPORT_RETRY_FAILED";

/// On-demand redraw measurement: no model judge. The figure agent's first finished figure is the
/// result (an attempt that makes no figure still gets the usual further tries); the person who asked
/// for the redraw judges it. Off: the judge and its retries run as before.
pub const NO_JUDGE: &str = "CHEAPIMPORT_NO_JUDGE";

/// Import converts text and crops figures only: no figure is redrawn or fitted (the teacher makes figures editable
/// later, by hand in the Figures tab or with the AI). Crops stay as the question pictures.
pub const NO_REDRAW: &str = "CHEAPIMPORT_NO_REDRAW";

/// Characters of a failed reply kept in the diagnostic marker.
pub const RAW_EXCERPT_CHARS: usize = 2000;

/// True only when the variable is set to exactly "1".
pub fn cheap_flag(name: &str) -> bool {
    std::env::var(name).as_deref() == Ok("1")
}

/// The reply with one surrounding Markdown code fence (```json ... ``` or ``` ... ```) removed.
/// Text without a fence is returned trimmed.
fn strip_fence(text: &str) -> &str {
    let t = text.trim();
    let Some(open) = t.find("```") else { return t };
    let after = &t[open + 3..];
    // Skip an info string such as `json` up to the end of the fence line.
    let body = match after.find('\n') {
        Some(nl) if after[..nl].trim().chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') => &after[nl + 1..],
        _ => after,
    };
    match body.rfind("```") {
        Some(close) => body[..close].trim(),
        None => body.trim(),
    }
}

/// The end (exclusive byte index) of the balanced `{...}` starting at `start`, matching braces
/// outside JSON strings only.
fn balanced_end(text: &str, start: usize) -> Option<usize> {
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    for (i, c) in text[start..].char_indices() {
        if in_str {
            if esc { esc = false } else if c == '\\' { esc = true } else if c == '"' { in_str = false }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(start + i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// A JSON object read tolerantly from a model reply: the whole reply, else the reply with a
/// Markdown code fence stripped, else the first balanced top-level `{...}` (string-aware) that
/// parses as an object. `None` when no object can be found.
pub fn tolerant_object(text: &str) -> Option<Value> {
    let object = |s: &str| serde_json::from_str::<Value>(s).ok().filter(Value::is_object);
    if let Some(v) = object(text) {
        return Some(v);
    }
    let body = strip_fence(text);
    if let Some(v) = object(body) {
        return Some(v);
    }
    for (start, _) in body.match_indices('{') {
        if let Some(end) = balanced_end(body, start) {
            if let Some(v) = object(&body[start..end]) {
                return Some(v);
            }
        }
    }
    None
}

/// At most `n` characters of `text`.
pub fn excerpt(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// The one-line JSON marker printed when a reply still fails to parse with [`TOLERANT_JSON`] on.
pub fn parse_failure_marker(step: &str, error: &str, raw: &str) -> String {
    serde_json::json!({"cheapimport_parse_failure":{"step":step,"error":error,"raw_chars":raw.chars().count(),"raw":excerpt(raw, RAW_EXCERPT_CHARS)}}).to_string()
}

/// Print [`parse_failure_marker`] to stderr, so a failing reply shows in the import log.
pub fn report_parse_failure(step: &str, error: &str, raw: &str) {
    eprintln!("{}", parse_failure_marker(step, error, raw));
}

#[cfg(test)]
mod tests {

    /// Each constant carries its own doc comment (review: one sat between another's comment and its constant).
    #[test]
    fn each_flag_constant_sits_under_its_own_doc_comment() {
        let src = include_str!("cheap.rs");
        let above = |name: &str| {
            let at = src.find(&format!("pub const {name}:")).unwrap();
            src[..at].trim_end().lines().last().unwrap_or("").to_string()
        };
        assert_eq!(above("RAW_EXCERPT_CHARS"), "/// Characters of a failed reply kept in the diagnostic marker.");
        assert!(above("NO_REDRAW").starts_with("/// later, by hand in the Figures tab"), "{}", above("NO_REDRAW"));
    }
    use super::*;
    use serde_json::json;

    #[test]
    fn flag_is_on_only_for_exactly_one() {
        // A name no other test touches, so parallel tests cannot race on it.
        let name = "CHEAPIMPORT_TEST_ONLY_FLAG_HELPER";
        unsafe { std::env::remove_var(name) };
        assert!(!cheap_flag(name));
        for off in ["0", "true", "yes", " 1", ""] {
            unsafe { std::env::set_var(name, off) };
            assert!(!cheap_flag(name), "{off:?}");
        }
        unsafe { std::env::set_var(name, "1") };
        assert!(cheap_flag(name));
        unsafe { std::env::remove_var(name) };
    }

    #[test]
    fn tolerant_object_reads_fences_prose_and_braces_in_strings() {
        let want = json!({"matches":false,"problems":["label {A} is missing }"]});
        let plain = want.to_string();
        assert_eq!(tolerant_object(&plain), Some(want.clone()));
        assert_eq!(tolerant_object(&format!("```json\n{plain}\n```")), Some(want.clone()));
        assert_eq!(tolerant_object(&format!("```\n{plain}\n```\n")), Some(want.clone()));
        assert_eq!(tolerant_object(&format!("Here is my verdict:\n{plain}\nHope that helps.")), Some(want.clone()));
        assert_eq!(tolerant_object(&format!("Sure!\n```json\n{plain}\n```\nDone.")), Some(want.clone()));
        // Prose with a stray brace before the object: the first candidate does not parse, the next does.
        assert_eq!(tolerant_object(&format!("Compare {{the two images}} first. {plain}")), Some(want.clone()));
        // A second object after the first is ignored.
        assert_eq!(tolerant_object(&format!("{plain} {{\"other\":1}}")), Some(want.clone()));
        let nested = json!({"figures":[{"key":"figure0","note":"a \"quoted\" {brace} and \\ slash","box":[1,2,3,4]}]});
        assert_eq!(tolerant_object(&format!("Result: {nested} end")), Some(nested));
        assert_eq!(tolerant_object("no json here"), None);
        assert_eq!(tolerant_object("{\"cut\": \"off"), None);
        assert_eq!(tolerant_object("[1,2,3]"), None, "only objects");
    }

    #[test]
    fn the_failure_marker_is_one_json_line_with_a_bounded_excerpt() {
        let raw = format!("line one\n{}", "x".repeat(5000));
        let marker = parse_failure_marker("scope", "bad", &raw);
        assert!(!marker.contains('\n'));
        let v: Value = serde_json::from_str(&marker).unwrap();
        let entry = &v["cheapimport_parse_failure"];
        assert_eq!(entry["step"], "scope");
        assert_eq!(entry["raw_chars"], raw.chars().count());
        assert_eq!(entry["raw"].as_str().unwrap().chars().count(), RAW_EXCERPT_CHARS);
    }
}
