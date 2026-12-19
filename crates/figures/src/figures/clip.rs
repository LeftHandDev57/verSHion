//! Canvas-edge clipping: drawn ink that runs past the edge of a figure's visible canvas.
//!
//! [`find`] lays the SVG out with usvg (the same fonts and serif stack as [`super::to_png`]) and
//! takes every visible inked element's bounding box in canvas coordinates, with all transforms
//! applied:
//! - a text: its laid-out box (advances, ascent and descent) cut to its glyph outlines' box, so a
//!   text counts as cut on a side only when both its layout and its actual glyph ink pass that
//!   edge (font ascent above a heading at the top of the canvas is not ink; rotated text works
//!   the same in every direction);
//! - a path or shape: its geometry (the centreline of a stroke), so a stroke whose centre runs
//!   along the edge (half its width bleeding past, as a full-width band's outline does) is the
//!   author's bleed, not a cut, while a shape or line that itself crosses the edge is;
//! - an image: its box.
//! A box inside a group with a `clip-path` is first cut to that clip region, so ink an author
//! clips on purpose (a plot frame, a magnifier) is judged only by what the clip leaves. Anything
//! that still reaches more than [`TOLERANCE`] px past the canvas (the root `width` x `height`) is
//! reported with the edges it crosses and by how far. White ink (backgrounds, text halos) and
//! fully transparent ink are not counted.
//!
//! Used by `CHEAPIMPORT_CLIP_CHECK` (see `crate::figure_agent`); nothing here runs without it.

use resvg::usvg::{self, Node, Transform};

/// Ink may reach this far past an edge (canvas px) before it counts as cut. A one-pixel stroke
/// centred on the canvas edge reaches exactly 0.5 px past it and is not cut.
pub const TOLERANCE: f32 = 0.5;

/// An axis-aligned box in canvas px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bx { pub l: f32, pub t: f32, pub r: f32, pub b: f32 }

impl Bx {
    fn from_rect(r: usvg::Rect) -> Self { Self { l: r.left(), t: r.top(), r: r.right(), b: r.bottom() } }
    fn intersect(&self, o: &Bx) -> Option<Bx> {
        let b = Bx { l: self.l.max(o.l), t: self.t.max(o.t), r: self.r.min(o.r), b: self.b.min(o.b) };
        (b.l <= b.r && b.t <= b.b).then_some(b)
    }
    fn union(&self, o: &Bx) -> Bx { Bx { l: self.l.min(o.l), t: self.t.min(o.t), r: self.r.max(o.r), b: self.b.max(o.b) } }
}

/// A canvas edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Edge { Left, Right, Top, Bottom }

impl Edge {
    pub fn name(self) -> &'static str {
        match self { Edge::Left => "left", Edge::Right => "right", Edge::Top => "top", Edge::Bottom => "bottom" }
    }
}

/// One drawn element that runs past the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// What it is: `text '30 N'`, or a kind of mark with where it sits.
    pub what: String,
    /// Its text, when it is a text.
    pub text: Option<String>,
    /// Each edge it crosses and how far past it the ink reaches (px, more than [`TOLERANCE`]).
    pub edges: Vec<(Edge, f32)>,
    /// Its box in canvas px.
    pub bbox: Bx,
}

/// What [`find`] read from an SVG.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// The canvas (root width x height) in px.
    pub canvas: (f32, f32),
    pub cuts: Vec<Cut>,
}

impl Report {
    pub fn is_clipped(&self) -> bool { !self.cuts.is_empty() }
    /// The furthest any ink reaches past each edge, as (left, right, top, bottom); 0 for an edge
    /// nothing crosses.
    pub fn overflow(&self) -> [f32; 4] {
        let mut o = [0.0f32; 4];
        for c in &self.cuts {
            for &(e, d) in &c.edges {
                let i = match e { Edge::Left => 0, Edge::Right => 1, Edge::Top => 2, Edge::Bottom => 3 };
                o[i] = o[i].max(d);
            }
        }
        o
    }
}

/// Every inked element's kind and canvas box, in drawing order (for the refit translation check).
#[derive(Clone, Debug, PartialEq)]
pub struct Ink { pub kind: String, pub bbox: Bx }

fn white(c: usvg::Color) -> bool { c.red >= 245 && c.green >= 245 && c.blue >= 245 }
fn paint_inked(p: &usvg::Paint) -> bool { match p { usvg::Paint::Color(c) => !white(*c), _ => true } }
fn fill_inked(f: Option<&usvg::Fill>) -> bool { f.is_some_and(|f| f.opacity().get() > 0.0 && paint_inked(f.paint())) }
fn stroke_inked(s: Option<&usvg::Stroke>) -> bool { s.is_some_and(|s| s.opacity().get() > 0.0 && paint_inked(s.paint())) }

/// The canvas box a clip path leaves visible for a group whose absolute transform is `ts`
/// (resvg draws the clip in the group's coordinate system), or `None` for an empty clip.
fn clip_region(clip: &usvg::ClipPath, ts: Transform) -> Option<Bx> {
    fn bounds(g: &usvg::Group, ts: Transform, acc: &mut Option<Bx>) {
        for node in g.children() {
            match node {
                Node::Group(c) => bounds(c, ts.pre_concat(c.transform()), acc),
                Node::Text(t) => bounds(t.flattened(), ts.pre_concat(t.flattened().transform()), acc),
                Node::Path(p) if p.is_visible() => {
                    if let Some(r) = p.data().bounds().transform(ts) {
                        let b = Bx::from_rect(r);
                        *acc = Some(acc.map_or(b, |a| a.union(&b)));
                    }
                }
                _ => {}
            }
        }
    }
    let ts = ts.pre_concat(clip.transform());
    let mut region = None;
    bounds(clip.root(), ts, &mut region);
    let region = region?;
    match clip.clip_path() {
        Some(inner) => region.intersect(&clip_region(inner, ts)?),
        None => Some(region),
    }
}

/// A short name for a path's kind, from its shape and paint.
fn path_kind(p: &usvg::Path) -> &'static str {
    use usvg::tiny_skia_path::PathSegment;
    let (mut closed, mut curves, mut lines) = (false, 0, 0);
    for seg in p.data().segments() {
        match seg {
            PathSegment::Close => closed = true,
            PathSegment::QuadTo(..) | PathSegment::CubicTo(..) => curves += 1,
            PathSegment::LineTo(..) => lines += 1,
            _ => {}
        }
    }
    let filled = fill_inked(p.fill());
    match (closed || filled, curves > 0) {
        (true, true) if filled => "filled round shape",
        (true, true) => "round outline",
        (true, false) if filled => "filled shape",
        (true, false) => "outline",
        (false, true) => "curve",
        (false, false) if lines <= 1 => "line",
        (false, false) => "polyline",
    }
}

fn text_of(t: &usvg::Text) -> String {
    let s = t.chunks().iter().map(|c| c.text().to_string()).collect::<Vec<_>>().join(" ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_inked(t: &usvg::Text) -> bool {
    t.chunks().iter().flat_map(|c| c.spans()).any(|s| s.is_visible() && (fill_inked(s.fill()) || stroke_inked(s.stroke())))
}

fn walk(g: &usvg::Group, clip: Option<Bx>, out: &mut Vec<(String, Option<String>, Bx)>) {
    for node in g.children() {
        match node {
            Node::Group(c) => {
                if c.opacity().get() <= 0.0 { continue; }
                let clip = match c.clip_path() {
                    Some(cp) => match (clip_region(cp, c.abs_transform()), clip) {
                        (Some(r), Some(o)) => match r.intersect(&o) { Some(b) => Some(b), None => continue },
                        (Some(r), None) => Some(r),
                        (None, _) => continue,
                    },
                    None => clip,
                };
                walk(c, clip, out);
            }
            Node::Text(t) => {
                if !text_inked(t) { continue; }
                let s = text_of(t);
                if s.is_empty() { continue; }
                let layout = Bx::from_rect(t.abs_bounding_box());
                let b = layout.intersect(&Bx::from_rect(t.abs_stroke_bounding_box())).unwrap_or(layout);
                let Some(b) = clip.map_or(Some(b), |c| b.intersect(&c)) else { continue };
                out.push((format!("text '{s}'"), Some(s), b));
            }
            Node::Path(p) => {
                if !p.is_visible() || !(fill_inked(p.fill()) || stroke_inked(p.stroke())) { continue; }
                let b = Bx::from_rect(p.abs_bounding_box());
                let Some(b) = clip.map_or(Some(b), |c| b.intersect(&c)) else { continue };
                out.push((path_kind(p).to_string(), None, b));
            }
            Node::Image(i) => {
                if !i.is_visible() { continue; }
                let b = Bx::from_rect(i.abs_bounding_box());
                let Some(b) = clip.map_or(Some(b), |c| b.intersect(&c)) else { continue };
                out.push(("image".to_string(), None, b));
            }
        }
    }
}

fn tree(svg: &str) -> Option<usvg::Tree> {
    let mut opt = usvg::Options::default();
    opt.fontdb = super::fontdb();
    usvg::Tree::from_str(&super::serif_stack(svg), &opt).ok()
}

fn elements(tree: &usvg::Tree) -> Vec<(String, Option<String>, Bx)> {
    let mut out = Vec::new();
    walk(tree.root(), None, &mut out);
    out
}

/// Every inked element of `svg` with its canvas box, in drawing order; `None` when the SVG
/// cannot be read.
pub fn ink(svg: &str) -> Option<Vec<Ink>> {
    Some(elements(&tree(svg)?).into_iter().map(|(kind, _, bbox)| Ink { kind, bbox }).collect())
}

/// The elements of `svg` that run past its canvas (see the module comment); `None` when the SVG
/// cannot be read. A text drawn twice in the same place (an ink copy over a halo) is one cut.
pub fn find(svg: &str) -> Option<Report> {
    let tree = tree(svg)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let mut cuts: Vec<Cut> = Vec::new();
    for (what, text, b) in elements(&tree) {
        let mut edges = Vec::new();
        for (e, d) in [(Edge::Left, -b.l), (Edge::Right, b.r - w), (Edge::Top, -b.t), (Edge::Bottom, b.b - h)] {
            if d > TOLERANCE { edges.push((e, d)); }
        }
        if edges.is_empty() { continue; }
        let same = |c: &Cut| c.what == what && (c.bbox.l - b.l).abs() <= 1.0 && (c.bbox.t - b.t).abs() <= 1.0 && (c.bbox.r - b.r).abs() <= 1.0 && (c.bbox.b - b.b).abs() <= 1.0;
        if cuts.iter().any(same) { continue; }
        cuts.push(Cut { what, text, edges, bbox: b });
    }
    Some(Report { canvas: (w, h), cuts })
}

/// How far past an edge, in whole px rounded up (0.6 px reads as 1 px, never 0).
pub fn px(d: f32) -> u32 { d.ceil().max(1.0) as u32 }

/// One cut in words: "text '30 N' extends 6 px past the right edge", or for a mark "a line
/// (x 470..510, y 100..102) extends 3 px past the bottom edge".
pub fn describe_cut(c: &Cut) -> String {
    let what = match &c.text {
        Some(_) => c.what.clone(),
        None => format!("a {} (x {:.0}..{:.0}, y {:.0}..{:.0})", c.what, c.bbox.l, c.bbox.r, c.bbox.t, c.bbox.b),
    };
    let parts: Vec<String> = c.edges.iter().map(|&(e, d)| format!("{} px past the {} edge", px(d), e.name())).collect();
    format!("{what} extends {}", parts.join(" and "))
}

/// Most cuts named in [`describe`]; the rest are counted.
pub const MAX_NAMED: usize = 8;

/// Every cut in words, one per line starting "- ", at most [`MAX_NAMED`] named.
pub fn describe(r: &Report) -> String {
    let mut lines: Vec<String> = r.cuts.iter().take(MAX_NAMED).map(|c| format!("- {}", describe_cut(c))).collect();
    if r.cuts.len() > MAX_NAMED { lines.push(format!("- ... and {} more", r.cuts.len() - MAX_NAMED)); }
    lines.join("\n")
}

/// Whether `after` draws exactly the ink of `before` moved by (`dx`, `dy`): the same elements
/// in the same order, each box shifted by that much (within 0.05 px). A refit that passes this
/// changed no value, scale or label, only where the drawing sits on a larger canvas.
pub fn translated_only(before: &str, after: &str, dx: f32, dy: f32) -> bool {
    let (Some(a), Some(b)) = (ink(before), ink(after)) else { return false };
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| {
        x.kind == y.kind
            && (x.bbox.l + dx - y.bbox.l).abs() <= 0.05 && (x.bbox.r + dx - y.bbox.r).abs() <= 0.05
            && (x.bbox.t + dy - y.bbox.t).abs() <= 0.05 && (x.bbox.b + dy - y.bbox.b).abs() <= 0.05
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(w: u32, h: u32, body: &str) -> String {
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" fill="#fff"/>{body}</svg>"##)
    }

    #[test]
    fn text_past_the_right_edge_is_named_with_its_overhang() {
        let s = svg(200, 100, r#"<text x="190" y="50" font-family="sans-serif" font-size="20">30 N</text>"#);
        let r = find(&s).unwrap();
        assert_eq!(r.cuts.len(), 1, "{r:?}");
        let c = &r.cuts[0];
        assert_eq!(c.text.as_deref(), Some("30 N"));
        assert_eq!(c.edges.len(), 1);
        assert_eq!(c.edges[0].0, Edge::Right);
        assert!(c.edges[0].1 > 20.0, "{c:?}");
        let words = describe_cut(c);
        assert!(words.starts_with("text '30 N' extends ") && words.ends_with(" px past the right edge"), "{words}");
    }

    #[test]
    fn text_inside_and_strokes_on_the_edge_are_not_cut() {
        let s = svg(200, 100, r##"<text x="20" y="50" font-family="sans-serif" font-size="20">30 N</text><line x1="0" y1="0" x2="200" y2="0" stroke="#000" stroke-width="1"/><rect x="0.5" y="0.5" width="199" height="99" fill="none" stroke="#000"/><rect x="0" y="40" width="200" height="20" fill="#cde" stroke="#000" stroke-width="2"/>"##);
        assert!(!find(&s).unwrap().is_clipped());
        // A heading whose font ascent (not its ink) rises above the top edge.
        let s = svg(200, 100, r##"<text x="100" y="12" text-anchor="middle" font-family="sans-serif" font-size="16">Scale</text>"##);
        assert!(!find(&s).unwrap().is_clipped(), "{:?}", find(&s));
        // The same heading moved up until its letters are cut.
        let s = svg(200, 100, r##"<text x="100" y="6" text-anchor="middle" font-family="sans-serif" font-size="16">Scale</text>"##);
        assert_eq!(find(&s).unwrap().cuts[0].edges[0].0, Edge::Top);
    }

    #[test]
    fn a_mark_past_two_edges_reports_both_and_white_ink_is_ignored() {
        let s = svg(100, 100, r##"<circle cx="2" cy="98" r="6" fill="#00f" stroke="#000" stroke-width="2"/><rect x="-30" y="-30" width="20" height="20" fill="#fff"/>"##);
        let r = find(&s).unwrap();
        assert_eq!(r.cuts.len(), 1, "{r:?}");
        assert_eq!(r.cuts[0].edges.iter().map(|e| e.0).collect::<Vec<_>>(), vec![Edge::Left, Edge::Bottom]);
        assert_eq!(r.overflow(), [4.0, 0.0, 0.0, 4.0]);
        assert!(describe(&r).contains("a filled round shape (x -4..8, y 92..104) extends 4 px past the left edge and 4 px past the bottom edge"), "{}", describe(&r));
    }

    #[test]
    fn transforms_and_a_scaled_view_box_are_measured_in_canvas_px() {
        // viewBox 0..100 drawn on a 200 px canvas: a box ending at 105 user units is 10 px over.
        let s = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 100 50"><g transform="translate(5 0)"><rect x="80" y="10" width="20" height="10" fill="#000"/></g></svg>"##;
        let r = find(s).unwrap();
        assert_eq!(r.canvas, (200.0, 100.0));
        assert_eq!(r.cuts.len(), 1);
        assert_eq!(r.cuts[0].edges, vec![(Edge::Right, 10.0)]);
    }

    #[test]
    fn ink_an_author_clips_counts_only_where_the_clip_leaves_it() {
        // A plot clipped to its frame inside a translated group: the marker past the frame is
        // cut by the clip path, not by the canvas edge.
        let inside = svg(200, 100, r##"<defs><clipPath id="f"><rect x="10" y="10" width="100" height="50"/></clipPath></defs><g transform="translate(20 20)"><g clip-path="url(#f)"><circle cx="110" cy="30" r="8" fill="#000"/><circle cx="250" cy="30" r="8" fill="#000"/></g></g>"##);
        assert!(!find(&inside).unwrap().is_clipped(), "{:?}", find(&inside));
        // The same clip drawn so its region itself runs past the canvas: the remainder is cut.
        let past = svg(200, 100, r##"<defs><clipPath id="f"><rect x="150" y="10" width="100" height="50"/></clipPath></defs><g transform="translate(20 0)"><g clip-path="url(#f)"><rect x="150" y="20" width="200" height="10" fill="#000"/></g></g>"##);
        let r = find(&past).unwrap();
        assert_eq!(r.cuts.len(), 1, "{r:?}");
        assert_eq!(r.cuts[0].edges[0].0, Edge::Right);
        assert!((r.cuts[0].edges[0].1 - 70.0).abs() < 0.01, "{r:?}");
    }

    #[test]
    fn rounding_never_reports_zero_px_and_halo_copies_count_once() {
        assert_eq!(px(0.6), 1);
        assert_eq!(px(5.2), 6);
        let s = svg(100, 60, r##"<text x="90" y="30" font-size="16" stroke="#fff" stroke-width="3" fill="#fff">AB</text><text x="90" y="30" font-size="16" fill="#000">AB</text><text x="90" y="30" font-size="16" fill="#000">AB</text>"##);
        assert_eq!(find(&s).unwrap().cuts.len(), 1);
    }

    #[test]
    fn a_translated_copy_passes_and_a_changed_one_does_not() {
        let a = svg(100, 60, r##"<line x1="10" y1="10" x2="50" y2="10" stroke="#000"/><text x="20" y="40" font-size="14">x</text>"##);
        let b = svg(120, 70, r##"<line x1="15" y1="13" x2="55" y2="13" stroke="#000"/><text x="25" y="43" font-size="14">x</text>"##);
        assert!(translated_only(&a, &b, 5.0, 3.0));
        assert!(!translated_only(&a, &b, 5.0, 0.0));
        let c = svg(120, 70, r##"<line x1="15" y1="13" x2="60" y2="13" stroke="#000"/><text x="25" y="43" font-size="14">x</text>"##);
        assert!(!translated_only(&a, &c, 5.0, 3.0));
    }
}
