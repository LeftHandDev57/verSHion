//! `CHEAPIMPORT_GEO_FRIENDLY=1`: a forgiving front end for the geometry-diagram JSON.
//!
//! [`normalize`] rewrites a diagram the strict parser refuses into the strict canonical form,
//! and [`check`] lists every problem the canonical form still has, each with its path. Nothing
//! here changes the strict parser or the renderer: a saved spec holds only canonical JSON and
//! renders the same with or without the flag, and a diagram that already parses is never touched
//! (the caller checks that first).
//!
//! Accepted forms:
//! - A point wherever a node name is expected (and as a `nodes` value): `[x, y]`, `"x,y"`,
//!   `"[x, y]"`, `"(x, y)"` or `{"x": .., "y": ..}`. Identical inline points share one generated
//!   node; an inline point is never merged into a named node, and near-equal points stay apart.
//!   `nodes` may also be a list of `{"name"|"id": .., "x": .., "y": ..}`.
//! - Defaults: a `null` field counts as left out; a width, size, label_size or radius of 0 uses
//!   the default; colours may be `#rgb` or a plain name; `fill: true` is light gray and
//!   `fill: false | "none" | ""` is no fill; enum words are read case-insensitively.
//! - Labels and point markers may use `at: [x, y]` (or `x`, `y` fields) instead of a node.
//! - `rectangles` and `polygons` (closed, optionally filled) expand into closed polyline `paths`,
//!   drawn by the existing path code.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::{Angle, Diagram, Dimension, DrawingPath, Ellipse, Label, Params, PointMarker, Scale, Segment, ThroughLine};

/// The schema addition the agent sees for geometry-diagram with the flag on.
pub const DOC: &str = "\nFriendly input (accepted here; what is saved is the plain form above): wherever a node name is expected you may give the point inline as [x, y], \"x,y\" or {\"x\": x, \"y\": y}, and nodes values may be written the same ways; identical inline points become one shared node. A null field counts as left out, and a width, size, label_size or radius of 0 uses its default (line width 1.5, label size 18, point radius 3, angle radius 18). Colours may be #rrggbb, #rgb or a plain name (black, white, gray, light gray, red, green, blue, orange, purple, brown, yellow, pink); fill: true means light gray #d9d9d9. labels and points may use at: [x, y] instead of node. Extra primitives: rectangles: [{x: left, y: top, w: width, h: height (or from: [x, y], to: [x, y] opposite corners), fill: '#rrggbb' (optional), color, width (stroke), style}] draws a closed rectangle; polygons: [{points: [[x, y], [x, y], [x, y], ...] (or node names), fill (optional), color, width, style}] draws a closed polygon or filled region; points: [{at: [x, y], radius: 3, color}] draws a dot (point marker). Every problem in a diagram is reported at once, each with its path, so fix them all in one render.\n";

/// The item lists of a diagram, the friendly primitives, and the most problems reported at once.
const KINDS: [&str; 9] = ["segments", "lines", "angles", "labels", "dimensions", "points", "paths", "ellipses", "scales"];
const SUGAR: [&str; 2] = ["rectangles", "polygons"];
pub const MAX_REPORTED: usize = 20;

/// Fields of each kind that name a node.
fn node_fields(kind: &str) -> &'static [&'static str] {
    match kind {
        "segments" | "dimensions" | "scales" => &["from", "to"],
        "lines" => &["through", "toward"],
        "angles" => &["vertex", "from", "to"],
        "points" | "labels" => &["node"],
        "ellipses" => &["center"],
        _ => &[],
    }
}

fn brief(v: &Value, n: usize) -> String {
    let t = v.to_string();
    if t.chars().count() <= n { t } else { format!("{}...", t.chars().take(n).collect::<String>()) }
}

/// A point written in one of the accepted forms.
pub fn coord(v: &Value) -> Option<[f64; 2]> {
    let num = |v: &Value| match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    let p = match v {
        Value::Array(a) if a.len() == 2 => [num(&a[0])?, num(&a[1])?],
        Value::Object(o) if o.len() == 2 => [num(o.get("x")?)?, num(o.get("y")?)?],
        Value::String(s) => {
            let t = s.trim().trim_start_matches(['[', '(']).trim_end_matches([']', ')']);
            let (a, b) = t.split_once(',')?;
            [a.trim().parse().ok()?, b.trim().parse().ok()?]
        }
        _ => return None,
    };
    p.iter().all(|v| v.is_finite()).then_some(p)
}

fn fmt(v: f64) -> String {
    let t = format!("{v}");
    t.strip_suffix(".0").map(str::to_string).unwrap_or(t)
}

const COLORS: &[(&str, &str)] = &[
    ("black", "#000000"), ("white", "#ffffff"), ("gray", "#808080"), ("grey", "#808080"),
    ("light gray", "#d3d3d3"), ("light grey", "#d3d3d3"), ("lightgray", "#d3d3d3"), ("lightgrey", "#d3d3d3"),
    ("dark gray", "#404040"), ("dark grey", "#404040"), ("red", "#ff0000"), ("green", "#008000"),
    ("blue", "#0000ff"), ("orange", "#ffa500"), ("purple", "#800080"), ("brown", "#a52a2a"),
    ("yellow", "#ffff00"), ("pink", "#ffc0cb"),
];
/// The light gray a bare `fill: true` paints.
pub const DEFAULT_FILL: &str = "#d9d9d9";

fn color(v: &Value) -> Option<Value> {
    let s = v.as_str()?.trim();
    let lower = s.to_ascii_lowercase();
    if let Some((_, hex)) = COLORS.iter().find(|(n, _)| *n == lower) { return Some(json!(hex)); }
    if s.len() == 4 && s.starts_with('#') && s[1..].bytes().all(|c| c.is_ascii_hexdigit()) {
        let b = s.as_bytes();
        return Some(json!(format!("#{0}{0}{1}{1}{2}{2}", b[1] as char, b[2] as char, b[3] as char)));
    }
    None
}

/// Generated names for inline points: one per distinct exact coordinate pair.
struct Inline<'a> {
    nodes: &'a mut Map<String, Value>,
    named: BTreeMap<String, String>,
}
impl Inline<'_> {
    fn name(&mut self, p: [f64; 2]) -> String {
        let key = format!("({},{})", fmt(p[0]), fmt(p[1]));
        if let Some(n) = self.named.get(&key) { return n.clone(); }
        let mut name = key.clone();
        while self.nodes.contains_key(&name) { name.push('\''); }
        self.nodes.insert(name.clone(), json!(p));
        self.named.insert(key, name.clone());
        name
    }
    /// A node reference: a known name or port stays; an inline point becomes its generated node.
    fn reference(&mut self, v: &Value) -> Value {
        if let Value::String(s) = v {
            if self.nodes.contains_key(s) || s.contains(':') { return v.clone(); }
        }
        match coord(v) {
            Some(p) => json!(self.name(p)),
            None => v.clone(),
        }
    }
}

/// Defaults and spellings every item shares.
fn tidy_item(o: &mut Map<String, Value>) {
    o.retain(|_, v| !v.is_null());
    for k in ["width", "size", "label_size", "radius"] {
        if o.get(k).and_then(Value::as_f64) == Some(0.0) { o.remove(k); }
    }
    let keys: Vec<String> = o.keys().cloned().collect();
    for k in keys {
        if k == "fill" {
            match o.get(&k) {
                Some(Value::Bool(true)) => { o.insert(k, json!(DEFAULT_FILL)); }
                Some(Value::Bool(false)) => { o.remove(&k); }
                Some(Value::String(s)) if s.trim().is_empty() || s.trim().eq_ignore_ascii_case("none") => { o.remove(&k); }
                Some(v) => if let Some(c) = color(v) { o.insert(k, c); },
                None => {}
            }
        } else if k.ends_with("color") {
            if let Some(c) = o.get(&k).and_then(color) { o.insert(k, c); }
        } else if ["arrows", "style", "kind", "ends", "side", "labels", "fill_toward", "meniscus"].contains(&k.as_str()) {
            if let Some(s) = o.get(&k).and_then(Value::as_str) {
                let s = s.trim().to_ascii_lowercase().replace([' ', '-'], "_");
                o.insert(k, json!(s));
            }
        }
    }
}

/// The diagram rewritten into the strict form, plus the problems with friendly primitives that
/// could not be expanded (each with its path). Items are otherwise passed through for [`check`].
pub fn normalize(v: &Value) -> (Value, Vec<String>) {
    let Some(obj) = v.as_object() else { return (v.clone(), Vec::new()) };
    let mut errors = Vec::new();
    let mut out = obj.clone();
    let mut nodes = match obj.get("nodes") {
        Some(Value::Object(m)) => m.iter().map(|(k, val)| (k.clone(), coord(val).map(|c| json!(c)).unwrap_or_else(|| val.clone()))).collect(),
        Some(Value::Array(a)) => {
            let mut m = Map::new();
            for (i, item) in a.iter().enumerate() {
                let name = item.get("name").or_else(|| item.get("id")).and_then(Value::as_str);
                let at = item.get("at").and_then(coord).or_else(|| item.as_object().and_then(|o| coord(&json!({"x": o.get("x")?, "y": o.get("y")?}))));
                match (name, at) {
                    (Some(n), Some(p)) => { m.insert(n.to_string(), json!(p)); }
                    _ => errors.push(format!("diagram.nodes[{i}]: a node in a list needs a name and x, y (sent {}); or write nodes as {{\"A\": [x, y]}}", brief(item, 120))),
                }
            }
            m
        }
        _ => Map::new(),
    };
    let had_nodes = obj.contains_key("nodes");
    let mut inline = Inline { nodes: &mut nodes, named: BTreeMap::new() };
    for kind in KINDS {
        let Some(Value::Array(items)) = out.get_mut(kind) else { continue };
        for item in items.iter_mut() {
            let Some(o) = item.as_object_mut() else { continue };
            tidy_item(o);
            if kind == "labels" || kind == "points" {
                // `at` or x, y instead of a node.
                if !o.contains_key("node") && !o.contains_key("at") {
                    if let (Some(x), Some(y)) = (o.get("x").cloned(), o.get("y").cloned()) {
                        if let Some(p) = coord(&json!({"x": x, "y": y})) { o.remove("x"); o.remove("y"); o.insert("at".into(), json!(p)); }
                    }
                }
                if let Some(p) = o.get("at").and_then(coord) {
                    o.insert("at".into(), json!(p));
                    if kind == "points" && !o.contains_key("node") { o.remove("at"); o.insert("node".into(), json!(inline.name(p))); }
                }
                if kind == "labels" {
                    if let Some(p) = o.get("node").filter(|n| !n.is_string() || !inline.nodes.contains_key(n.as_str().unwrap_or(""))).and_then(coord) {
                        o.remove("node");
                        o.insert("at".into(), json!(p));
                    }
                    if let Some(p) = o.get("offset").and_then(coord) { o.insert("offset".into(), json!(p)); }
                }
            }
            for f in node_fields(kind) {
                if kind == "labels" { break; }
                if let Some(v) = o.get(*f).cloned() { o.insert(f.to_string(), inline.reference(&v)); }
            }
            if kind == "paths" {
                if let Some(Value::Array(ns)) = o.get("nodes").cloned() {
                    o.insert("nodes".into(), Value::Array(ns.iter().map(|n| inline.reference(n)).collect()));
                }
            }
        }
    }
    // Friendly primitives, expanded into closed polyline paths.
    let mut extra_paths = Vec::new();
    for kind in SUGAR {
        let Some(list) = out.remove(kind) else { continue };
        let Some(items) = list.as_array() else {
            errors.push(format!("diagram.{kind}: expected a list of {kind}"));
            continue;
        };
        for (i, item) in items.iter().enumerate() {
            let path = format!("diagram.{kind}[{i}]");
            let Some(o) = item.as_object() else { errors.push(format!("{path}: expected an object, got {}", brief(item, 80))); continue };
            let mut o = o.clone();
            tidy_item(&mut o);
            let allowed: &[&str] = if kind == "rectangles" { &["x", "y", "w", "h", "height", "from", "to", "fill", "color", "width", "style"] } else { &["points", "nodes", "fill", "color", "width", "style"] };
            let unknown: Vec<&String> = o.keys().filter(|k| !allowed.contains(&k.as_str())).collect();
            if !unknown.is_empty() {
                errors.push(format!("{path}: unknown field(s) {}; allowed: {}", unknown.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", "), allowed.join(", ")));
                continue;
            }
            let point = |v: &Value, nodes: &Map<String, Value>| -> Option<[f64; 2]> {
                v.as_str().and_then(|s| nodes.get(s)).and_then(coord).or_else(|| coord(v))
            };
            let corners: Vec<Value> = if kind == "rectangles" {
                // A rectangle's size is w, h; `width` with `height` (and no w) is read as its size.
                let size_w = if o.contains_key("height") && !o.contains_key("w") { o.remove("width") } else { o.get("w").cloned() };
                let size_h = o.get("h").cloned().or_else(|| o.get("height").cloned());
                let num = |v: Option<&Value>| v.and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())));
                let rect = match (o.get("from"), o.get("to")) {
                    (Some(a), Some(b)) => point(a, inline.nodes).zip(point(b, inline.nodes)).map(|(a, b)| (a[0].min(b[0]), a[1].min(b[1]), (a[0] - b[0]).abs(), (a[1] - b[1]).abs())),
                    _ => match (num(o.get("x")), num(o.get("y")), num(size_w.as_ref()), num(size_h.as_ref())) {
                        (Some(x), Some(y), Some(w), Some(h)) => Some((x.min(x + w), y.min(y + h), w.abs(), h.abs())),
                        _ => None,
                    },
                };
                let Some((x, y, w, h)) = rect.filter(|r| r.2 > 0.0 && r.3 > 0.0) else {
                    errors.push(format!("{path}: a rectangle needs x, y, w, h (left, top, width, height; width and height above 0) or from and to opposite corners as [x, y] (sent {})", brief(item, 160)));
                    continue;
                };
                for k in ["x", "y", "w", "h", "height", "from", "to"] { o.remove(k); }
                [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].iter().map(|p| json!(inline.name(*p))).collect()
            } else {
                let pts = o.remove("points").or_else(|| o.remove("nodes"));
                let refs: Option<Vec<Value>> = pts.as_ref().and_then(Value::as_array).map(|a| a.iter().map(|v| inline.reference(v)).collect());
                match refs.filter(|r| r.len() >= 3) {
                    Some(r) => r,
                    None => { errors.push(format!("{path}: a polygon needs points: a list of at least three [x, y] points or node names (sent {})", brief(item, 160))); continue; }
                }
            };
            let mut closed = corners.clone();
            closed.push(corners[0].clone());
            o.insert("nodes".into(), Value::Array(closed));
            o.insert("kind".into(), json!("polyline"));
            extra_paths.push(Value::Object(o));
        }
    }
    if !extra_paths.is_empty() {
        match out.entry("paths").or_insert_with(|| json!([])) {
            Value::Array(a) => a.extend(extra_paths),
            _ => errors.push("diagram.paths: expected a list of paths".into()),
        }
    }
    if had_nodes || !nodes.is_empty() { out.insert("nodes".into(), Value::Object(nodes)); }
    (Value::Object(out), errors)
}

/// The problems of one item that the typed reader finds, one per field, by reading the item's
/// fields one at a time beside dummy required fields.
fn field_errors<T: DeserializeOwned>(path: &str, item: &Value, required: Value) -> Vec<String> {
    let Some(obj) = item.as_object() else { return vec![format!("{path}: expected an object, got {}", brief(item, 80))] };
    let Err(whole) = serde_json::from_value::<T>(item.clone()) else { return Vec::new() };
    let required = required.as_object().cloned().unwrap_or_default();
    let mut out: Vec<String> = required.keys().filter(|k| !obj.contains_key(*k)).map(|k| format!("{path}: missing field `{k}`")).collect();
    for (k, v) in obj {
        let mut probe = required.clone();
        probe.insert(k.clone(), v.clone());
        if let Err(e) = serde_json::from_value::<T>(Value::Object(probe)) {
            out.push(format!("{path}.{k}: {e} (sent {})", brief(v, 80)));
        }
    }
    if out.is_empty() { out.push(format!("{path}: {whole}")); }
    out
}

fn typed_errors(kind: &str, path: &str, item: &Value) -> Vec<String> {
    match kind {
        "segments" => field_errors::<Segment>(path, item, json!({"from":"A","to":"B"})),
        "lines" => field_errors::<ThroughLine>(path, item, json!({"id":"l","through":"A","toward":"B"})),
        "angles" => field_errors::<Angle>(path, item, json!({"vertex":"A","from":"B","to":"C"})),
        "labels" => field_errors::<Label>(path, item, json!({"text":"t"})),
        "dimensions" => field_errors::<Dimension>(path, item, json!({"from":"A","to":"B","label":"x"})),
        "points" => field_errors::<PointMarker>(path, item, json!({"node":"A"})),
        "paths" => field_errors::<DrawingPath>(path, item, json!({"nodes":["A","B"]})),
        "ellipses" => field_errors::<Ellipse>(path, item, json!({"center":"A","rx":1,"ry":1})),
        "scales" => field_errors::<Scale>(path, item, json!({"from":"A","to":"B","start":0,"end":1,"minor":1,"major":1})),
        _ => Vec::new(),
    }
}

/// Every problem of the canonical diagram in `p`, each with its path and what is expected; empty
/// when the strict parser accepts it. Items are checked one by one with the strict rules
/// (`Diagram::validate`), lines, ellipses and scales first so other items can use their ports.
pub fn check(p: &Params) -> Vec<String> {
    let text = p.s("diagram");
    if text.len() > 100_000 { return vec!["diagram: Diagram JSON exceeds 100000 bytes".into()]; }
    let v: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return vec![format!("diagram: not valid JSON ({e}); JSON needs double quotes")],
    };
    let Some(obj) = v.as_object() else { return vec![format!("diagram: expected a JSON object such as {{\"nodes\": {{\"A\": [x, y]}}, \"segments\": [...]}}, got {}", brief(&v, 80))] };
    let mut errs = Vec::new();
    for k in obj.keys() {
        if k != "nodes" && !KINDS.contains(&k.as_str()) {
            errs.push(format!("diagram.{k}: unknown field; allowed: nodes, {}, and the friendly rectangles and polygons", KINDS.join(", ")));
        }
    }
    // Nodes: each an [x, y] pair of finite canvas coordinates.
    let mut nodes = Map::new();
    match obj.get("nodes") {
        None => {}
        Some(Value::Object(m)) => for (k, val) in m {
            match serde_json::from_value::<[f64; 2]>(val.clone()) {
                Ok(pt) if super::finite(pt) => { nodes.insert(k.clone(), val.clone()); }
                _ => errs.push(format!("diagram.nodes.{k}: expected [x, y], two finite canvas coordinates within ±10000 (sent {})", brief(val, 80))),
            }
        },
        Some(other) => errs.push(format!("diagram.nodes: expected an object of name: [x, y] (sent {})", brief(other, 80))),
    }
    let list = |k: &str| -> Vec<Value> { obj.get(k).and_then(Value::as_array).cloned().unwrap_or_default() };
    for k in KINDS {
        if obj.get(k).is_some_and(|v| !v.is_array()) { errs.push(format!("diagram.{k}: expected a list")); }
    }
    let total: usize = KINDS.iter().map(|k| list(k).len()).sum();
    if nodes.len() > 200 || total > 500 { errs.push("diagram: Diagram exceeds 200 nodes or 500 drawing items".into()); }
    let known = || -> String {
        let names: Vec<&String> = nodes.keys().take(30).collect();
        if names.is_empty() { "no nodes are declared".into() } else { format!("known nodes: {}", names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", ")) }
    };
    let semantic = |e: String, path: &str, item: &Value| -> String {
        if e.starts_with("Unknown node") || e.contains("needs literal base node") {
            format!("{path}: {e}; {}; or give the point inline as [x, y]", known())
        } else {
            format!("{path}: {e} (sent {})", brief(item, 200))
        }
    };
    let diagram = |extra: Vec<(&str, Value)>| -> Result<Diagram, String> {
        let mut o = Map::new();
        o.insert("nodes".into(), Value::Object(nodes.clone()));
        for (k, v) in extra {
            match o.entry(k).or_insert_with(|| json!([])) { Value::Array(a) => a.push(v), _ => {} }
        }
        serde_json::from_value::<Diagram>(Value::Object(o)).map_err(|e| e.to_string())
    };
    // Lines, ellipses and scales first: their ports may be used by every other item.
    let mut constructive: Vec<(&str, Value)> = Vec::new();
    for kind in ["lines", "ellipses", "scales"] {
        for (i, item) in list(kind).into_iter().enumerate() {
            let path = format!("diagram.{kind}[{i}]");
            let typed = typed_errors(kind, &path, &item);
            if !typed.is_empty() { errs.extend(typed); continue; }
            match diagram(vec![(kind, item.clone())]).and_then(|g| g.validate()) {
                Ok(()) => constructive.push((kind, item)),
                Err(e) => errs.push(semantic(e, &path, &item)),
            }
        }
    }
    if let Err(e) = diagram(constructive.clone()).and_then(|g| g.validate()) { errs.push(format!("diagram: {e}")); }
    let mut good = constructive.clone();
    let mut good_angles: Vec<usize> = Vec::new();
    for kind in ["segments", "angles", "labels", "dimensions", "points", "paths"] {
        for (i, item) in list(kind).into_iter().enumerate() {
            let path = format!("diagram.{kind}[{i}]");
            let typed = typed_errors(kind, &path, &item);
            if !typed.is_empty() { errs.extend(typed); continue; }
            let mut with = constructive.clone();
            with.push((kind, item.clone()));
            match diagram(with).and_then(|g| g.validate()) {
                Ok(()) => {
                    if kind == "angles" { good_angles.push(i); }
                    good.push((kind, item));
                }
                Err(e) => errs.push(semantic(e, &path, &item)),
            }
        }
    }
    // Angle labels must fit their sectors clear of every edge. Checked among the items that are
    // themselves valid, so these are reported with the other problems: a label that does not fit
    // among some of the edges does not fit among all of them either.
    if let Ok(g) = diagram(good) {
        let edges = super::semantics::edges(&g);
        for (a, i) in g.angles.iter().zip(&good_angles) {
            if !a.label.is_empty() && super::angle_label_position(&g, a, p, &edges).is_none() {
                errs.push(format!("diagram.angles[{i}]: Angle label {:?} at {:?} cannot fit inside its declared sector and canvas without crossing a ray; give a larger label_radius, a smaller label_size, a larger canvas, or a free label with at: [x, y]", a.label, a.vertex));
            }
        }
    }
    // The strict parser is the final word: the list is never empty while it refuses.
    if errs.is_empty() {
        if let Err(e) = super::parse(p) { errs.push(format!("diagram: {e}")); }
    }
    errs
}

/// The reply for a diagram that still has problems: every problem (up to [`MAX_REPORTED`]).
pub fn errors_reply(errors: &[String]) -> String {
    let n = errors.len();
    let mut t = format!("Not rendered: the geometry-diagram has {n} problem{}; nothing was drawn. Fix every one in your next render (each line gives the path of the field, then what is expected):", if n == 1 { "" } else { "s" });
    for e in errors.iter().take(MAX_REPORTED) { t.push_str(&format!("\n- {e}")); }
    if n > MAX_REPORTED { t.push_str(&format!("\n- ... and {} more", n - MAX_REPORTED)); }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figures::{self, Value as PV};

    fn params(diagram: &Value) -> Params {
        let d = super::super::def();
        let mut p = figures::start_params(&d);
        p.0.insert("diagram".into(), PV::S(diagram.to_string()));
        p
    }
    /// The friendly diagram's canonical form, which must pass the strict parser, and its SVG.
    fn friendly_svg(v: Value) -> (Value, String) {
        let (canonical, errors) = normalize(&v);
        assert!(errors.is_empty(), "{errors:?}");
        let p = params(&canonical);
        assert_eq!(check(&p), Vec::<String>::new(), "{canonical}");
        super::super::validate(&p).unwrap();
        (canonical, super::super::def().svg(&p))
    }

    #[test]
    fn inline_points_in_every_written_form_become_shared_generated_nodes() {
        let (c, svg) = friendly_svg(json!({"nodes":{"A":"[10, 20]","B":{"x":200,"y":20}},
            "segments":[{"from":"A","to":[200,150]},{"from":"200,150","to":"(10, 150)"},{"from":{"x":10,"y":150},"to":"A","width":0,"color":"Red","style":"Dashed"}]}));
        assert_eq!(c["nodes"]["A"], json!([10.0, 20.0]));
        assert_eq!(c["nodes"]["B"], json!([200.0, 20.0]));
        // Identical inline points share one node; the named nodes keep their names.
        assert_eq!(c["segments"][0]["to"], json!("(200,150)"));
        assert_eq!(c["segments"][1]["from"], json!("(200,150)"));
        assert_eq!(c["segments"][1]["to"], json!("(10,150)"));
        assert_eq!(c["segments"][2]["from"], json!("(10,150)"));
        assert_eq!(c["nodes"].as_object().unwrap().len(), 4);
        // Defaults and spellings: width 0 uses the default, a colour name and a capitalised style are read.
        assert!(c["segments"][2].get("width").is_none());
        assert_eq!((c["segments"][2]["color"].clone(), c["segments"][2]["style"].clone()), (json!("#ff0000"), json!("dashed")));
        assert_eq!(svg.matches("<line").count() >= 3, true, "{svg}");
    }

    #[test]
    fn an_inline_point_is_never_merged_into_a_named_node_or_a_near_one() {
        let (c, _) = friendly_svg(json!({"nodes":{"A":[10,20]},"segments":[{"from":[10,20],"to":[10.5,20]},{"from":"A","to":[100,100]}]}));
        assert_eq!(c["segments"][0]["from"], json!("(10,20)"), "same place as A but not A: no join is declared");
        assert_eq!(c["segments"][0]["to"], json!("(10.5,20)"));
        assert_eq!(c["segments"][1]["from"], json!("A"));
        // A generated name that a named node already uses gets a mark, never the named node.
        let (c, _) = friendly_svg(json!({"nodes":{"(5,5)":[90,90]},"segments":[{"from":[5,5],"to":"(5,5)"}]}));
        assert_eq!(c["segments"][0]["from"], json!("(5,5)'"));
        assert_eq!(c["nodes"]["(5,5)'"], json!([5.0, 5.0]));
    }

    #[test]
    fn rectangles_polygons_and_point_markers_draw_with_the_existing_primitives() {
        let (c, svg) = friendly_svg(json!({"rectangles":[{"x":20,"y":30,"w":100,"h":50,"fill":true},{"from":[150,30],"to":[250,90],"color":"blue"}],
            "polygons":[{"points":[[20,200],[120,200],[70,150]],"fill":"#cfc"}],
            "points":[{"at":[300,100]},{"x":320,"y":120,"radius":0,"color":"green"}],
            "labels":[{"text":"P","at":"300,90"},{"text":"Q","x":320,"y":140,"size":0}]}));
        let paths = c["paths"].as_array().unwrap();
        assert_eq!(paths.len(), 3);
        assert_eq!(paths[0]["nodes"], json!(["(20,30)","(120,30)","(120,80)","(20,80)","(20,30)"]), "closed: the first corner repeats");
        assert_eq!(paths[0]["fill"], json!(DEFAULT_FILL));
        assert_eq!((paths[1]["nodes"][2].clone(), paths[1]["color"].clone()), (json!("(250,90)"), json!("#0000ff")));
        assert_eq!((paths[2]["nodes"].as_array().unwrap().len(), paths[2]["fill"].clone()), (4, json!("#ccffcc")));
        assert_eq!(c["points"][0], json!({"node":"(300,100)"}));
        assert_eq!(c["points"][1], json!({"node":"(320,120)","color":"#008000"}));
        assert_eq!(c["labels"][0]["at"], json!([300.0, 90.0]));
        assert_eq!(c["labels"][1], json!({"text":"Q","at":[320.0,140.0]}));
        assert_eq!(svg.matches("data-fill=\"1\"").count(), 2, "two filled areas, painted by the path fill code");
        // The saved diagram is plain strict JSON: it renders identically without any friendly step.
        assert_eq!(super::super::def().svg(&params(&c)), svg);
        // A rectangle or polygon that cannot be built says why, with its path.
        let (_, errors) = normalize(&json!({"rectangles":[{"x":1,"y":2}],"polygons":[{"points":[[0,0],[1,1]]},{"points":[[0,0],[1,1],[2,0]],"corners":3}]}));
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors[0].starts_with("diagram.rectangles[0]: a rectangle needs x, y, w, h"), "{}", errors[0]);
        assert!(errors[1].starts_with("diagram.polygons[0]: a polygon needs points"), "{}", errors[1]);
        assert!(errors[2].starts_with("diagram.polygons[1]: unknown field(s) `corners`"), "{}", errors[2]);
    }

    #[test]
    fn every_problem_is_reported_at_once_with_its_path_and_what_is_expected() {
        let bad = json!({"nodes":{"A":[0,0],"B":[100,0],"C":"far away"},
            "segments":[{"from":"A","to":"B","width":40},{"from":"A","to":"Z"},{"from":"A","to":"B","colour":"#000000"},{"from":"A","to":"B","color":"red-ish"}],
            "angles":[{"vertex":"A","from":"B","to":"B","arcs":9}],
            "points":[{"node":"A","radius":"big"}],
            "nodes_extra":{}});
        let errors = check(&params(&bad));
        let all = errors.join("\n");
        for want in [
            "diagram.nodes_extra: unknown field; allowed: nodes, segments",
            "diagram.nodes.C: expected [x, y], two finite canvas coordinates",
            "diagram.segments[0]: Segment width must be 0.2..12",
            "diagram.segments[1]: Unknown node \"Z\"; known nodes: A, B; or give the point inline as [x, y]",
            "diagram.segments[2].colour: unknown field `colour`, expected one of `from`, `to`",
            "diagram.segments[3]: Color \"red-ish\" must be #rrggbb",
            "diagram.angles[0]: Angle arcs must be 0..3 and radius 2..150",
            "diagram.points[0].radius: invalid type: string \"big\", expected f64",
        ] {
            assert!(all.contains(want), "missing {want:?} in:\n{all}");
        }
        assert_eq!(errors.len(), 8, "{all}");
        assert!(errors[2].contains("(sent {\"from\":\"A\",\"to\":\"B\",\"width\":40})"), "{}", errors[2]);
        let reply = errors_reply(&errors);
        assert!(reply.starts_with("Not rendered: the geometry-diagram has 8 problems; nothing was drawn."), "{reply}");
        assert_eq!(reply.lines().count(), 9);
        let many: Vec<String> = (0..25).map(|i| format!("e{i}")).collect();
        assert!(errors_reply(&many).ends_with("- ... and 5 more"));
    }

    #[test]
    fn whole_diagram_rules_and_a_valid_diagram() {
        // An angle label that cannot fit its sector, and ports of a valid line used elsewhere.
        let g = json!({"nodes":{"O":[385,280],"A":[388,280],"B":[385,283],"P":[50,50],"Q":[150,50]},
            "lines":[{"id":"l","through":"P","toward":"Q"},{"id":"l","through":"Q","toward":"P"}],
            "segments":[{"from":"l:back","to":"Q"}],
            "angles":[{"vertex":"O","from":"A","to":"B","label":"a long angle label"}]});
        let all = check(&params(&g)).join("\n");
        assert!(all.contains("diagram: Constructive lines need unique alphanumeric ids"), "{all}");
        let mut g2 = g.clone();
        g2["lines"] = json!([{"id":"l","through":"P","toward":"Q"}]);
        let all = check(&params(&g2)).join("\n");
        assert!(all.starts_with("diagram.angles[0]: Angle label \"a long angle label\" at \"O\" cannot fit"), "{all}");
        g2["angles"] = json!([]);
        assert!(check(&params(&g2)).is_empty());
        // An angle label that cannot fit is listed together with the other problems.
        let mut g3 = g2.clone();
        g3["angles"] = g["angles"].clone();
        g3["segments"] = json!([{"from":"P","to":"Nowhere"},{"from":"l:back","to":"Q"}]);
        let errors = check(&params(&g3));
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].starts_with("diagram.segments[0]: Unknown node \"Nowhere\"") && errors[1].starts_with("diagram.angles[0]: Angle label"), "{errors:?}");
        // Each golden bad diagram of the strict parser is also reported here (never an empty list).
        for (bad, _) in super::super::tests::golden_bad_diagrams() {
            assert!(!check(&params(&bad)).is_empty(), "{bad}");
        }
    }
}
