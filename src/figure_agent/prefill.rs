//! `CHEAPIMPORT_PREFILL=1`: a structured source reading that feeds a starting spec.
//!
//! The observation step (`crate::ai::figure_observation`) asks for one extra, optional block,
//! `prefill` ([`block_schema`], [`OBSERVATION_RULE`]): the generator `family` from a fixed list
//! ([`FAMILIES`]), the `axes` (first and last gridline value, gridline step, label step, title),
//! ordered `values` keyed by their role, and instrument `readings` with the line or edge each is
//! read at. The block is read tolerantly ([`SourcePrefill::read`]); a missing or malformed block
//! never fails the observation, it is only dropped.
//!
//! The figure agent then maps those fields in code onto a generator's own parameters
//! ([`starting_spec`]): by parameter role, read from each generator's `ParamDef` keys, kinds,
//! labels, hints and choice options (axis from/to/step/numbering/title and the toggles that make
//! typed axes take effect, "name, value" category lines, ordered role lists named in a label,
//! x, y pairs), plus two small explicit tables where the metadata cannot say it
//! ([`VENN_REGIONS`], [`READING_PARAMS`]). Every mapped value is checked against the generator
//! (range, type, choices) and dropped if it would not be applied exactly as sent. The result is
//! shown to the agent as TEXT only ([`starting_text`]), in its first turn and in each schema it
//! is given; it is never merged into what the agent sends, so a value the agent sends always wins.
//!
//! With the flag off none of this runs: the observation request and the agent's turns are unchanged.

use serde_json::{Map, Value as Json, json};

use crate::figures::{Kind, ParamDef};

// ---------- the observation block ----------

/// Generator families the observation may name, each with the generators made for it. Rows are
/// generic kinds of figure, not any worksheet's.
pub(crate) const FAMILIES: &[(&str, &[&str])] = &[
    ("bar_chart", &["bar-chart"]),
    ("histogram", &["histogram"]),
    ("probability_distribution", &["discrete-distribution"]),
    ("pie_chart", &["pie-chart"]),
    ("venn_diagram", &["venn-diagram"]),
    ("box_plot", &["box-plot"]),
    ("dot_plot", &["dot-plot"]),
    ("scatter_plot", &["scatterplot"]),
    ("number_line", &["number-line"]),
    ("graph_on_grid", &["coordinate-grid"]),
    ("motion_graph", &["motion-graphs"]),
    ("population_graph", &["population-growth", "predator-prey"]),
    ("decay_graph", &["half-life-graph"]),
    ("heating_cooling_curve", &["heating-cooling-curve"]),
    ("titration_curve", &["titration-curve"]),
    ("solubility_curve", &["solubility-curves"]),
    ("energy_diagram", &["reaction-energy-diagram"]),
    ("hr_diagram", &["hr-diagram"]),
    ("graduated_cylinder_or_buret", &["volume-reading"]),
    ("displacement_cylinders", &["volume-by-displacement"]),
    ("syringe", &["gas-syringe"]),
    ("balance", &["mass-reading"]),
    ("thermometer", &["temperature-reading"]),
    ("spring_scale", &["spring-scale"]),
    ("ruler", &["ruler-reading"]),
    ("caliper_or_micrometer", &["length-reading"]),
    ("ph_scale", &["ph-reading"]),
    ("micropipette", &["micropipette-reading"]),
    ("moon_phases", &["moon-seasons"]),
    ("circuit", &["circuit-diagram"]),
    ("free_body_diagram", &["free-body-diagram"]),
    ("geometry", &["geometry-diagram"]),
];

/// The prompt addition for the observation step (inside the observation prompt, so a format
/// repair or reinspection asks for it too). Generic: it names roles, never a worksheet's values.
pub(crate) const OBSERVATION_RULE: &str = "Optional structured reading, field prefill: fill what you can read literally from the printed figure and use null for the whole block or for any part you cannot read; it never replaces the fields above and is never a reason for uncertainty. family = the closest kind of figure from its list (other when none fits). axes.x and axes.y, for a graph, chart, number line or other printed scale (a single number line or category axis is x; a bar chart's value axis is y): min and max = the values at the first and last gridline or tick along that axis, even when the last printed number is earlier than the last gridline; step = the value between two neighbouring gridlines or ticks; label_step = the value between two neighbouring printed numbers; title = that axis's title exactly as printed. values = the printed values in order, each {key, value} copied literally: categories, bars and table rows in reading order (left to right, top to bottom) keyed by their printed name; pie or circle-graph sectors clockwise starting from the sector that begins at 12 o'clock; Venn regions keyed A only, B only, A and B, neither (A = the left circle; with three sets: A only, B only, C only, A and B only, A and C only, B and C only, all three, none); a box plot's five-number summary keyed min, Q1, median, Q3, max; plotted data points keyed by their x with the y as value. readings = for a measuring instrument, each reading in the order the figure shows them (left to right, or before then after): value = the number at the line or mark the instrument indicates, read against its printed scale with every graduation counted (half a graduation counts); unit = the unit as printed; edge = the line or edge the value is read at (for example the bottom of the meniscus, the gas-side face of a plunger, the tip of a pointer, the left end of an object). Copy numbers from printed labels or by counting graduations; never compute an answer the question asks for.";

/// The `prefill` block of the observation schema: one nullable object of nullable fields.
pub(crate) fn block_schema() -> Json {
    use vershion_ai_core::{nullable, object};
    let num = || json!({"type":["number","null"]});
    let text = || json!({"type":["string","null"],"maxLength":160});
    let axis = || nullable(object(json!({"min":num(),"max":num(),"step":num(),"label_step":num(),"title":text()})));
    let mut families: Vec<Json> = FAMILIES.iter().map(|(f, _)| json!(f)).collect();
    families.push(json!("other"));
    families.push(Json::Null);
    nullable(object(json!({
        "family": {"type":["string","null"],"enum":families},
        "axes": nullable(object(json!({"x":axis(),"y":axis()}))),
        "values": {"type":["array","null"],"maxItems":40,"items":object(json!({"key":{"type":"string","maxLength":80},"value":{"type":"string","maxLength":80}}))},
        "readings": {"type":["array","null"],"maxItems":4,"items":object(json!({"value":{"type":"number"},"unit":text(),"edge":text()}))}
    })))
}

/// The observation schema with the optional `prefill` block added (still every key required, as
/// strict structured output needs; the block and each part of it may be null).
pub(crate) fn observation_schema(base: &vershion_ai_core::OutputSchema) -> vershion_ai_core::OutputSchema {
    let mut schema = base.schema.clone();
    schema["properties"]["prefill"] = block_schema();
    if let Some(required) = schema["required"].as_array_mut() { required.push(json!("prefill")); }
    vershion_ai_core::OutputSchema::new(&format!("{}_prefill", base.name), schema)
}

// ---------- reading the block ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Axis {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub label_step: Option<f64>,
    pub title: Option<String>,
}
impl Axis {
    fn is_empty(&self) -> bool { self.min.is_none() && self.max.is_none() && self.step.is_none() && self.label_step.is_none() && self.title.is_none() }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub value: f64,
    pub unit: Option<String>,
    pub edge: Option<String>,
}

/// The structured reading, as code reads it. Every part may be missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SourcePrefill {
    pub family: Option<String>,
    pub x: Axis,
    pub y: Axis,
    pub values: Vec<(String, String)>,
    pub readings: Vec<Reading>,
}

/// A number written as a JSON number or as text ("1,500", "−2", " 3.5 "). Thousands commas only
/// between groups of three digits are removed; anything else that is not a plain number is `None`.
fn number(v: &Json) -> Option<f64> {
    let n = match v {
        Json::Number(n) => n.as_f64(),
        Json::String(s) => {
            let t = s.trim().replace('\u{2212}', "-");
            let t = if t.split(',').skip(1).all(|g| g.len() == 3 && g.chars().all(|c| c.is_ascii_digit())) { t.replace(',', "") } else { t };
            t.parse::<f64>().ok()
        }
        _ => None,
    }?;
    n.is_finite().then_some(n)
}

fn text(v: &Json) -> Option<String> {
    let t = v.as_str()?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

impl SourcePrefill {
    /// The block read tolerantly: wrong types, unknown keys and malformed entries are skipped,
    /// never an error. `None` when nothing usable is left.
    pub(crate) fn read(block: &Json) -> Option<Self> {
        let block = block.as_object()?;
        let axis = |v: Option<&Json>| -> Axis {
            let Some(o) = v.and_then(Json::as_object) else { return Axis::default() };
            let pos = |k: &str| o.get(k).and_then(number);
            Axis {
                min: pos("min"),
                max: pos("max"),
                step: pos("step").filter(|s| *s > 0.0),
                label_step: pos("label_step").filter(|s| *s > 0.0),
                title: o.get("title").and_then(text),
            }
        };
        let axes = block.get("axes");
        let family = block.get("family").and_then(text).filter(|f| f != "other" && FAMILIES.iter().any(|(n, _)| n == f));
        let values = block.get("values").and_then(Json::as_array).into_iter().flatten().filter_map(|e| {
            let o = e.as_object()?;
            let key = o.get("key").and_then(|k| text(k).or_else(|| number(k).map(|n| n.to_string())))?;
            let value = o.get("value").and_then(|v| text(v).or_else(|| number(v).map(|n| n.to_string())))?;
            Some((key, value))
        }).take(40).collect();
        let readings = block.get("readings").and_then(Json::as_array).into_iter().flatten().filter_map(|e| {
            let o = e.as_object()?;
            Some(Reading { value: o.get("value").and_then(number)?, unit: o.get("unit").and_then(text), edge: o.get("edge").and_then(text) })
        }).take(4).collect();
        let out = Self { family, x: axis(axes.and_then(|a| a.get("x"))), y: axis(axes.and_then(|a| a.get("y"))), values, readings };
        (out != Self::default()).then_some(out)
    }

    /// The canonical form kept in the observation facts (and so shown to the agent as evidence).
    pub(crate) fn to_json(&self) -> Json {
        let axis = |a: &Axis| if a.is_empty() { Json::Null } else { json!({"min":a.min,"max":a.max,"step":a.step,"label_step":a.label_step,"title":a.title}) };
        json!({
            "family": self.family,
            "axes": {"x": axis(&self.x), "y": axis(&self.y)},
            "values": self.values.iter().map(|(k, v)| json!({"key":k,"value":v})).collect::<Vec<_>>(),
            "readings": self.readings.iter().map(|r| json!({"value":r.value,"unit":r.unit,"edge":r.edge})).collect::<Vec<_>>(),
        })
    }

    /// The registered generators of the reading's family.
    pub(crate) fn family_generators(&self) -> Vec<&'static str> {
        let Some(f) = &self.family else { return Vec::new() };
        FAMILIES.iter().find(|(n, _)| n == f).map(|(_, ids)| ids.iter().copied().filter(|id| super::find(id).is_some()).collect()).unwrap_or_default()
    }
}

// ---------- mapping onto a generator's parameters ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AxisSel { X, Y }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role { Min, Max, Step, Numbers, Title, TitleMode }

/// The axis role of a parameter, read from its key: an `x`/`y` prefix (or a single-axis `axis`,
/// bare or `scale` prefix) and a role word (min/from, max/to, step/by, num(bers)/label_every,
/// title, title_mode/title_style). `single` is the axis an unprefixed key belongs to.
fn axis_role(key: &str, single: AxisSel) -> Option<(AxisSel, Role)> {
    let k = key.replace('_', "");
    let role = |rest: &str| -> Option<Role> {
        Some(match rest {
            "min" | "from" | "axisfrom" => Role::Min,
            "max" | "to" | "axisto" => Role::Max,
            "step" | "by" => Role::Step,
            "num" | "numbers" | "labelevery" => Role::Numbers,
            "title" => Role::Title,
            "titlemode" | "titlestyle" => Role::TitleMode,
            _ => return None,
        })
    };
    if let Some(rest) = k.strip_prefix('x') { if let Some(r) = role(rest) { return Some((AxisSel::X, r)); } }
    if let Some(rest) = k.strip_prefix('y') { if let Some(r) = role(rest) { return Some((AxisSel::Y, r)); } }
    if let Some(rest) = k.strip_prefix("axis") { if let Some(r) = role(rest) { return Some((single, r)); } }
    if let Some(rest) = k.strip_prefix("scale") { if let Some(r) = role(rest) { return Some((AxisSel::Y, r)); } }
    match k.as_str() {
        "min" | "max" | "step" | "numbers" | "labelevery" => role(&k).map(|r| (single, r)),
        // A category axis title and a value axis title (bar charts).
        "cattitle" => Some((AxisSel::X, Role::Title)),
        "valtitle" => Some((AxisSel::Y, Role::Title)),
        _ => None,
    }
}

/// How many gridline steps one numbering choice ("Every line", "Every 2nd tick", "Every 5th
/// line") stands for; `None` for any other option.
fn every_n(option: &str) -> Option<i64> {
    let o = option.to_ascii_lowercase();
    let rest = o.strip_prefix("every ")?;
    if rest == "line" || rest == "tick" { return Some(1); }
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let after = &rest[digits.len()..];
    (!digits.is_empty() && ["st ", "nd ", "rd ", "th "].iter().any(|s| after.starts_with(s))).then(|| digits.parse().ok()).flatten()
}

/// Whether a boolean parameter switches automatic axes on (so it must be off for typed axes to
/// apply): its label says it chooses or fits automatically, and it is about an axis, scale,
/// range or what the axes show (not, say, the bins).
fn is_auto_axis_toggle(d: &ParamDef) -> bool {
    let l = d.label.to_ascii_lowercase();
    matches!(d.kind, Kind::Bool)
        && (l.contains("automatically") || l.starts_with("fit "))
        && ["axis", "axes", "scale", "number line", "range", "time shown", "populations", "levels"].iter().any(|w| l.contains(w))
}

/// Which axes a toggle governs: an `x`/`y` word in its key names one, otherwise both.
fn toggle_axes(key: &str) -> Vec<AxisSel> {
    let parts: Vec<&str> = key.split('_').collect();
    match (parts.contains(&"x"), parts.contains(&"y")) {
        (true, false) => vec![AxisSel::X],
        (false, true) => vec![AxisSel::Y],
        _ => vec![AxisSel::X, AxisSel::Y],
    }
}

/// Region roles of a Venn diagram's `counts`, in the parameter's documented order, with the
/// keys a reading may use for each. The order is stated in the parameter's hint; it is a table
/// because the hint's wording cannot be read reliably as roles. The first row whose every region
/// was read wins, so three sets come before two.
pub(crate) const VENN_REGIONS: &[(&str, &str, &[&[&str]])] = &[
    ("venn-diagram", "3", &[&["a only"], &["b only"], &["c only"], &["a and b only", "a and b"], &["a and c only", "a and c"], &["b and c only", "b and c"], &["all three", "a and b and c", "all"], &["none", "neither", "outside", "outside all"]]),
    ("venn-diagram", "2", &[&["a only"], &["b only"], &["a and b", "both", "a and b only", "overlap", "intersection"], &["neither", "outside", "none", "outside both"]]),
];

/// The parameters that hold an instrument's reading(s), in reading order. A table because a
/// reading parameter's name differs per instrument (reading, volume, mass, ...).
pub(crate) const READING_PARAMS: &[(&str, &[&str])] = &[
    ("volume-reading", &["reading"]),
    ("volume-by-displacement", &["before", "after"]),
    ("gas-syringe", &["volume"]),
    ("micropipette-reading", &["volume"]),
    ("mass-reading", &["mass"]),
    ("temperature-reading", &["temperature"]),
    ("spring-scale", &["reading"]),
    ("ph-reading", &["ph"]),
    ("ruler-reading", &["length"]),
    ("length-reading", &["length"]),
];

fn norm_key(k: &str) -> String { k.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ") }

/// The value whose key is one of `names` (case and spacing ignored).
fn value_for<'a>(values: &'a [(String, String)], names: &[&str]) -> Option<&'a str> {
    values.iter().find(|(k, _)| names.iter().any(|n| norm_key(k) == *n)).map(|(_, v)| v.as_str())
}

/// The ordered role names a label lists after a colon ("...: min, Q1, median, Q3, max").
fn label_roles(label: &str) -> Option<Vec<String>> {
    let (_, list) = label.rsplit_once(':')?;
    let roles: Vec<String> = list.split(',').map(norm_key).filter(|s| !s.is_empty()).collect();
    (roles.len() >= 2).then_some(roles)
}

fn role_aliases(role: &str) -> Vec<String> {
    let mut v = vec![role.to_string()];
    match role {
        "min" => v.push("minimum".into()),
        "max" => v.push("maximum".into()),
        "q1" => v.extend(["lower quartile".into(), "first quartile".into()]),
        "q3" => v.extend(["upper quartile".into(), "third quartile".into()]),
        _ => {}
    }
    v
}

/// The unit choice matching a printed unit: the same text, or an option ending "(unit)".
fn unit_choice(opts: &[&'static str], unit: &str) -> Option<&'static str> {
    let u = unit.trim().replace("cm3", "cm³").replace("cm^3", "cm³");
    let u = if u.eq_ignore_ascii_case("c") || u.eq_ignore_ascii_case("degrees c") { "°C".to_string() } else { u };
    opts.iter().copied().find(|o| *o == u || o.ends_with(&format!("({u})")))
}

/// The starting spec for generator `id`: the reading's fields mapped onto its parameters by
/// role, each value one the generator applies exactly as sent. Empty when nothing maps.
pub(crate) fn starting_spec(id: &str, has_reference: bool, p: &SourcePrefill) -> Map<String, Json> {
    let Some(d) = super::find(id) else { return Map::new() };
    let defs = super::context_param_defs(d, has_reference);
    let mut out = Map::new();
    // ----- axes -----
    let single = if defs.iter().any(|d| d.key.starts_with("scale_")) { AxisSel::Y } else { AxisSel::X };
    let axis_of = |a: AxisSel| if a == AxisSel::X { &p.x } else { &p.y };
    let mut chosen: Vec<((AxisSel, Role), &ParamDef)> = Vec::new();
    for def in &defs {
        let Some(role) = axis_role(def.key, single) else { continue };
        // Only a parameter whose kind can hold the role (a "Number the axes" switch is not a
        // numbering cadence).
        let fits = match role.1 {
            Role::Min | Role::Max | Role::Step => matches!(def.kind, Kind::Float { .. } | Kind::Int { .. }),
            Role::Numbers => matches!(def.kind, Kind::Choice(_) | Kind::Int { .. }),
            Role::Title => matches!(def.kind, Kind::Text),
            Role::TitleMode => matches!(def.kind, Kind::Choice(_)),
        };
        if !fits { continue; }
        match chosen.iter_mut().find(|(r, _)| *r == role) {
            // Two parameters for one role: keep the one that names an axis (an `x-axis: to` over a
            // `maximum when fitted`).
            Some(slot) => if def.key.contains("axis") && !slot.1.key.contains("axis") { slot.1 = def; },
            None => chosen.push((role, def)),
        }
    }
    for ((axis, role), def) in &chosen {
        let a = axis_of(*axis);
        let value = match (role, &def.kind) {
            (Role::Min, Kind::Float { .. } | Kind::Int { .. }) => a.min.map(|v| json!(v)),
            (Role::Max, Kind::Float { .. } | Kind::Int { .. }) => a.max.map(|v| json!(v)),
            (Role::Step, Kind::Float { .. } | Kind::Int { .. }) => a.step.map(|v| json!(v)),
            (Role::Numbers, kind) => {
                let n = a.step.zip(a.label_step).map(|(s, l)| l / s).filter(|r| (r - r.round()).abs() < 1e-6 && *r >= 0.999).map(|r| r.round() as i64);
                match (n, kind) {
                    (Some(n), Kind::Choice(opts)) => opts.iter().find(|o| every_n(o) == Some(n)).map(|o| json!(o)),
                    (Some(n), Kind::Int { .. }) => Some(json!(n)),
                    _ => None,
                }
            }
            (Role::Title, Kind::Text) => a.title.clone().map(Json::String),
            _ => None,
        };
        if let Some(v) = value {
            out.insert(def.key.to_string(), v);
        }
    }
    // A title is printed only when its mode says Text.
    for ((axis, role), def) in &chosen {
        if *role != Role::TitleMode { continue; }
        let titled = chosen.iter().any(|((a, r), t)| a == axis && *r == Role::Title && out.contains_key(t.key));
        if let (true, Kind::Choice(opts)) = (titled, &def.kind) {
            if opts.contains(&"Text") && def.default != crate::figures::Value::S("Text".into()) { out.insert(def.key.to_string(), json!("Text")); }
        }
    }
    // ----- values -----
    if !p.values.is_empty() {
        let numeric = p.values.iter().all(|(k, v)| number(&json!(k)).is_some() && number(&json!(v)).is_some());
        let mut lines_done = false;
        for def in &defs {
            if out.contains_key(def.key) { continue; }
            match &def.kind {
                // "One category per line: its name, a comma, then its value."
                Kind::Long if !lines_done && def.hint.contains("per line") && def.hint.contains("name, a comma") => {
                    let pct = p.values.iter().all(|(_, v)| v.trim_end().ends_with('%'));
                    let value = |v: &str| if pct { v.trim_end().trim_end_matches('%').trim().to_string() } else { v.trim().to_string() };
                    out.insert(def.key.to_string(), json!(p.values.iter().map(|(k, v)| format!("{}, {}", k.trim(), value(v))).collect::<Vec<_>>().join("\n")));
                    if pct {
                        if let Some(choice) = defs.iter().find(|c| matches!(&c.kind, Kind::Choice(o) if o.contains(&"Percents") && o.contains(&"Counts"))) {
                            out.insert(choice.key.to_string(), json!("Percents"));
                        }
                    }
                    lines_done = true;
                }
                // An ordered role list named in the label ("...: min, Q1, median, Q3, max").
                Kind::List | Kind::Text => {
                    let Some(roles) = label_roles(def.label) else { continue };
                    let picked: Option<Vec<&str>> = roles.iter().map(|r| {
                        let names = role_aliases(r);
                        value_for(&p.values, &names.iter().map(String::as_str).collect::<Vec<_>>())
                    }).collect();
                    if let Some(picked) = picked { out.insert(def.key.to_string(), json!(picked.join(", "))); }
                }
                // x, y pairs, one per line.
                Kind::Data { columns: 2 } if numeric => {
                    out.insert(def.key.to_string(), json!(p.values.iter().map(|(k, v)| format!("{}, {}", k.trim(), v.trim())).collect::<Vec<_>>().join("\n")));
                }
                _ => {}
            }
        }
        // Venn regions in the documented order.
        for (generator, sets, regions) in VENN_REGIONS {
            if *generator != id || out.contains_key("counts") { continue; }
            let picked: Option<Vec<&str>> = regions.iter().map(|names| value_for(&p.values, names)).collect();
            if let Some(picked) = picked {
                out.insert("counts".into(), json!(picked.join(", ")));
                out.insert("sets".into(), json!(sets));
            }
        }
    }
    // ----- readings -----
    if let Some((_, keys)) = READING_PARAMS.iter().find(|(g, _)| *g == id) {
        for (key, r) in keys.iter().zip(&p.readings) {
            out.insert(key.to_string(), json!(r.value));
        }
        if let Some(unit) = p.readings.first().and_then(|r| r.unit.as_deref()) {
            if let Some(Kind::Choice(opts)) = defs.iter().find(|d| d.key == "unit").map(|d| &d.kind) {
                if let Some(o) = unit_choice(opts, unit) { out.insert("unit".into(), json!(o)); }
            }
        }
    }
    // Drop anything the generator would not apply exactly as sent.
    out.retain(|k, v| {
        let one = json!({k.as_str(): v.clone()});
        super::strict_tools::param_issues(&defs, &one).is_empty() && super::build_params_context(d, &one, has_reference).1.is_empty()
    });
    // Typed axes apply only with the automatic choice off; each typed axis must then print the
    // numbers the reading gives, or it is left out (a generator may draw an axis from its data,
    // or number it on its own cadence, whatever is typed).
    let axis_keys = |out: &Map<String, Json>, a: AxisSel| -> Vec<String> {
        chosen.iter().filter(|((ax, r), def)| *ax == a && matches!(r, Role::Min | Role::Max | Role::Step | Role::Numbers) && out.contains_key(def.key)).map(|(_, def)| def.key.to_string()).collect()
    };
    let mut toggles: Vec<String> = Vec::new();
    loop {
        for k in toggles.drain(..) { out.remove(&k); }
        let typed: Vec<AxisSel> = [AxisSel::X, AxisSel::Y].into_iter().filter(|a| !axis_keys(&out, *a).is_empty()).collect();
        if typed.is_empty() { break; }
        for def in &defs {
            if is_auto_axis_toggle(def) && toggle_axes(def.key).iter().any(|a| typed.contains(a)) {
                out.insert(def.key.to_string(), json!(false));
                toggles.push(def.key.to_string());
            } else if let Kind::Choice(opts) = &def.kind {
                if opts.contains(&"Manual") && opts.contains(&"Automatic") && def.label.to_ascii_lowercase().contains("axis") {
                    out.insert(def.key.to_string(), json!("Manual"));
                    toggles.push(def.key.to_string());
                }
            }
        }
        let svg = super::draw(d, &super::build_params_context(d, &Json::Object(out.clone()), has_reference).0).0;
        let lines = super::strict_tools::number_lines(&svg).unwrap_or_default();
        let failing: Vec<AxisSel> = typed.into_iter().filter(|a| !axis_printed(axis_of(*a), if *a == AxisSel::X { &lines.0 } else { &lines.1 })).collect();
        if failing.is_empty() { break; }
        for a in failing { for k in axis_keys(&out, a) { out.remove(&k); } }
    }
    out
}

/// Whether one printed line of numbers (a row for x, a column for y) shows the reading's axis:
/// within its first..last gridline values, exactly the numbers from the first value in steps of
/// the label step (the first number may be left out, as at a shared origin).
fn axis_printed(a: &Axis, lines: &[Vec<f64>]) -> bool {
    let (Some(min), Some(max), Some(step)) = (a.min, a.max, a.label_step.or(a.step)) else { return false };
    if max <= min { return false; }
    let tol = 1e-6 * min.abs().max(max.abs()).max(step);
    let count = ((max - min) / step + 1e-9).floor() as usize + 1;
    if !(2..=200).contains(&count) { return false; }
    let want: Vec<f64> = (0..count).map(|k| min + k as f64 * step).collect();
    let same = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol);
    lines.iter().any(|line| {
        let inside: Vec<f64> = line.iter().copied().filter(|v| *v >= min - tol && *v <= max + tol).collect();
        same(&inside, &want) || same(&inside, &want[1..])
    })
}

/// The text that hands the agent a generator's starting spec, or `None` when nothing maps.
pub(crate) fn starting_text(id: &str, has_reference: bool, p: &SourcePrefill) -> Option<String> {
    let spec = starting_spec(id, has_reference, p);
    if spec.is_empty() { return None; }
    let mut t = format!("\nStarting values for {id}, mapped in code from the separate source reading's structured fields (unverified model evidence; nothing is applied unless you send it): {}. Start your first {id} render from these values and correct any value the image contradicts.", Json::Object(spec));
    if READING_PARAMS.iter().any(|(g, _)| *g == id) {
        for (i, r) in p.readings.iter().enumerate().filter(|(_, r)| r.edge.is_some()) {
            t.push_str(&format!(" Reading {} was read at: {}; check that this is the line or edge the parameter marks.", i + 1, r.edge.as_deref().unwrap_or("")));
        }
    }
    t.push('\n');
    Some(t)
}

/// The first-turn addition: starting values for the generators already offered (`offered`), and
/// the family's other generators with theirs. Returns the text and the family generators named.
pub(crate) fn first_turn_text(offered: &[&str], has_reference: bool, p: &SourcePrefill) -> (String, Vec<&'static str>) {
    let mut t = String::new();
    for id in offered {
        if let Some(s) = starting_text(id, has_reference, p) { t.push_str(&s); }
    }
    let family: Vec<&'static str> = p.family_generators().into_iter().filter(|id| !offered.contains(id)).take(2).collect();
    if !family.is_empty() {
        t.push_str(&format!("\nThe separate source reading classed this figure as {}; generators made for that kind: {}. Inspect one with get_figure before its first render.\n", p.family.as_deref().unwrap_or(""), family.join(", ")));
        for id in &family {
            if let Some(s) = starting_text(id, has_reference, p) { t.push_str(&s); }
        }
    }
    if t.is_empty() { (t, family) } else { (format!("\n{t}"), family) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(block: Json) -> SourcePrefill { SourcePrefill::read(&block).expect("a usable block") }

    /// The spec, checked the way a render would take it: strict tools accept every value and the
    /// generator applies each one exactly as sent.
    fn spec(id: &str, p: &SourcePrefill) -> Json {
        let s = Json::Object(starting_spec(id, true, p));
        let defs = super::super::context_param_defs(super::super::find(id).unwrap(), true);
        assert!(super::super::strict_tools::param_issues(&defs, &s).is_empty(), "{id}: {s}");
        let r = super::super::render_context(id, &s, true).unwrap();
        assert!(r.notes.is_empty(), "{id}: {:?}", r.notes);
        s
    }

    #[test]
    fn every_family_reading_and_region_table_names_registered_generators_and_parameters() {
        for (family, ids) in FAMILIES {
            assert!(!ids.is_empty() && ids.len() <= 2, "{family}");
            for id in *ids { assert!(super::super::find(id).is_some(), "{family}: {id} is not registered"); }
        }
        for (id, keys) in READING_PARAMS {
            let defs = super::super::context_param_defs(super::super::find(id).unwrap_or_else(|| panic!("{id}")), true);
            for k in *keys { assert!(defs.iter().any(|d| d.key == *k && matches!(d.kind, Kind::Float { .. })), "{id}.{k}"); }
        }
        for (id, sets, _) in VENN_REGIONS {
            let defs = super::super::context_param_defs(super::super::find(id).unwrap(), true);
            assert!(defs.iter().any(|d| d.key == "counts") && defs.iter().any(|d| d.key == "sets" && matches!(&d.kind, Kind::Choice(o) if o.contains(sets))));
        }
    }

    #[test]
    fn the_block_schema_is_strict_compatible_and_every_part_may_be_null() {
        let base = vershion_ai_core::figure_observation();
        let schema = observation_schema(&base);
        vershion_ai_core::check_schema(&schema.schema).unwrap();
        assert_eq!(schema.name, "source_figure_observation_v4_prefill");
        assert!(schema.schema["required"].as_array().unwrap().contains(&json!("prefill")));
        assert_eq!(schema.schema["additionalProperties"], json!(false));
        let mut facts = json!({"structure":"A bar graph.","labels":[],"marks":[],"connections":[],"uncertain":[],"plot":null,"focus_box_xyxy_1000":null,"topology":{"status":"not_applicable","reason":"No structural strokes.","nodes":[],"edges":[],"crossings":[]}});
        base.validate(&facts).unwrap();
        for block in [Json::Null, json!({"family":null,"axes":null,"values":null,"readings":null}),
            json!({"family":"bar_chart","axes":{"x":null,"y":{"min":0,"max":20,"step":5,"label_step":5,"title":"Count"}},"values":[{"key":"Red","value":"5"}],"readings":[{"value":12.5,"unit":"mL","edge":null}]})] {
            facts["prefill"] = block.clone();
            schema.validate(&facts).unwrap_or_else(|e| panic!("{block}: {e}"));
        }
        facts["prefill"] = json!({"family":"not a family","axes":null,"values":null,"readings":null});
        assert!(schema.validate(&facts).is_err(), "the family comes from the fixed list");
    }

    #[test]
    fn the_block_is_read_tolerantly_and_dropped_when_nothing_is_usable() {
        let p = reading(json!({"family":"pie_chart","axes":{"x":{"min":"0","max":"1,500","step":"−5","label_step":null,"title":"  "},"y":7},
            "values":[{"key":"Red","value":3},{"key":"Blue"},"junk",{"key":2019,"value":"40%"}],"readings":[{"value":"7.35","unit":"mL","edge":"bottom of the meniscus"},{"unit":"mL"}],"extra":true}));
        assert_eq!(p.family.as_deref(), Some("pie_chart"));
        assert_eq!(p.x, Axis { min: Some(0.0), max: Some(1500.0), step: None, label_step: None, title: None }, "a negative step and a blank title are dropped");
        assert_eq!(p.y, Axis::default());
        assert_eq!(p.values, [("Red".to_string(), "3".to_string()), ("2019".into(), "40%".into())]);
        assert_eq!(p.readings, [Reading { value: 7.35, unit: Some("mL".into()), edge: Some("bottom of the meniscus".into()) }]);
        for nothing in [Json::Null, json!("text"), json!([1]), json!({}), json!({"family":"other","axes":{"x":null},"values":[],"readings":null}), json!({"family":"unknown kind"})] {
            assert!(SourcePrefill::read(&nothing).is_none(), "{nothing}");
        }
        assert_eq!(number(&json!("1,50")), None, "a comma that is not a thousands separator is not a number");
        assert_eq!(SourcePrefill::read(&p.to_json()), Some(p.clone()), "the canonical form reads back the same");
    }

    #[test]
    fn graph_axes_map_by_role_with_the_label_cadence_and_automatic_axes_off() {
        let p = reading(json!({"axes":{"x":{"min":0,"max":10,"step":1,"label_step":2,"title":"Time (days)"},"y":{"min":0,"max":3500,"step":500,"label_step":500,"title":"Number of bacteria"}}}));
        // A growth graph: x_/y_ keys, numbering as "Every Nth line", and its fit toggle off.
        let s = spec("population-growth", &p);
        assert_eq!(s, json!({"x_min":0.0,"x_max":10.0,"x_step":1.0,"x_numbers":"Every 2nd line","x_title":"Time (days)","y_min":0.0,"y_max":3500.0,"y_step":500.0,"y_numbers":"Every line","y_title":"Number of bacteria","fit":false}));
        // A decay graph: from/to/by keys and its own numbering choice.
        let s = spec("half-life-graph", &p);
        for (k, v) in [("x_from", json!(0.0)), ("x_to", json!(10.0)), ("x_by", json!(1.0)), ("x_num", json!("Every 2nd line")), ("y_to", json!(3500.0)), ("y_by", json!(500.0)), ("fit", json!(false)), ("xtitle", json!("Time (days)"))] {
            assert_eq!(s[k], v, "{k}: {s}");
        }
        // Where an axis has two maxima, the one that names the axis wins (not "maximum when fitted").
        let s = spec("titration-curve", &reading(json!({"axes":{"x":{"min":0,"max":50,"step":5,"label_step":10},"y":{"min":0,"max":14,"step":2}}})));
        assert_eq!((s["xaxis_from"].clone(), s["xaxis_to"].clone(), s.get("xmax")), (json!(0.0), json!(50.0), None), "{s}");
        // A coordinate grid: a value outside the generator's range is left out, the rest kept.
        let s = spec("coordinate-grid", &p);
        assert_eq!((s["xmax"].clone(), s["xnum"].clone(), s.get("ymin"), s.get("ymax"), s.get("ystep")), (json!(10.0), json!("Every 2nd line"), None, None, None), "the whole y axis is left out: {s}");
        assert_eq!(s["xtitle_mode"], json!("Text"), "a printed title switches its mode to Text: {s}");
        // A scatterplot: x, y pairs, and Manual axes so the typed ranges apply.
        let s = spec("scatterplot", &reading(json!({"axes":{"x":{"min":0,"max":10,"step":2},"y":{"min":0,"max":100,"step":20}},"values":[{"key":"1","value":"52"},{"key":"2.5","value":"61"}]})));
        assert_eq!((s["pts"].clone(), s["axes_mode"].clone(), s["xmax"].clone()), (json!("1, 52\n2.5, 61"), json!("Manual"), json!(10.0)), "{s}");
    }

    #[test]
    fn a_typed_axis_the_render_does_not_print_as_read_is_left_out() {
        let p = reading(json!({"axes":{"x":{"min":0,"max":10,"step":1,"label_step":2,"title":"Time (min)"},"y":{"min":0,"max":3500,"step":500,"label_step":500}}}));
        // Every kept axis prints exactly the numbers the reading gives.
        for id in ["population-growth", "half-life-graph", "predator-prey", "coordinate-grid", "histogram", "heating-cooling-curve", "titration-curve"] {
            let s = spec(id, &p);
            let d = super::super::find(id).unwrap();
            let svg = super::super::draw(d, &super::super::build_params_context(d, &s, true).0).0;
            let (rows, cols) = super::super::strict_tools::number_lines(&svg).unwrap();
            let typed = |keys: &[&str]| keys.iter().any(|k| s.get(*k).is_some());
            if typed(&["x_min", "x_max", "x_from", "x_to", "xmin", "xmax", "xaxis_from", "xaxis_to"]) { assert!(axis_printed(&p.x, &rows), "{id} x: {s} {rows:?}"); }
            if typed(&["y_min", "y_max", "y_from", "y_to", "ymin", "ymax", "yaxis_from", "yaxis_to"]) { assert!(axis_printed(&p.y, &cols), "{id} y: {s} {cols:?}"); }
        }
        // A histogram's horizontal axis follows its bins, and a heating curve numbers its
        // temperature axis on its own cadence: those axes are left out, the others kept.
        let s = spec("histogram", &p);
        assert!(s.get("x_from").is_none() && s.get("x_auto").is_none() && s["y_max"] == json!(3500.0) && s["auto_y"] == json!(false), "{s}");
        let s = spec("heating-cooling-curve", &p);
        assert!(s.get("yaxis_to").is_none() && s["xaxis_to"] == json!(10.0), "{s}");
        // A titration curve fits its own x axis unless told otherwise: without a matching cadence it is left out.
        assert!(spec("titration-curve", &p).get("xaxis_to").is_none());
        assert!(axis_printed(&Axis { min: Some(0.0), max: Some(10.0), step: Some(1.0), label_step: Some(2.0), title: None }, &[vec![2.0, 4.0, 6.0, 8.0, 10.0]]), "a left-out origin is allowed");
        assert!(!axis_printed(&Axis { min: Some(0.0), max: Some(10.0), step: Some(1.0), label_step: Some(2.0), title: None }, &[vec![0.0, 2.0, 4.0, 6.0, 8.0]]), "a missing last number is not");
    }

    #[test]
    fn ordered_values_follow_each_generators_documented_order() {
        // Pie sectors clockwise from 12 o'clock, as read; percentages switch the value kind.
        let s = spec("pie-chart", &reading(json!({"values":[{"key":"Red","value":"40%"},{"key":"Green","value":"35%"},{"key":"Blue","value":"25%"}]})));
        assert_eq!((s["data"].clone(), s["values"].clone()), (json!("Red, 40\nGreen, 35\nBlue, 25"), json!("Percents")), "{s}");
        // Venn regions are put in the parameter's order whatever order they were read in.
        let s = spec("venn-diagram", &reading(json!({"values":[{"key":"Neither","value":"21"},{"key":"A and B","value":"9"},{"key":"B only","value":"6"},{"key":"A only","value":"14"}]})));
        assert_eq!((s["counts"].clone(), s["sets"].clone()), (json!("14, 6, 9, 21"), json!("2")), "{s}");
        let three = reading(json!({"values":[{"key":"all three","value":"1"},{"key":"A only","value":"2"},{"key":"B only","value":"3"},{"key":"C only","value":"4"},{"key":"A and B only","value":"5"},{"key":"A and C only","value":"6"},{"key":"B and C only","value":"7"},{"key":"none","value":"8"}]}));
        assert_eq!(spec("venn-diagram", &three)["counts"], json!("2, 3, 4, 5, 6, 7, 1, 8"));
        // A partial set of regions is not guessed into place.
        assert!(spec("venn-diagram", &reading(json!({"values":[{"key":"A only","value":"14"}]}))).get("counts").is_none());
        // A box plot: the five-number summary in the order its label names, plus its number line.
        let s = spec("box-plot", &reading(json!({"axes":{"x":{"min":10,"max":40,"step":1,"label_step":2}},"values":[{"key":"Median","value":"22"},{"key":"min","value":"12"},{"key":"Q1","value":"18"},{"key":"maximum","value":"35"},{"key":"Q3","value":"27"}]})));
        assert_eq!(s, json!({"summary":"12, 18, 22, 27, 35","axis_min":10.0,"axis_max":40.0,"axis_step":1.0,"numbers":"Every 2nd tick","auto":false}), "{s}");
        // A bar chart: categories left to right, and the value axis is y.
        let s = spec("bar-chart", &reading(json!({"axes":{"y":{"min":0,"max":20,"step":5,"label_step":5}},"values":[{"key":"Walk","value":"12"},{"key":"Car","value":"9"}]})));
        assert_eq!((s["data"].clone(), s["scale_max"].clone(), s["scale_step"].clone(), s["scale_auto"].clone()), (json!("Walk, 12\nCar, 9"), json!(20.0), json!(5.0), json!(false)), "{s}");
    }

    #[test]
    fn instrument_readings_fill_the_reading_parameters_and_unit_and_state_their_edge() {
        let one = reading(json!({"readings":[{"value":7.35,"unit":"cm3","edge":"bottom of the meniscus"}]}));
        assert_eq!(spec("volume-reading", &one), json!({"reading":7.35,"unit":"cm³"}));
        assert_eq!(spec("gas-syringe", &one), json!({"volume":7.35,"unit":"cm³"}));
        let two = reading(json!({"readings":[{"value":22.2,"unit":"mL","edge":null},{"value":31.7,"unit":"mL","edge":null}]}));
        assert_eq!(spec("volume-by-displacement", &two), json!({"before":22.2,"after":31.7,"unit":"mL"}));
        assert_eq!(spec("temperature-reading", &reading(json!({"readings":[{"value":-4.5,"unit":"°C"}]}))), json!({"temperature":-4.5,"unit":"Celsius (°C)"}));
        // Out of the instrument's range: left out rather than clamped.
        assert!(starting_spec("mass-reading", true, &reading(json!({"readings":[{"value":5000,"unit":"g"}]}))).is_empty());
        let text = starting_text("volume-reading", true, &one).unwrap();
        assert!(text.contains(r#"{"reading":7.35,"unit":"cm³"}"#) && text.contains("Reading 1 was read at: bottom of the meniscus") && text.contains("nothing is applied unless you send it"), "{text}");
        // Nothing maps: no text at all.
        assert!(starting_text("free-body-diagram", true, &one).is_none());
    }

    #[test]
    fn the_first_turn_names_the_family_and_its_starting_values_without_repeating_an_offered_one() {
        let p = reading(json!({"family":"population_graph","axes":{"x":{"min":0,"max":20,"step":2}}}));
        let (text, family) = first_turn_text(&[], true, &p);
        assert_eq!(family, ["population-growth", "predator-prey"]);
        assert!(text.contains("classed this figure as population_graph") && text.contains("Starting values for population-growth"), "{text}");
        let (text, family) = first_turn_text(&["population-growth"], true, &p);
        assert_eq!(family, ["predator-prey"]);
        assert_eq!(text.matches("Starting values for population-growth").count(), 1);
        let (text, family) = first_turn_text(&[], true, &reading(json!({"readings":[{"value":3.0}]})));
        assert!(text.is_empty() && family.is_empty(), "nothing offered, no family: nothing added");
    }

}
