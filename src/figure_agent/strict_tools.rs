//! `CHEAPIMPORT_STRICT_TOOLS=1`: stricter and more informative figure-tool replies.
//!
//! - [`param_issues`]: a render or finish whose parameters include an unknown key, a value of the
//!   wrong type, a number outside its range or text that is not one of its choices is NOT
//!   rendered (today the generator clamps, ignores or keeps a default and only warns). The reply
//!   ([`params_refusal`]) names each offending parameter, its valid range or choices, and the
//!   nearest valid value.
//! - [`repeat_refusal`]: a render or finish whose generator and parameters (after the opening
//!   state fills in everything left out) equal a spec the reviewer already rejected in this
//!   figure's run is refused, quoting the reviewer's reasons.
//! - [`render_echo`]: after each successful render, a short plain-language account of what the
//!   drawing shows, read from its SVG: rows and columns of numbers (axis numbers), every other
//!   text with its position on the canvas, and counts of marks (dots, filled boxes, sloped or
//!   curved lines, filled curved regions). It is generic: no generator has its own prose.
//!
//! With the flag off none of this runs and the figure agent's replies are unchanged.

use serde_json::Value as Json;

use crate::figures::{Kind, ParamDef, Value};

/// Longest text a single-line text parameter keeps (see `Params::normalize`).
const TEXT_MAX_CHARS: usize = 500;

/// The parameter problems that make a render refuse, one line each. Empty when every supplied
/// value would be applied exactly as sent. A `null` value counts as left out, as in the native
/// tool schema, and values of a kind the renderer converts without loss (a number or list sent
/// to a text field) are accepted as today.
pub(crate) fn param_issues(defs: &[ParamDef], over: &Json) -> Vec<String> {
    let Some(obj) = over.as_object() else {
        return if over.is_null() { Vec::new() } else { vec!["params must be a JSON object of parameter keys and values".to_string()] };
    };
    let mut issues = Vec::new();
    for (k, v) in obj {
        if v.is_null() { continue; }
        let Some(def) = defs.iter().find(|d| d.key == k) else {
            issues.push(format!("{k:?} is not a parameter of this generator; {}", nearest_key(k, defs)));
            continue;
        };
        if let Some(problem) = value_issue(def, v) {
            issues.push(format!("{k:?} ({}): {problem}", def.label));
        }
    }
    issues
}

/// Numbers sent to a text or choice parameter, written as the text the renderer reads them as
/// (`3` becomes `"3"`), so an accepted value is not reported back as "out of range or not an
/// option" after the render.
pub(crate) fn numbers_as_text(defs: &[ParamDef], params: &mut Json) {
    let Some(obj) = params.as_object_mut() else { return };
    for (k, v) in obj.iter_mut() {
        if let (Some(def), Json::Number(n)) = (defs.iter().find(|d| d.key == k), &*v) {
            if matches!(def.default, Value::S(_)) { *v = Json::String(n.to_string()); }
        }
    }
}

/// The text form `build_params` gives a value sent to a text-like parameter, when it converts it.
fn as_text(def: &ParamDef, v: &Json) -> Option<String> {
    match v {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        Json::Array(a) => Some(a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect::<Vec<_>>().join(", ")),
        Json::Object(_) if matches!(def.kind, Kind::Long) => Some(v.to_string()),
        _ => None,
    }
}

fn fmt_num(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 { format!("{}", x as i64) } else { format!("{}", (x * 1e9).round() / 1e9) }
}

fn value_issue(def: &ParamDef, v: &Json) -> Option<String> {
    match (&def.kind, &def.default) {
        (Kind::Float { min, max, .. }, Value::F(_) | Value::I(_)) => {
            let Some(x) = v.as_f64() else { return Some(not_a_number(v, &format!("{}..{}", fmt_num(*min), fmt_num(*max)))) };
            (x < *min || x > *max).then(|| format!("{} is outside its range {}..{}; nearest valid value {}", fmt_num(x), fmt_num(*min), fmt_num(*max), fmt_num(x.clamp(*min, *max))))
        }
        (Kind::Int { min, max }, Value::I(_) | Value::F(_)) => {
            let Some(x) = v.as_f64() else { return Some(not_a_number(v, &format!("whole numbers {min}..{max}"))) };
            let near = (x.round() as i64).clamp(*min, *max);
            if x.fract() != 0.0 {
                Some(format!("{} is not a whole number; it takes whole numbers {min}..{max}; nearest valid value {near}", fmt_num(x)))
            } else if x < *min as f64 || x > *max as f64 {
                Some(format!("{} is outside its range {min}..{max}; nearest valid value {near}", fmt_num(x)))
            } else { None }
        }
        (Kind::Bool, Value::B(_)) => (!v.is_boolean()).then(|| {
            let hint = match v { Json::String(s) if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") => format!("; send {} without quotes", s.to_lowercase()), _ => String::new() };
            format!("{v} is not true or false{hint}")
        }),
        (Kind::Choice(opts), Value::S(_)) => {
            let Some(asked) = as_text(def, v) else { return Some(format!("{v} is not one of its choices ({})", opts.join(" | "))) };
            if opts.contains(&asked.as_str()) { return None; }
            Some(format!("{asked:?} is not one of its choices ({}); {}", opts.join(" | "), nearest_choice(&asked, opts)))
        }
        (Kind::Text, Value::S(_)) => match as_text(def, v) {
            Some(s) if s.chars().count() > TEXT_MAX_CHARS => Some(format!("the text is {} characters long; this field keeps at most {TEXT_MAX_CHARS}", s.chars().count())),
            Some(_) => None,
            None => Some(format!("{v} is not text")),
        },
        (Kind::Long | Kind::List | Kind::Data { .. } | Kind::Color(_), Value::S(_)) => as_text(def, v).is_none().then(|| format!("{v} is not text")),
        // A parameter whose stored type differs from its control: accept what build_params takes.
        _ => None,
    }
}

fn not_a_number(v: &Json, range: &str) -> String {
    match v {
        Json::String(s) if s.trim().parse::<f64>().is_ok() => format!("{s:?} is text; send it as a JSON number ({range})"),
        _ => format!("{v} is not a number; it takes {range}"),
    }
}

/// Edit distance between two short strings, case-insensitive.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().collect(), b.to_lowercase().chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// "closest key: ..." for an unknown key, by label or spelling, else a pointer to get_figure.
fn nearest_key(asked: &str, defs: &[ParamDef]) -> String {
    let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    if let Some(d) = defs.iter().find(|d| plain(d.label) == plain(asked)) {
        return format!("closest key: {:?} (labelled {:?})", d.key, d.label);
    }
    let best = defs.iter().map(|d| (distance(asked, d.key), d.key)).min();
    match best {
        Some((dist, key)) if dist <= (asked.chars().count() / 3).max(2) => format!("closest key: {key:?}"),
        _ => "use only the keys get_figure lists".to_string(),
    }
}

/// A choice with its number taken out: "Every 3rd tick" -> ("every # tick", Some(3)).
fn template(s: &str) -> (String, Option<f64>) {
    let lower = s.to_lowercase();
    let mut out = String::new();
    let mut num: Option<f64> = None;
    let mut chars = lower.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() && num.is_none() {
            let mut digits = c.to_string();
            while let Some(d) = chars.peek().copied().filter(|d| d.is_ascii_digit() || *d == '.') { digits.push(d); chars.next(); }
            // An ordinal suffix belongs to the number.
            let rest: String = chars.clone().take(2).collect();
            if ["st", "nd", "rd", "th"].contains(&rest.as_str()) { chars.next(); chars.next(); }
            num = digits.parse().ok();
            out.push('#');
        } else {
            out.push(c);
        }
    }
    (out.split_whitespace().collect::<Vec<_>>().join(" "), num)
}

/// The nearest valid choice for text that is not one, as "nearest valid choice: ..." or a plain
/// statement that none is close. Numbered choices ("Every 2nd tick") are compared by number, so an
/// unlisted step names the listed steps on either side of it.
pub(crate) fn nearest_choice(asked: &str, opts: &[&str]) -> String {
    let squash = |s: &str| s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(o) = opts.iter().find(|o| squash(o) == squash(asked)) {
        return format!("nearest valid choice: {o:?} (choices are case- and spelling-exact)");
    }
    let (want, n) = template(asked);
    if let Some(n) = n {
        // Options with the same wording around a number; an option without the number reads as 1
        // ("Every tick" is "Every 1st tick").
        let numbered: Vec<(f64, &str)> = opts.iter().filter_map(|o| {
            let (t, m) = template(o);
            if t == want { m.map(|m| (m, *o)) } else if squash(o) == want.replace("# ", "").replace(" #", "") { Some((1.0, *o)) } else { None }
        }).collect();
        if !numbered.is_empty() {
            let best = numbered.iter().map(|(m, _)| (m - n).abs()).fold(f64::INFINITY, f64::min);
            let near: Vec<String> = numbered.iter().filter(|(m, _)| ((m - n).abs() - best).abs() < 1e-9).map(|(_, o)| format!("{o:?}")).collect();
            return format!("no choice has {}; nearest valid choice: {}. If the source needs the unlisted one, this generator cannot draw it", fmt_num(n), near.join(" or "));
        }
    }
    let close = opts.iter().map(|o| (distance(asked, o), *o)).filter(|(d, o)| *d * 10 <= o.chars().count().max(asked.chars().count()) * 4).min();
    match close {
        Some((_, o)) => format!("nearest valid choice: {o:?}"),
        None => match opts.iter().find(|o| { let (a, b) = (squash(o), squash(asked)); a.contains(&b) || b.contains(&a) }) {
            Some(o) => format!("nearest valid choice: {o:?}"),
            None => "no choice is close; pick the one that matches the source, or this generator cannot draw it".to_string(),
        },
    }
}

/// The reply to a render or finish refused for its parameter values.
pub(crate) fn params_refusal(id: &str, issues: &[String]) -> String {
    let mut t = format!("Not rendered: {} parameter value{} outside what {id} accepts. Nothing was clamped, rounded or replaced for you:", issues.len(), if issues.len() == 1 { " is" } else { "s are" });
    for i in issues { t.push_str(&format!("\n- {i}")); }
    t.push_str("\nSend the call again with valid values. If no valid value can show what the source shows, this generator cannot reproduce it: use another generator or decline with that reason.");
    t
}

/// The reply to a render or finish of a spec the reviewer already rejected.
pub(crate) fn repeat_refusal(id: &str, problems: &[String]) -> String {
    let why = if problems.is_empty() { "it does not match the source".to_string() } else { problems.join("; ") };
    format!("Not rendered: this exact {id} spec (the same generator and the same parameter values once defaults are filled in) was already drawn in an earlier attempt, and the reviewer rejected it for: {why}. Sending it again cannot pass. Change the parameters that cause those problems, switch to another generator, or decline with the reason.")
}

// ---------- what a render shows ----------

/// One drawn text: its string and its bounding box on the canvas.
struct Txt { s: String, x0: f32, y0: f32, x1: f32, y1: f32 }
impl Txt {
    fn cx(&self) -> f32 { (self.x0 + self.x1) / 2.0 }
    fn cy(&self) -> f32 { (self.y0 + self.y1) / 2.0 }
}

#[derive(Default)]
struct Marks { round: usize, boxes: usize, regions: usize, curves: usize, curve_colours: Vec<(u8, u8, u8)> }

fn colour(p: &resvg::usvg::Paint) -> Option<(u8, u8, u8)> {
    match p { resvg::usvg::Paint::Color(c) => Some((c.red, c.green, c.blue)), _ => None }
}
fn whiteish(c: (u8, u8, u8)) -> bool { c.0 >= 245 && c.1 >= 245 && c.2 >= 245 }

fn walk(g: &resvg::usvg::Group, size: (f32, f32), texts: &mut Vec<Txt>, marks: &mut Marks) {
    use resvg::usvg::{Node, tiny_skia_path::PathSegment};
    for node in g.children() {
        match node {
            Node::Group(g) => walk(g, size, texts, marks),
            Node::Text(t) => {
                let s = t.chunks().iter().map(|c| c.text().to_string()).collect::<Vec<_>>().join(" ");
                let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
                let b = t.abs_bounding_box();
                if !s.is_empty() { texts.push(Txt { s, x0: b.left(), y0: b.top(), x1: b.right(), y1: b.bottom() }); }
            }
            Node::Path(p) if p.is_visible() => {
                let ts = p.abs_transform();
                let (mut moves, mut lines, mut curves, mut closed, mut slanted, mut slant_len) = (0, 0, 0, false, false, 0.0f32);
                let mut last = resvg::usvg::tiny_skia_path::Point::zero();
                let map = |mut pt: resvg::usvg::tiny_skia_path::Point| { ts.map_point(&mut pt); pt };
                for seg in p.data().segments() {
                    match seg {
                        PathSegment::MoveTo(a) => { moves += 1; last = map(a); }
                        PathSegment::LineTo(a) => {
                            lines += 1;
                            let a = map(a);
                            let (dx, dy) = ((a.x - last.x).abs(), (a.y - last.y).abs());
                            // Neither horizontal nor vertical (a gridline or tick is one of those).
                            if dx.min(dy) > 0.05 * dx.max(dy) && dx.max(dy) > 0.01 {
                                slanted = true;
                                slant_len += dx.hypot(dy);
                            }
                            last = a;
                        }
                        PathSegment::QuadTo(_, a) | PathSegment::CubicTo(_, _, a) => { curves += 1; slanted = true; last = map(a); }
                        PathSegment::Close => closed = true,
                    }
                }
                let b = p.abs_bounding_box();
                let (w, h) = (b.width(), b.height());
                let fill = p.fill().filter(|f| f.opacity().get() > 0.0).and_then(|f| colour(f.paint()));
                let stroke = p.stroke().filter(|s| s.opacity().get() > 0.0).and_then(|s| colour(s.paint()));
                let inked_fill = fill.is_some_and(|c| !whiteish(c));
                if closed && curves > 0 && (w - h).abs() <= (0.12 * w).max(1.5) && (2.0..=60.0).contains(&w) && (fill.is_some() || stroke.is_some()) {
                    marks.round += 1;
                } else if closed && curves == 0 && (3..=4).contains(&lines) && !slanted && inked_fill && w >= 3.0 && h >= 3.0 && !(w >= 0.95 * size.0 && h >= 0.95 * size.1) {
                    marks.boxes += 1;
                } else if closed && curves > 0 && inked_fill && w * h >= 200.0 {
                    marks.regions += 1;
                } else if !closed && moves == 1 && ((lines + curves >= 4 && slanted) || slant_len >= 0.15 * size.0.min(size.1)) && stroke.is_some() {
                    marks.curves += 1;
                    let c = stroke.unwrap();
                    if !marks.curve_colours.contains(&c) { marks.curve_colours.push(c); }
                }
            }
            _ => {}
        }
    }
}

/// A printed number, read the way it is printed: a Unicode minus is a minus, and a comma
/// between digit groups is a thousands separator.
fn number(s: &str) -> Option<f64> {
    let t = s.trim().replace('\u{2212}', "-");
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | ',')) || !t.chars().any(|c| c.is_ascii_digit()) { return None; }
    if t.contains(',') && !t.split(',').skip(1).all(|g| g.len() == 3 && g.chars().take(3).all(|c| c.is_ascii_digit())) { return None; }
    t.replace(',', "").parse().ok()
}

/// "0, 2, 4, 6" (long lists shortened in the middle) and the even spacing, if any.
fn list_numbers(texts: &[&Txt]) -> String {
    let shown: Vec<&str> = texts.iter().map(|t| t.s.as_str()).collect();
    let body = if shown.len() > 12 { format!("{}, ..., {}", shown[..6].join(", "), shown[shown.len() - 3..].join(", ")) } else { shown.join(", ") };
    let values: Vec<f64> = texts.iter().filter_map(|t| number(&t.s)).collect();
    let steps: Vec<f64> = values.windows(2).map(|w| w[1] - w[0]).collect();
    let even = steps.first().filter(|s| s.abs() > 1e-12 && steps.iter().all(|x| (x - *s).abs() <= 1e-9 * s.abs().max(1.0)));
    let even = even.map(|s| format!(", evenly every {}", fmt_num(s.abs()))).unwrap_or_default();
    format!("{body} ({} numbers{even})", shown.len())
}

/// Words for where a point sits on the canvas, on a 5 x 5 grid: top, upper, middle, lower or
/// bottom, then far left, left, centre, right or far right ("upper right"; the middle cell is
/// "centre").
fn place(x: f32, y: f32, size: (f32, f32)) -> String {
    let bin = |v: f32, n: f32| ((v / n.max(1.0)) * 5.0).floor().clamp(0.0, 4.0) as usize;
    let row = ["top", "upper", "middle", "lower", "bottom"][bin(y, size.1)];
    let col = ["far left", "left", "centre", "right", "far right"][bin(x, size.0)];
    match (row, col) { ("middle", "centre") => "centre".to_string(), (r, c) => format!("{r} {c}") }
}

/// Most characters the "other text" line may take before it is cut short.
const ECHO_TEXT_CHARS: usize = 900;

/// What a render shows, read from its SVG (see the module comment). Empty when the SVG cannot
/// be read.
/// The drawn texts of an SVG (a text drawn twice in the same place, such as a white halo under
/// the ink copy, counted once), its marks and its canvas size.
fn read_svg(svg: &str) -> Option<(Vec<Txt>, Marks, (f32, f32))> {
    let mut opt = resvg::usvg::Options::default();
    opt.fontdb = crate::figures::fontdb();
    let tree = resvg::usvg::Tree::from_str(svg, &opt).ok()?;
    let size = (tree.size().width(), tree.size().height());
    let (mut texts, mut marks) = (Vec::new(), Marks::default());
    walk(tree.root(), size, &mut texts, &mut marks);
    let mut unique: Vec<Txt> = Vec::new();
    for t in texts {
        if !unique.iter().any(|u| u.s == t.s && (u.cx() - t.cx()).abs() <= 2.0 && (u.cy() - t.cy()).abs() <= 2.0) { unique.push(t); }
    }
    Some((unique, marks, size))
}

/// Rows of at least three printed numbers that share a baseline (left to right), then columns
/// that share a right edge or a centre (bottom to top), as indexes into `texts`; and which texts
/// they used.
fn number_groups(texts: &[Txt]) -> (Vec<Vec<usize>>, Vec<Vec<usize>>, Vec<bool>) {
    let mut used = vec![false; texts.len()];
    let nums: Vec<usize> = (0..texts.len()).filter(|&i| number(&texts[i].s).is_some()).collect();
    let group = |key: &dyn Fn(&Txt) -> f32, min: usize, used: &mut Vec<bool>| -> Vec<Vec<usize>> {
        let mut free: Vec<usize> = nums.iter().copied().filter(|&i| !used[i]).collect();
        free.sort_by(|&a, &b| key(&texts[a]).total_cmp(&key(&texts[b])));
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for i in free {
            match groups.last_mut() {
                Some(g) if (key(&texts[i]) - key(&texts[g[0]])).abs() <= 3.0 => g.push(i),
                _ => groups.push(vec![i]),
            }
        }
        let keep: Vec<Vec<usize>> = groups.into_iter().filter(|g| g.len() >= min).collect();
        for g in &keep { for &i in g { used[i] = true; } }
        keep
    };
    let mut rows = group(&|t: &Txt| t.cy(), 3, &mut used);
    for row in rows.iter_mut() { row.sort_by(|&a, &b| texts[a].cx().total_cmp(&texts[b].cx())); }
    let mut cols = group(&|t: &Txt| t.x1, 3, &mut used);
    cols.extend(group(&|t: &Txt| t.cx(), 3, &mut used));
    for col in cols.iter_mut() { col.sort_by(|&a, &b| texts[b].cy().total_cmp(&texts[a].cy())); }
    (rows, cols, used)
}

/// The printed numbers of an SVG in rows (left to right) and columns (bottom to top), grouped
/// as [`render_echo`] reports them; `None` when the SVG cannot be read.
pub(crate) fn number_lines(svg: &str) -> Option<(Vec<Vec<f64>>, Vec<Vec<f64>>)> {
    let (texts, _, _) = read_svg(svg)?;
    let (rows, cols, _) = number_groups(&texts);
    let values = |g: Vec<Vec<usize>>| g.into_iter().map(|l| l.iter().filter_map(|&i| number(&texts[i].s)).collect()).collect();
    Some((values(rows), values(cols)))
}

pub(crate) fn render_echo(svg: &str) -> String {
    let Some((texts, marks, size)) = read_svg(svg) else { return String::new() };
    let (rows, cols, used) = number_groups(&texts);
    let mut lines = Vec::new();
    for row in rows.into_iter().take(4) {
        let refs: Vec<&Txt> = row.iter().map(|&i| &texts[i]).collect();
        lines.push(format!("- Numbers in a row ({}, left to right): {}", place(refs[0].cx(), refs[0].cy(), size), list_numbers(&refs)));
    }
    for col in cols.into_iter().take(4) {
        let refs: Vec<&Txt> = col.iter().map(|&i| &texts[i]).collect();
        lines.push(format!("- Numbers in a column ({}, bottom to top): {}", place(refs[0].cx(), refs[0].cy(), size), list_numbers(&refs)));
    }

    // Every other text in reading order, with where it sits.
    let mut rest: Vec<&Txt> = texts.iter().enumerate().filter(|(i, _)| !used[*i]).map(|(_, t)| t).collect();
    let band = (size.1 / 24.0).max(1.0);
    rest.sort_by(|a, b| ((a.cy() / band).floor(), a.cx()).partial_cmp(&((b.cy() / band).floor(), b.cx())).unwrap_or(std::cmp::Ordering::Equal));
    if rest.is_empty() {
        lines.push("- No other text is drawn.".to_string());
    } else {
        let mut s = String::new();
        let mut shown = 0;
        for t in &rest {
            let item = format!("{:?} ({})", t.s, place(t.cx(), t.cy(), size));
            if s.chars().count() + item.chars().count() > ECHO_TEXT_CHARS { break; }
            if !s.is_empty() { s.push_str("; "); }
            s.push_str(&item);
            shown += 1;
        }
        let more = if shown < rest.len() { format!("; ... and {} more", rest.len() - shown) } else { String::new() };
        lines.push(format!("- Other text, top to bottom then left to right ({} item{}): {s}{more}", rest.len(), if rest.len() == 1 { "" } else { "s" }));
    }

    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut m = Vec::new();
    if marks.round > 0 { m.push(plural(marks.round, "round dot or circle", "round dots or circles")); }
    if marks.boxes > 0 { m.push(format!("{} (bars, boxes, bands or key swatches)", plural(marks.boxes, "filled rectangle", "filled rectangles"))); }
    if marks.curves > 0 { m.push(format!("{} ({})", plural(marks.curves, "sloped or curved line", "sloped or curved lines"), plural(marks.curve_colours.len(), "colour", "colours"))); }
    if marks.regions > 0 { m.push(format!("{} (sectors or shaded areas)", plural(marks.regions, "filled curved region", "filled curved regions"))); }
    if !m.is_empty() { lines.push(format!("- Marks (approximate counts): {}", m.join("; "))); }

    format!("What this render shows, read from its drawing (canvas {:.0} x {:.0}); compare each item with the source before finishing:\n{}", size.0, size.1, lines.join("\n"))
}
