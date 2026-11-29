//! Probability tree: up to four stages of branches with their probabilities, and the probability
//! of each whole path (the product along it) worked out on the right. The student copy (Show
//! answers off) keeps the tree and leaves the path probabilities as blanks, and can leave the
//! branch probabilities blank too.
use std::collections::BTreeMap;

use num_rational::BigRational;

use crate::figures::chart::{self, INK};
use crate::figures::interact::{Handle, Pt};
use crate::figures::svg::{self, Doc};
use crate::figures::{answers_param, Example, FigureDef, ParamDef, Params, Subject, Value, SHOW_ANSWERS};

const MAX_BRANCHES: usize = 6;
const MAX_LEAVES: usize = 36;

pub fn def() -> FigureDef {
    FigureDef {
        id: "probability-tree",
        subject: Subject::Math,
        title: "Probability tree",
        blurb: "A probability tree of up to four stages with the probability on each branch and the probability of every whole path worked out, or left blank for students.",
        params,
        render,
    }
}

pub fn relevant(fig: &str, key: &str, p: &Params) -> bool {
    match (fig, key) {
        ("probability-tree", BLANK_LABELS) => false,
        ("probability-tree", "second") => true,
        ("probability-tree", "third" | "stage_title_2") => !p.s("second").trim().is_empty(),
        ("probability-tree", "fourth" | "stage_title_3") => ["second", "third"].iter().all(|key| !p.s(key).trim().is_empty()),
        ("probability-tree", "stage_title_4") => ["second", "third", "fourth"].iter().all(|key| !p.s(key).trim().is_empty()),
        _ => true,
    }
}

pub fn examples(id: &str) -> Option<Vec<Example>> {
    let s = |v: &str| Value::S(v.to_string());
    Some(match id {
        "probability-tree" => vec![
            Example { name: "Rain and being late", params: vec![] },
            Example {
                name: "Different second stage",
                params: vec![("first", s("Red 3/5, Blue 2/5")), ("second", s("Red 2/4, Blue 2/4\nRed 3/4, Blue 1/4")), ("title", s("Two draws without replacement"))],
            },
            Example { name: "Three coin flips", params: vec![("first", s("H 1/2, T 1/2")), ("second", s("H 1/2, T 1/2")), ("third", s("H 1/2, T 1/2"))] },
            Example { name: "Blank branches", params: vec![("blank_probs", Value::B(true))] },
        ],
        _ => return None,
    })
}

const BLANK_LABELS: &str = "blank_labels";

const STAGE_TITLE_KEYS: [&str; 4] = ["stage_title_1", "stage_title_2", "stage_title_3", "stage_title_4"];

const LABEL_MODES: &[&str] = &["Show", "Blank", "Hide"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum LabelMode {
    Show,
    Blank,
    Hide,
}

impl LabelMode {
    fn for_param(p: &Params, key: &str) -> Self {
        match p.s(key) {
            "Blank" => Self::Blank,
            "Hide" => Self::Hide,
            _ => Self::Show,
        }
    }
}

fn params() -> Vec<ParamDef> {
    vec![
        ParamDef::text("first", "First stage", "Rain 0.3, Dry 0.7").hint("Separate outcomes with commas. Give a decimal, percent, fraction, or a single letter for an unknown probability, as in Rain x, Dry 0.7. Use _ for a blank probability."),
        ParamDef::long("second", "Second stage", "Late 0.4, On time 0.6\nLate 0.1, On time 0.9").hint("One line is used after every first-stage outcome; give one line per outcome, in order, when they differ"),
        ParamDef::text("third", "Third stage (after every second-stage outcome)", "").hint("Optional"),
        ParamDef::text("fourth", "Fourth stage (after every third-stage outcome)", "").hint("Optional"),
        ParamDef::bool("products", "Work out each path", true),
        ParamDef::bool("fraction_products", "Reduce fractional path probabilities", false)
            .hint("When every branch on a path uses a fraction, display its product in lowest terms."),
        ParamDef::bool("blank_probs", "Leave the branch probabilities blank in the student copy", false),
        ParamDef::choice("outcome_labels", "Outcomes", LABEL_MODES, "Show"),
        ParamDef::choice("path_names", "Path names", LABEL_MODES, "Show"),
        ParamDef::bool("compact_paths", "Join path names without commas", false),
        ParamDef::text("title", "Title", ""),
        ParamDef::text("start_label", "Start label", ""),
        ParamDef::text(STAGE_TITLE_KEYS[0], "Stage 1 title", ""),
        ParamDef::text(STAGE_TITLE_KEYS[1], "Stage 2 title", ""),
        ParamDef::text(STAGE_TITLE_KEYS[2], "Stage 3 title", ""),
        ParamDef::text(STAGE_TITLE_KEYS[3], "Stage 4 title", ""),
        ParamDef::choice("direction", "Direction", &["Left to right", "Top to bottom"], "Left to right"),
        ParamDef::long(BLANK_LABELS, "Individual blanks", ""),
        svg::style_param(),
        svg::label_size_param(),
        answers_param().hint("Off keeps the tree and leaves the path probabilities (and, if ticked, the branch probabilities) blank for students"),
    ]
}

struct Branch {
    name: String,
    text: String,
    p: Option<f64>,
}

fn prob(t: &str) -> Option<f64> {
    let t = t.trim();
    let v = if let Some(x) = t.strip_suffix('%') {
        x.trim().parse::<f64>().ok()? / 100.0
    } else if let Some((a, b)) = t.split_once('/') {
        let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
        if b == 0.0 { return None; }
        a / b
    } else {
        t.parse::<f64>().ok()?
    };
    (v.is_finite() && (0.0..=1.0).contains(&v)).then_some(v)
}

fn branches(line: &str, what: &str) -> Result<Vec<Branch>, String> {
    let mut out = Vec::new();
    for item in line.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (name, p) = item.rsplit_once(char::is_whitespace).ok_or_else(|| format!("{what}: \u{201c}{item}\u{201d} needs an outcome and a probability, like Rain 0.3"))?;
        let value = prob(p);
        let mut chars = p.chars();
        let is_letter = chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none();
        let is_blank = p == "_";
        if value.is_none() && !is_letter && !is_blank {
            return Err(format!("{what}: use 0 to 1 or one letter"));
        }
        let name = name.trim();
        if name.chars().count() > 14 {
            return Err(format!("{what}: \u{201c}{name}\u{201d} is longer than 14 characters"));
        }
        out.push(Branch { name: name.to_string(), text: if is_blank { String::new() } else { p.to_owned() }, p: value });
    }
    if out.is_empty() {
        return Err(format!("{what} needs at least one outcome"));
    }
    if out.len() > MAX_BRANCHES {
        return Err(format!("{what} has more than {MAX_BRANCHES} outcomes"));
    }
    Ok(out)
}

// A branch is identified by its outcome at each stage. The sibling occurrence
// distinguishes repeated outcomes without counting unrelated branches.
type BranchPath = Vec<(String, usize)>;

struct Node {
    label: String,
    p: Option<(String, Option<f64>)>,
    kids: Vec<usize>,
    depth: usize,
    path: BranchPath,
}

struct Tree {
    nodes: Vec<Node>,
    warnings: Vec<String>,
}

impl Tree {
    fn add_branch(&mut self, parent: usize, branch: &Branch) -> usize {
        let parent_node = &self.nodes[parent];
        let occurrence = parent_node.kids.iter()
            .filter(|&&child| self.nodes[child].label == branch.name)
            .count();
        let mut path = parent_node.path.clone();
        path.push((branch.name.clone(), occurrence));
        let child = self.nodes.len();
        self.nodes.push(Node {
            label: branch.name.clone(),
            p: Some((branch.text.clone(), branch.p)),
            kids: Vec::new(),
            depth: parent_node.depth + 1,
            path,
        });
        self.nodes[parent].kids.push(child);
        child
    }
}

fn check_sum(bs: &[Branch], where_: &str, w: &mut Vec<String>) {
    let Some(sum) = bs.iter().map(|b| b.p).sum::<Option<f64>>() else { return; };
    if (sum - 1.0).abs() > 1e-6 {
        let msg = format!("The probabilities {where_} add to {}, not 1", chart::fmt((sum * 10000.0).round() / 10000.0));
        if !w.contains(&msg) {
            w.push(msg);
        }
    }
}

fn build(p: &Params) -> Result<Tree, String> {
    let first = branches(p.s("first"), "First stage")?;
    let lines: Vec<&str> = p.s("second").lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let third_line = p.s("third").trim();
    let mut t = Tree { nodes: vec![Node { label: String::new(), p: None, kids: vec![], depth: 0, path: vec![] }], warnings: vec![] };
    check_sum(&first, "at the first stage", &mut t.warnings);
    let second: Vec<Vec<Branch>> = if lines.is_empty() {
        vec![]
    } else if lines.len() == 1 {
        let b = branches(lines[0], "Second stage")?;
        check_sum(&b, "at the second stage", &mut t.warnings);
        (0..first.len()).map(|_| b.iter().map(|x| Branch { name: x.name.clone(), text: x.text.clone(), p: x.p }).collect()).collect()
    } else if lines.len() == first.len() {
        lines.iter().enumerate().map(|(i, l)| {
            let b = branches(l, "Second stage")?;
            check_sum(&b, &format!("after {}", first[i].name), &mut t.warnings);
            Ok(b)
        }).collect::<Result<_, String>>()?
    } else {
        return Err(format!("Give one second-stage line, or one for each of the {} first-stage outcomes (there are {})", first.len(), lines.len()));
    };
    let third = if third_line.is_empty() || second.is_empty() { None } else { Some(branches(third_line, "Third stage")?) };
    if let Some(b) = &third {
        check_sum(b, "at the third stage", &mut t.warnings);
    }
    let leaf_count = if second.is_empty() { first.len() } else { second.iter().map(|s| s.len() * third.as_ref().map_or(1, Vec::len)).sum() };
    let fourth_line = p.s("fourth").trim();
    let fourth = if third.is_none() || fourth_line.is_empty() {
        None
    } else {
        let branches = branches(fourth_line, "Fourth stage")?;
        check_sum(&branches, "at the fourth stage", &mut t.warnings);
        Some(branches)
    };
    let leaf_count = leaf_count * fourth.as_ref().map_or(1, Vec::len);
    if leaf_count > MAX_LEAVES {
        return Err(format!("That makes {leaf_count} paths; the figure is limited to {MAX_LEAVES}"));
    }
    for (i, b) in first.iter().enumerate() {
        let a = t.add_branch(0, b);
        for b2 in second.get(i).into_iter().flatten() {
            let c = t.add_branch(a, b2);
            for b3 in third.iter().flatten() {
                let e = t.add_branch(c, b3);
                for b4 in fourth.iter().flatten() {
                    t.add_branch(e, b4);
                }
            }
        }
    }
    Ok(t)
}

fn fmt4(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "0" && v > 0.0 { if v > 0.0 { "< 0.0001".into() } else { "0".into() } } else { s.to_string() }
}

#[derive(Clone, Copy)]
enum LabelKind {
    Outcome,
    BranchProbability,
    PathName,
    PathProbability,
}

impl LabelKind {
    fn flag(self) -> u8 {
        1 << self as u8
    }

    fn name(self) -> &'static str {
        match self {
            Self::Outcome => "outcome",
            Self::BranchProbability => "branch probability",
            Self::PathName => "path name",
            Self::PathProbability => "path probability",
        }
    }
}

fn read_blanks(p: &Params) -> BTreeMap<BranchPath, u8> {
    serde_json::from_str::<Vec<(BranchPath, u8)>>(p.s(BLANK_LABELS))
        .unwrap_or_default()
        .into_iter()
        .collect()
}

struct LabelBlanks<'a> {
    by_path: BTreeMap<BranchPath, u8>,
    handles: Option<&'a mut Vec<Handle>>,
}

impl LabelBlanks<'_> {
    fn contains(&self, kind: LabelKind, path: &BranchPath) -> bool {
        self.by_path.get(path).is_some_and(|mask| mask & kind.flag() != 0)
    }

    fn register(&mut self, kind: LabelKind, path: &BranchPath, centre: Pt, size: Pt) -> bool {
        let blank = self.contains(kind, path);
        if let Some(handles) = &mut self.handles {
            let path = path.clone();
            let verb = if blank { "Restore" } else { "Blank" };
            handles.push(Handle::zone(centre, size, &format!("{verb} {}", kind.name()), move |p| {
                let mut by_path = read_blanks(p);
                let mask = by_path.get(&path).copied().unwrap_or(0) ^ kind.flag();
                if mask == 0 {
                    by_path.remove(&path);
                } else {
                    by_path.insert(path.clone(), mask);
                }
                let value = if by_path.is_empty() {
                    String::new()
                } else {
                    serde_json::to_string(&by_path.into_iter().collect::<Vec<_>>()).unwrap_or_default()
                };
                p.set_s(BLANK_LABELS, &value);
            }).with_exact_hit());
        }
        blank
    }
}

pub fn handles(p: &Params) -> Vec<Handle> {
    let mut handles = Vec::new();
    render_with_handles(p, Some(&mut handles));
    handles
}

fn render(p: &Params) -> String {
    render_with_handles(p, None)
}

fn render_with_handles(p: &Params, handles: Option<&mut Vec<Handle>>) -> String {
    let mut blanks = LabelBlanks { by_path: read_blanks(p), handles };
    let print = p.s("style") == "Print";
    let ink = if print { "#000" } else { INK };
    let draw_text = |d: &mut Doc, x, y, size, anchor: &str, label: &str| {
        if print {
            d.text(x, y, size, anchor, label);
        } else {
            chart::text(d, x, y, size, anchor, label);
        }
    };
    let t = match build(p) {
        Ok(t) => t,
        Err(e) if print => {
            let mut d = Doc::new(420.0, 120.0);
            draw_text(&mut d, 210.0, 64.0, 15.0, "middle", &e);
            return d.finish();
        }
        Err(e) => return chart::message(&e),
    };
    let answers = p.b(SHOW_ANSWERS);
    let k = svg::label_factor(p.s("label_size"));
    let fs = 15.0 * k;
    let title = p.s("title").trim();
    let start_label = p.s("start_label").trim();
    let start_width = start_label.chars().count() as f64 * fs;
    let vertical = p.s("direction") == "Top to bottom";
    let n = t.nodes.len();
    let max_depth = t.nodes.iter().map(|x| x.depth).max().unwrap_or(0);
    let tw = |s: &str| s.chars().count() as f64 * fs * 0.56;
    let stage_titles: Vec<_> = STAGE_TITLE_KEYS.iter().take(max_depth)
        .map(|key| p.s(key).trim()).collect();
    let stage_title_size = fs * 0.9;
    let title_width = |label: &str| label.chars().count() as f64 * stage_title_size;
    let widest_stage_title = stage_titles.iter().map(|label| title_width(label)).fold(0.0, f64::max);
    let title_margin = if vertical && widest_stage_title > 0.0 {
        widest_stage_title + 28.0
    } else {
        0.0
    };
    let top = if title.is_empty() { 16.0 } else { 38.0 + fs * 1.3 };
    let top = top + if !vertical && widest_stage_title > 0.0 { fs * 1.8 } else { 0.0 };

    // leaves top to bottom, parents centred over their children
    let mut y = vec![0.0f64; n];
    let mut next = 0.0;
    fn place(t: &Tree, u: usize, y: &mut [f64], next: &mut f64) {
        if t.nodes[u].kids.is_empty() {
            y[u] = *next;
            *next += 1.0;
            return;
        }
        for k in &t.nodes[u].kids {
            place(t, *k, y, next);
        }
        let (a, b) = (t.nodes[u].kids[0], *t.nodes[u].kids.last().unwrap_or(&0));
        y[u] = (y[a] + y[b]) / 2.0;
    }
    place(&t, 0, &mut y, &mut next);
    let leaves: Vec<usize> = (0..n).filter(|i| t.nodes[*i].kids.is_empty() && *i != 0).collect();
    let outcomes = LabelMode::for_param(p, "outcome_labels");
    let outcome_width = |name: &str| match outcomes {
        LabelMode::Show => tw(name),
        LabelMode::Blank => tw(name).max(fs * 1.6),
        LabelMode::Hide => 0.0,
    };
    let label_w: Vec<f64> = (0..=max_depth).map(|dp| {
        t.nodes.iter().filter(|x| x.depth == dp)
            .map(|x| outcome_width(&x.label))
            .fold(0.0, f64::max)
    }).collect();
    let gap = if vertical { (fs * 7.0).max(100.0) } else { 130.0 };
    let mut xs = vec![0.0f64; max_depth + 1];
    let mut x = if vertical {
        top + 8.0 + if start_label.is_empty() { 0.0 } else { fs * 1.65 }
    } else {
        24.0 + if start_label.is_empty() { 0.0 } else { start_width + 14.0 }
    };
    for dp in 0..=max_depth {
        xs[dp] = x;
        x += if vertical {
            gap
        } else {
            let heading_width = stage_titles.get(dp).map_or(0.0, |name| title_width(name));
            label_w[dp] + gap.max(heading_width + 16.0) + if dp == 0 { 0.0 } else { 14.0 }
        };
    }
    let prod_on = p.b("products");
    let path_names = LabelMode::for_param(p, "path_names");
    let path_name_width = |name: &str| match path_names {
        LabelMode::Show => tw(name),
        LabelMode::Blank => tw(name).max(fs * 2.4),
        LabelMode::Hide => 0.0,
    };
    let separator = if p.b("compact_paths") { "" } else { ", " };
    let fraction_products = p.b("fraction_products");
    let path_text = |leaf: usize| -> (String, Option<String>) {
        let mut names = Vec::new();
        let mut prod = Some(1.0);
        let mut exact = fraction_products.then(|| BigRational::from_integer(1.into()));
        let mut cur = leaf;
        loop {
            if let Some((text, pp)) = &t.nodes[cur].p {
                prod = prod.zip(*pp).map(|(a, b)| a * b);
                if let Some(acc) = exact.take() {
                    exact = text.split_once('/')
                        .and_then(|_| text.parse::<BigRational>().ok())
                        .map(|fraction| acc * fraction);
                }
                names.push(t.nodes[cur].label.clone());
            }
            match (0..n).find(|i| t.nodes[*i].kids.contains(&cur)) {
                Some(par) => cur = par,
                None => break,
            }
        }
        names.reverse();
        let value = exact.map(|p| p.to_string()).or_else(|| prod.map(fmt4));
        (names.join(separator), value)
    };
    let paths: Vec<_> = if prod_on {
        leaves.iter().map(|&leaf| (leaf, path_text(leaf))).collect()
    } else {
        Vec::new()
    };
    let tree_right = xs[max_depth] + if vertical { fs } else { label_w[max_depth] } + 16.0;
    let warn_h = t.warnings.len() as f64 * fs * 1.5;
    let (row, w, bottom) = if vertical {
        // Branch labels are placed partway to the next stage. The leaf spacing
        // must account for their closer positions on each sibling fan.
        let chip_width = t.nodes.iter().filter_map(|node| node.p.as_ref())
            .map(|(text, _)| tw(text).max(26.0) + 10.0).fold(36.0, f64::max);
        let outcome_width = label_w.iter().copied().fold(0.0, f64::max);
        let path_width = paths.iter().map(|(_, (name, value))| {
            let result_width = value.as_ref().map_or(fs * 3.6, |text| tw(text));
            path_name_width(name).max(result_width)
        }).fold(0.0, f64::max);
        let row = ((chip_width + fs * 0.5) / 0.52)
            .max(outcome_width.max(path_width) / 0.56 + fs);
        let warning_width = t.warnings.iter()
            .map(|message| (message.chars().count() + "Check: ".len()) as f64 * fs * 0.9 + 48.0)
            .fold(0.0, f64::max);
        let w = (row * next + 32.0 + start_width + title_margin).max(320.0)
            .max(title.chars().count() as f64 * fs * 1.3 + 32.0)
            .max(warning_width);
        let result_rows = if !prod_on { 0.0 } else if path_names == LabelMode::Hide { 1.0 } else { 2.0 };
        (row, w, tree_right + result_rows * fs * 1.65)
    } else {
        let prod_w = if prod_on {
            paths.iter().map(|(_, (names, product))| {
                let result_w = product.as_ref().map_or(fs * 5.0, |value| tw(&format!(" = {value}")));
                // Keep the same canvas width when names are hidden so titles still fit.
                tw(names).max(path_name_width(names)) + result_w
            }).fold(80.0, f64::max) + 20.0
        } else {
            0.0
        };
        let row = (fs * 3.1).max(46.0);
        (row, (tree_right + prod_w + 24.0).max(320.0), top + row * next.max(1.0))
    };
    let mut d = Doc::new(w, bottom + warn_h + 10.0);
    if !title.is_empty() {
        draw_text(&mut d, w / 2.0, 14.0 + fs * 1.3, fs * 1.3, "middle", title);
    }
    for (i, heading) in stage_titles.iter().enumerate() {
        if heading.is_empty() {
            continue;
        }
        let progress = (xs[i] + xs[i + 1]) / 2.0;
        if vertical {
            draw_text(&mut d, 16.0, progress + stage_title_size * 0.35, stage_title_size, "start", heading);
        } else {
            draw_text(&mut d, progress, top - fs * 0.45, stage_title_size, "middle", heading);
        }
    }
    let breadth_origin = if vertical { title_margin + (w - title_margin - row * next) / 2.0 } else { top };
    let breadth_at = |i: usize| breadth_origin + row * (y[i] + 0.5);
    let point = |depth, breadth| if vertical { (breadth, depth) } else { (depth, breadth) };
    let right_edge = |i: usize| {
        let depth = t.nodes[i].depth;
        if i == 0 {
            xs[0] + 4.0
        } else if outcomes == LabelMode::Hide {
            xs[depth]
        } else if vertical {
            xs[depth] + fs * 0.9
        } else {
            xs[depth] + label_w[depth] + 8.0
        }
    };
    let left_edge = |i: usize| xs[t.nodes[i].depth] - if outcomes == LabelMode::Hide {
        0.0
    } else if vertical {
        fs * 0.85
    } else {
        6.0
    };
    let hide_p = !answers && p.b("blank_probs");
    for (i, nd) in t.nodes.iter().enumerate() {
        for c in &nd.kids {
            let a = point(right_edge(i), breadth_at(i));
            let b = point(left_edge(*c), breadth_at(*c));
            d.line(a.0, a.1, b.0, b.1, ink, 1.8);
            if let Some((text, _)) = &t.nodes[*c].p {
                let (mx, my) = (a.0 + (b.0 - a.0) * 0.52, a.1 + (b.1 - a.1) * 0.52);
                let tw2 = tw(text).max(26.0) + 10.0;
                let blank = hide_p || text.is_empty()
                    || blanks.register(LabelKind::BranchProbability, &t.nodes[*c].path, (mx, my), (tw2, fs * 1.4));
                d.rect(mx - tw2 / 2.0, my - fs * 0.7, tw2, fs * 1.4, "#fff", if blank { ink } else { "none" }, 1.2);
                if !blank {
                    draw_text(&mut d, mx, my + fs * 0.35, fs * 0.95, "middle", text);
                }
            }
        }
    }
    let root = point(xs[0] + 2.0, breadth_at(0));
    d.circle(root.0, root.1, 4.5, ink, ink, 1.0);
    if !start_label.is_empty() {
        if vertical {
            draw_text(&mut d, root.0, root.1 - fs * 0.85, fs, "middle", start_label);
        } else {
            draw_text(&mut d, root.0 - 12.0, root.1 + fs * 0.35, fs, "end", start_label);
        }
    }
    let anchor = if vertical { "middle" } else { "start" };
    for (i, nd) in t.nodes.iter().enumerate().skip(1) {
        let (x, y) = point(xs[nd.depth], breadth_at(i));
        let width = outcome_width(&nd.label);
        let centre = if vertical { x } else { x + width / 2.0 };
        let mode = if outcomes == LabelMode::Show
            && blanks.register(LabelKind::Outcome, &nd.path, (centre, y), (width.max(fs), fs * 1.4))
        {
            LabelMode::Blank
        } else {
            outcomes
        };
        match mode {
            LabelMode::Show => draw_text(&mut d, x, y + fs * 0.35, fs, anchor, &nd.label),
            LabelMode::Blank => {
                let width = width.max(fs * 0.9);
                let start = if vertical { x - width / 2.0 } else { x };
                d.line(start, y, start + width, y, ink, 1.2);
            }
            LabelMode::Hide => {}
        }
    }
    if prod_on {
        let px = tree_right + 8.0;
        for (leaf, (names, prod)) in &paths {
            let path = &t.nodes[*leaf].path;
            if vertical {
                let cx = breadth_at(*leaf);
                let name_y = tree_right + fs * 1.35;
                let name_width = path_name_width(names);
                let name_mode = if path_names == LabelMode::Show
                    && blanks.register(LabelKind::PathName, path, (cx, name_y - fs * 0.3), (name_width.max(fs), fs * 1.4))
                {
                    LabelMode::Blank
                } else {
                    path_names
                };
                match name_mode {
                    LabelMode::Show => draw_text(&mut d, cx, name_y, fs * 0.95, "middle", names),
                    LabelMode::Blank => {
                        let half = name_width.max(fs * 0.9) / 2.0;
                        d.line(cx - half, name_y + 2.0, cx + half, name_y + 2.0, ink, 1.0);
                    }
                    LabelMode::Hide => {}
                }
                let value_y = name_y + if path_names == LabelMode::Hide { 0.0 } else { fs * 1.65 };
                let shown_value = prod.as_ref().filter(|value| answers && !blanks.register(
                    LabelKind::PathProbability, path, (cx, value_y - fs * 0.3),
                    (tw(value).max(fs * 3.6), fs * 1.4),
                ));
                if let Some(value) = shown_value {
                    draw_text(&mut d, cx, value_y, fs * 0.95, "middle", value);
                } else {
                    d.line(cx - fs * 1.8, value_y + 2.0, cx + fs * 1.8, value_y + 2.0, ink, 1.0);
                }
                continue;
            }
            let yy = breadth_at(*leaf) + fs * 0.35;
            let name_width = path_name_width(names);
            let name_mode = if path_names == LabelMode::Show
                && blanks.register(LabelKind::PathName, path, (px + name_width / 2.0, yy - fs * 0.3), (name_width.max(fs), fs * 1.4))
            {
                LabelMode::Blank
            } else {
                path_names
            };
            match name_mode {
                LabelMode::Show => draw_text(&mut d, px, yy, fs * 0.95, "start", names),
                LabelMode::Blank => {
                    d.line(px, yy + 2.0, px + name_width.max(fs * 0.9), yy + 2.0, ink, 1.0);
                }
                LabelMode::Hide => {}
            }
            let name_visible = path_names != LabelMode::Hide;
            let after = px + name_width + if name_visible { fs * 0.4 } else { 0.0 };
            let value_x = after + if name_visible { fs * 0.85 } else { 0.0 };
            let value = prod.as_ref().filter(|_| answers).map(|text| (text, tw(text).max(fs * 0.9)));
            let shown_value = value.filter(|&(_, width)| {
                !blanks.register(LabelKind::PathProbability, path,
                    (value_x + width / 2.0, yy - fs * 0.3), (width, fs * 1.4))
            });
            if let Some((value, _)) = shown_value {
                let result = if name_visible { format!("= {value}") } else { value.clone() };
                draw_text(&mut d, after, yy, fs * 0.95, "start", &result);
            } else {
                if name_visible {
                    draw_text(&mut d, after, yy, fs * 0.95, "start", "=");
                }
                let (blank_x, blank_end) = match value {
                    Some((_, width)) => (value_x, value_x + width),
                    None if name_visible => (after + fs, after + fs * 4.6),
                    None => (after, after + fs * 3.6),
                };
                d.line(blank_x, yy + 2.0, blank_end, yy + 2.0, ink, 1.0);
            }
        }
        let divider = if print { "#bdbdbd" } else { "#d1d5db" };
        let a = point(tree_right + 2.0, breadth_origin);
        let b = point(tree_right + 2.0, breadth_origin + row * next);
        d.line(a.0, a.1, b.0, b.1, divider, 1.0);
    }
    for (i, wmsg) in t.warnings.iter().enumerate() {
        draw_text(&mut d, 24.0, bottom + fs * 1.4 * (i as f64 + 1.0), fs * 0.9, "start", &format!("Check: {wmsg}"));
    }
    d.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Params { Params::defaults(&params()) }

    fn size_of(s: &str) -> String { s[s.find("viewBox").unwrap()..].split('"').nth(1).unwrap().to_string() }

    #[test]
    fn probabilities_read_as_decimals_percents_and_fractions() {
        for (t, want) in [("0.3", 0.3), (".3", 0.3), ("30%", 0.3), ("3/10", 0.3), ("1", 1.0), ("0", 0.0), (" 1/3 ", 1.0 / 3.0)] {
            assert!((prob(t).unwrap() - want).abs() < 1e-12, "{t}");
        }
        for t in ["", "x", "1.5", "-0.1", "5/0", "150%", "nan", "inf"] {
            assert!(prob(t).is_none(), "{t:?}");
        }
    }

    #[test]
    fn default_has_four_paths_with_the_right_products() {
        let svg = render(&defaults());
        for t in [">= 0.12<", ">= 0.18<", ">= 0.07<", ">= 0.63<"] {
            assert!(svg.contains(t), "{t}");
        }
        assert!(svg.contains(">Rain, Late<") && svg.contains(">Dry, On time<"));
        assert!(!svg.contains("Check:"), "the defaults add to one");
    }

    #[test]
    fn clicking_each_label_kind_blanks_only_that_label_and_can_restore_it() {
        for direction in ["Left to right", "Top to bottom"] {
            let mut p = defaults();
            p.set_s("direction", direction);
            let baseline = render(&p);
            let product = if direction == "Left to right" { ">= 0.12<" } else { ">0.12<" };
            for (label, text) in [
                ("outcome", ">Rain<"),
                ("branch probability", ">0.3<"),
                ("path name", ">Rain, Late<"),
                ("path probability", product),
            ] {
                let zones = handles(&p);
                assert_eq!(zones.len(), 20);
                let (i, zone) = zones.iter().enumerate()
                    .find(|(_, zone)| zone.tip == format!("Blank {label}")).unwrap();
                assert_eq!(crate::figures::interact::pick(&zones, zone.pos, 1.0), Some(i));
                zone.click.as_ref().unwrap()(&mut p);
                let blank = render(&p);
                assert!(!blank.contains(text), "{direction} {label}");
                assert_eq!(crate::figures::svg_size(&blank), crate::figures::svg_size(&baseline));
                if label != "path probability" {
                    assert!(blank.contains(product));
                }
                let restore = handles(&p).into_iter().find(|zone| zone.tip == format!("Restore {label}")).unwrap();
                restore.click.unwrap()(&mut p);
                assert_eq!(render(&p), baseline);
            }
        }
    }

    #[test]
    fn adding_a_stage_keeps_the_blank_on_the_same_branch() {
        let mut p = defaults();
        let dry_zone = handles(&p).into_iter().filter(|zone| zone.tip == "Blank outcome").nth(3).unwrap();
        dry_zone.click.unwrap()(&mut p);
        assert!(!render(&p).contains(">Dry<"));
        p.set_s("third", "Success 1");
        let deeper_tree = render(&p);
        assert!(!deeper_tree.contains(">Dry<"));
        assert!(deeper_tree.contains(">On time<"));
        let restore = handles(&p).into_iter().find(|zone| zone.tip == "Restore outcome").unwrap();
        restore.click.unwrap()(&mut p);
        assert!(render(&p).contains(">Dry<"));
    }

    #[test]
    fn adjacent_path_labels_are_individually_clickable_in_the_fitted_preview() {
        let mut p = defaults();
        let six = "A 1/6, B 1/6, C 1/6, D 1/6, E 1/6, F 1/6";
        p.set_s("first", six);
        p.set_s("second", six);
        for direction in ["Left to right", "Top to bottom"] {
            p.set_s("direction", direction);
            let size = crate::figures::svg_size(&render(&p));
            let scale = (700.0 / size.0).min(540.0 / size.1);
            let zones = handles(&p);
            for (i, zone) in zones.iter().enumerate().filter(|(_, zone)| zone.tip.starts_with("Blank path")) {
                assert_eq!(crate::figures::interact::pick(&zones, zone.pos, scale), Some(i), "{direction} {}", zone.tip);
            }
        }
    }

    #[test]
    fn all_individual_blanks_survive_normalization_and_a_share_link() {
        let def = def();
        let base = crate::figures::start_params(&def);
        let mut p = base.clone();
        let six = "A 1/6, B 1/6, C 1/6, D 1/6, E 1/6, F 1/6";
        p.set_s("first", six);
        p.set_s("second", six);
        p.set_s("third", "G 1");
        p.set_s("fourth", "H 1");
        let definitions = params();
        let zones = handles(&p);
        assert_eq!(zones.len(), 300);
        for zone in zones {
            zone.click.unwrap()(&mut p);
            p.normalize(&definitions, true);
        }
        assert_eq!(read_blanks(&p).values().map(|mask| mask.count_ones()).sum::<u32>(), 300);
        let link = crate::figures::share::encode(def.id, &p, &base);
        let (_, changed) = crate::figures::share::decode(&link).unwrap();
        let restored = crate::figures::share::link_params(&def, changed, crate::figures::share::version(&link));
        assert_eq!(read_blanks(&restored), read_blanks(&p));
        assert_eq!(render(&restored), render(&p));
    }

    #[test]
    fn each_stage_has_its_own_optional_title() {
        let mut p = defaults();
        p.set_s("first", "H 1/2, T 1/2");
        p.set_s("second", "H 1/2, T 1/2");
        p.set_s("third", "H 1/2, T 1/2");
        p.set_s("fourth", "H 1/2, T 1/2");
        let titles = ["First toss", "Second toss", "Third toss", "Fourth toss"];
        for (key, title) in STAGE_TITLE_KEYS.into_iter().zip(titles) {
            p.set_s(key, title);
        }
        for direction in ["Left to right", "Top to bottom"] {
            p.set_s("direction", direction);
            let svg = render(&p);
            for title in titles {
                assert_eq!(svg.matches(&format!(">{title}<")).count(), 1);
            }
            assert_eq!(svg.matches(">H, H, H, H<").count(), 1);
        }
        p.set_s("fourth", "");
        assert!(!relevant(def().id, STAGE_TITLE_KEYS[3], &p));
        assert!(!render(&p).contains(">Fourth toss<"));
    }

    #[test]
    fn start_label_precedes_the_tree_in_both_directions() {
        let mut p = defaults();
        p.set_s("start_label", "Start here");
        for (direction, anchor, product) in [("Left to right", "end", ">= 0.12<"), ("Top to bottom", "middle", ">0.12<")] {
            p.set_s("direction", direction);
            let svg = render(&p);
            assert!(svg.split("<text ").any(|text| text.contains(&format!("text-anchor=\"{anchor}\"")) && text.contains(">Start here</text>")));
            assert!(svg.contains(product));
        }
    }

    #[test]
    fn vertical_layout_grows_down_and_preserves_all_paths() {
        let mut p = defaults();
        p.set_s("direction", "Top to bottom");
        let svg = render(&p);
        let coordinate = |line: &str, key: &str| -> f64 {
            line.split_once(key).unwrap().1.split('"').next().unwrap().parse().unwrap()
        };
        for line in svg.split("<line ").skip(1).take(6) {
            assert!(coordinate(line, "y1=\"") < coordinate(line, "y2=\""));
        }
        assert!(svg.contains(">Rain, Late<") && svg.contains(">0.12<"));
        assert!(svg.contains(">Dry, On time<") && svg.contains(">0.63<"));
        p.set_s("first", "H 0.3, T 0.5");
        p.set_s("second", "H 0.5, T 0.5");
        let svg = render(&p);
        assert!(svg.contains("Check: The probabilities at the first stage add to 0.8, not 1"));
        let width: f64 = size_of(&svg).split_whitespace().nth(2).unwrap().parse().unwrap();
        assert!(width > 650.0);
    }

    #[test]
    fn path_name_modes_keep_branch_labels_and_path_probabilities_visible() {
        let mut p = defaults();
        p.set_s("title", "Will it rain before the school bus arrives on Monday morning?");
        let shown = render(&p);
        assert!(shown.contains(">Rain, Late<"));
        for (mode, product, additional_blanks) in [("Blank", ">= 0.12<", 4), ("Hide", ">0.12<", 0)] {
            p.set_s("path_names", mode);
            let svg = render(&p);
            assert!(!svg.contains(">Rain, Late<"));
            assert!(svg.contains(">Rain<") && svg.contains(">0.3<") && svg.contains(product));
            assert_eq!(svg.matches("<line ").count(), shown.matches("<line ").count() + additional_blanks);
            if mode == "Hide" {
                assert_eq!(size_of(&svg), size_of(&shown));
            }
        }
    }

    #[test]
    fn outcome_modes_leave_probabilities_and_path_names_visible() {
        let mut p = defaults();
        let shown = render(&p);
        assert!(shown.contains(">Rain<") && shown.contains(">Late<"));
        for mode in ["Blank", "Hide"] {
            p.set_s("outcome_labels", mode);
            let svg = render(&p);
            assert!(!svg.contains(">Rain<") && !svg.contains(">Late<"));
            assert!(svg.contains(">0.3<") && svg.contains(">Rain, Late<") && svg.contains(">= 0.12<"));
            assert_eq!(svg.matches("<line ").count(), shown.matches("<line ").count() + if mode == "Blank" { 6 } else { 0 });
        }
    }

    #[test]
    fn fraction_products_reduce_exactly_and_leave_mixed_paths_in_decimals() {
        let mut p = defaults();
        p.set_s("first", "H 2/4, T 0.5");
        p.set_s("second", "H 3/9, T 6/9");
        assert!(render(&p).contains(">= 0.1667<"));
        p.set_b("fraction_products", true);
        let svg = render(&p);
        assert!(svg.contains(">= 1/6<") && svg.contains(">= 1/3<"));
        assert!(svg.contains(">= 0.1667<") && svg.contains(">= 0.3333<"));
    }

    #[test]
    fn compact_names_keep_the_outcomes_and_path_probabilities() {
        let mut p = defaults();
        p.set_s("first", "H 0.5, T 0.5");
        p.set_s("second", "H 0.5, T 0.5");
        p.set_b("compact_paths", true);
        let svg = render(&p);
        for name in ["HH", "HT", "TH", "TT"] {
            assert!(svg.contains(&format!(">{name}<")));
        }
        assert!(svg.contains(">H<") && svg.contains(">T<") && !svg.contains(">H, T<"));
        assert_eq!(svg.matches(">= 0.25<").count(), 4);
    }

    #[test]
    fn one_missing_probability_blanks_only_its_branch_and_products() {
        let mut p = defaults();
        p.set_s("first", "Group A _, Dry 0.7");
        let svg = render(&p);
        assert!(svg.contains(">Group A<") && !svg.contains(">_<"));
        assert_eq!(svg.matches("stroke-width=\"1.2\"").count(), 6);
        assert_eq!(svg.matches("stroke=\"#111827\" stroke-width=\"1.2\"").count(), 1);
        assert_eq!(svg.matches(">=<").count(), 2);
        assert!(svg.contains(">= 0.07<") && svg.contains(">= 0.63<"));
    }

    #[test]
    fn a_letter_leaves_only_its_path_products_blank() {
        let mut p = defaults();
        p.set_s("first", "Rain x, Dry 0.7");
        let svg = render(&p);
        assert!(svg.contains(">x<"));
        assert!(svg.contains(">Rain, Late<") && svg.contains(">Rain, On time<"));
        assert_eq!(svg.matches(">=<").count(), 2);
        assert!(svg.contains(">= 0.07<") && svg.contains(">= 0.63<"));
        assert!(!svg.contains("Check:"));
    }

    #[test]
    fn a_second_line_for_each_first_outcome_and_a_third_stage() {
        let mut p = defaults();
        p.set_s("first", "Red 3/5, Blue 2/5");
        p.set_s("second", "Red 2/4, Blue 2/4\nRed 3/4, Blue 1/4");
        let svg = render(&p);
        assert!(svg.contains(">= 0.3<") && svg.contains(">= 0.1<"), "3/5 x 2/4 and 2/5 x 1/4");
        p.set_s("third", "H 1/2, T 1/2");
        assert_eq!(render(&p).matches(">= 0.").count() + render(&p).matches(">= 1<").count() >= 8, true);
        let b = build(&p).unwrap();
        assert_eq!(b.nodes.iter().filter(|n| n.kids.is_empty() && n.depth == 3).count(), 8);
    }

    #[test]
    fn fourth_stage_extends_each_existing_path() {
        let mut p = defaults();
        p.set_s("first", "H 1/2, T 1/2");
        p.set_s("second", "H 1/2, T 1/2");
        p.set_s("fourth", "H 1/2, T 1/2");
        assert!(!relevant(def().id, "fourth", &p));
        assert_eq!(render(&p).matches(">= 0.25<").count(), 4);
        p.set_s("third", "H 1/2, T 1/2");
        assert!(relevant(def().id, "fourth", &p));
        let svg = render(&p);
        assert_eq!(svg.matches(">= 0.0625<").count(), 16);
        assert!(svg.contains(">H, H, H, H<") && svg.contains(">T, T, T, T<"));
        p.set_b(SHOW_ANSWERS, false);
        let student = render(&p);
        assert!(!student.contains("0.0625") && student.contains(">H, H, H, H<"));
        assert_eq!(size_of(&student), size_of(&svg));
    }

    #[test]
    fn two_die_rolls_show_all_thirty_six_paths() {
        let mut p = defaults();
        let die = "1 1/6, 2 1/6, 3 1/6, 4 1/6, 5 1/6, 6 1/6";
        p.set_s("first", die);
        p.set_s("second", die);
        let svg = render(&p);
        assert_eq!(svg.matches(">= 0.0278<").count(), 36);
        assert!(svg.contains(">1, 1<") && svg.contains(">6, 6<"));
        assert!(!svg.contains("Check:"));
        p.set_s("third", "H 1/2, T 1/2");
        assert!(render(&p).contains("That makes 72 paths; the figure is limited to 36"));
    }

    #[test]
    fn mistakes_are_explained_and_sums_are_checked() {
        for (first, second, needle) in [
            ("", "", "at least one"),
            ("Rain", "", "needs an outcome and a probability"),
            ("Rain 2", "", "use 0 to 1 or one letter"),
            ("A 1/2, B 1/2", "x 1/2\ny 1/2\nz 1/2", "one second-stage line"),
            ("A 0.5, B 0.5, C 0, D 0, E 0, F 0, G 0", "", "more than 6"),
            ("averyveryverylongname 1", "", "longer than 14"),
        ] {
            let mut p = defaults();
            p.set_s("first", first);
            p.set_s("second", second);
            assert!(render(&p).contains(needle), "{first:?} {second:?}");
        }
        let mut p = defaults();
        p.set_s("first", "A 0.3, B 0.5");
        assert!(render(&p).contains("add to 0.8, not 1"));
        p.set_s("first", "A 1/5, B 1/5, C 1/5, D 1/5, E 1/5");
        p.set_s("second", "x 1/5, y 1/5, z 1/5, u 1/5, v 1/5");
        p.set_s("third", "p 1/2, q 1/2");
        assert!(render(&p).contains("limited to 36"));
    }

    #[test]
    fn student_copy_blanks_the_products_and_optionally_the_branches() {
        let def = def();
        let (student, key) = crate::figures::answer_pair(&def, &defaults()).unwrap();
        assert!(key.contains(">= 0.12<") && !student.contains(">= 0.12<") && student.contains(">0.3<"));
        assert_eq!(size_of(&student), size_of(&key));
        let mut p = defaults();
        p.set_b("blank_probs", true);
        let (student, key) = crate::figures::answer_pair(&def, &p).unwrap();
        assert!(!student.contains(">0.3<") && key.contains(">0.3<"));
        assert_eq!(size_of(&student), size_of(&key));
    }

    #[test]
    fn print_style_is_grey() {
        let mut p = defaults();
        p.set_s("style", "Print");
        let png = crate::figures::to_png(&render(&p), 1.0).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert!(img.pixels().all(|px| px[0] == px[1] && px[1] == px[2]));
    }

    #[test]
    fn examples_render_and_hostile_input_is_safe() {
        for ex in examples("probability-tree").unwrap() {
            let mut p = defaults();
            for (k, v) in &ex.params {
                match v {
                    Value::S(s) => p.set_s(k, s),
                    Value::B(b) => p.set_b(k, *b),
                    _ => {}
                }
            }
            let svg = render(&p);
            assert!(svg.contains("<line") && !svg.contains("NaN"), "{}", ex.name);
        }
        for text in ["", "\u{0}", "a 1", "a 1/0", "a nan, b inf", ",,,", "x 0.5, y 0.5\nz 1", "a 1e-300, b 1"] {
            for third in ["", "t 1"] {
                for answers in [true, false] {
                    let mut p = defaults();
                    p.set_s("first", text);
                    p.set_s("second", text);
                    p.set_s("third", third);
                    p.set_b(SHOW_ANSWERS, answers);
                    let svg = render(&p);
                    assert!(svg.starts_with("<svg") && svg.ends_with("</svg>") && !svg.contains("NaN"), "{text:?}");
                }
            }
        }
    }
}
