//! Scatterplot of (x, y) pairs with an optional least-squares line, its equation and r. The
//! points are what a student is given; the line, equation and r are the answers, so the student
//! copy (Show answers off) keeps the points and hides them.
use std::borrow::Cow;

use crate::figures::chart::{self, AxesOpts, Frame, INK};
use crate::figures::data;
use crate::figures::svg::{self, Doc, Fills};
use crate::figures::{answers_param, Example, FigureDef, ParamDef, Params, Subject, Value, SHOW_ANSWERS};

mod diagnostics;

const DEFAULT_DECIMAL_PLACES: i64 = 3;
const MAX_TYPED_INTERVALS: usize = 50;
const PRINT_INK: &str = "#181818";
const PRINT_GRID: &str = "#e3e3e3";
const NUMBERING_CHOICES: &[&str] = &[
    "Automatic", "Every line", "Every 2nd line", "Every 5th line", "Every 10th line", "No numbers",
];

pub fn def() -> FigureDef {
    FigureDef {
        id: "scatterplot",
        subject: Subject::Math,
        title: "Scatterplot",
        blurb: "A scatterplot of x, y pairs with automatic or explicit axes, independently bounded grids, major/minor grid colours, plain or outlined points with preset or custom radius, and an optional best-fit line, equation and r. Manual axes also support blank graph paper.",
        params,
        render,
    }
}

pub fn relevant(fig: &str, key: &str, p: &Params) -> bool {
    match (fig, key) {
        ("scatterplot", "eq_blank" | "fit_source") => p.b("fit"),
        ("scatterplot", "eq") => p.b("fit") && !p.b("eq_blank"),
        ("scatterplot", "fit_equation") => p.b("fit") && p.s("fit_source") == "Typed equation",
        ("scatterplot", "eq_position") => p.b("fit") && p.b("eq") && !p.b("eq_blank"),
        ("scatterplot", "r_position" | "r_statistic") => p.b("rval"),
        ("scatterplot", "answer_decimals") => {
            p.b("rval") || (p.b("fit") && p.b("eq") && !p.b("eq_blank"))
        },
        ("scatterplot", "title") => !p.b("title_blank"),
        ("scatterplot", "x_title") => !p.b("x_title_blank"),
        ("scatterplot", "y_title") => !p.b("y_title_blank"),
        ("scatterplot", "x_from" | "x_to" | "y_from" | "y_to" | "x_count_by" | "y_count_by") => {
            p.s("axes_mode") != "Manual"
        },
        ("scatterplot", "grid_weight" | "grid_directions" | "minor_gridlines") => p.b("grid"),
        ("scatterplot", "grid_xmin" | "grid_xmax" | "grid_ymin" | "grid_ymax") => p.s("grid_bounds_mode") == "Explicit",
        ("scatterplot", "minor_grid_color") => p.i("x_major_every") > 1 || p.i("y_major_every") > 1
            || (p.b("grid") && minor_divisions(p.s("minor_gridlines")) > 1),
        ("scatterplot", "axis_x_extension" | "axis_y_extension" | "axis_arrows" | "x_end_label" | "y_end_label") => p.s("axis_style") != "None",
        _ => true,
    }
}

pub fn examples(id: &str) -> Option<Vec<Example>> {
    let s = |v: &str| Value::S(v.to_string());
    Some(match id {
        "scatterplot" => vec![
            Example { name: "Hours studied and score", params: vec![] },
            Example {
                name: "Falling trend",
                params: vec![
                    ("pts", s(&data::pairs_text(&data::generate_pairs(30, 8, 40.0, 12.0, -1.5, 160.0, 9.0, 0)))),
                    ("x_title", s("Age of car (months)")),
                    ("y_title", s("Value (hundreds of dollars)")),
                ],
            },
            Example {
                name: "No relationship",
                params: vec![("pts", s(&data::pairs_text(&data::generate_pairs(30, 3, 50.0, 10.0, 0.0, 40.0, 8.0, 0))))],
            },
        ],
        _ => return None,
    })
}

fn params() -> Vec<ParamDef> {
    vec![
        ParamDef::data("pts", "Pairs (x, y)", 2, "1, 52\n2, 55\n2.5, 61\n3, 60\n4, 68\n4.5, 71\n5, 70\n6, 79\n6.5, 77\n7, 85\n8, 88\n9, 93")
            .hint("Clear the pairs for a blank plot. Manual axes let you set its scale. Axis extensions leave the grid bounds in place."),
        ParamDef::bool("fit", "Line of best fit", true),
        ParamDef::choice("fit_source", "Line source", &["Least squares", "Typed equation"], "Least squares"),
        ParamDef::text("fit_equation", "Line equation", "")
            .hint("Use slope-intercept form, for example y = 4x - 3."),
        ParamDef::int("answer_decimals", "Decimal places", 0, 4, DEFAULT_DECIMAL_PLACES)
            .hint("Rounds the written equation and correlation."),
        ParamDef::bool("eq_blank", "Blank equation line", false),
        ParamDef::bool("eq", "Write its equation", false),
        ParamDef::choice("eq_position", "Equation position", &["Inside plot", "Below plot"], "Inside plot"),
        ParamDef::bool("rval", "Write correlation", false),
        ParamDef::choice("r_statistic", "Correlation statistic", &["r", "r squared"], "r"),
        ParamDef::choice("r_position", "Correlation position", &["Inside plot", "Below plot"], "Inside plot"),
        ParamDef::choice("point_mark", "Point mark", &["Dots", "Crosses"], "Dots"),
        ParamDef::choice("point_size", "Point size", &["Small", "Medium", "Large"], "Medium"),
        ParamDef::float("point_radius", "Custom point radius", 0.0, 64.0, 0.1, 0.0)
            .hint("Zero uses the Point size preset. A positive radius is in drawing units, preserving source marker size relative to grid spacing, touching and overlaps without moving the supplied data. Use Square plot area when the source grid is square."),
        ParamDef::bool("grid", "Gridlines", true),
        ParamDef::choice("grid_weight", "Gridline weight", &["Light", "Standard", "Bold"], "Standard"),
        ParamDef::choice("minor_gridlines", "Minor gridlines", &["None", "2 per block", "4 per block", "5 per block"], "None"),
        ParamDef::choice("axes_mode", "Axis ranges", &["Automatic", "Manual"], "Automatic"),
        ParamDef::text("x_from", "From", ""),
        ParamDef::text("x_to", "To", ""),
        ParamDef::text("x_count_by", "Count by", ""),
        ParamDef::choice("x_numbers", "Number labels", NUMBERING_CHOICES, "Automatic"),
        ParamDef::text("y_from", "From", ""),
        ParamDef::text("y_to", "To", ""),
        ParamDef::text("y_count_by", "Count by", ""),
        ParamDef::choice("y_numbers", "Number labels", NUMBERING_CHOICES, "Automatic"),
        ParamDef::float("xmin", "x-axis from", -1e15, 1e15, 1.0, 0.0),
        ParamDef::float("xmax", "x-axis to", -1e15, 1e15, 1.0, 10.0),
        ParamDef::float("xstep", "Vertical grid spacing", 1e-9, 1e15, 1.0, 1.0),
        ParamDef::float("ymin", "y-axis from", -1e15, 1e15, 1.0, 0.0),
        ParamDef::float("ymax", "y-axis to", -1e15, 1e15, 1.0, 10.0),
        ParamDef::float("ystep", "Horizontal grid spacing", 1e-9, 1e15, 1.0, 1.0),
        ParamDef::choice("grid_bounds_mode", "Grid extent", &["Follow axes", "Explicit"], "Follow axes")
            .hint("Explicit keeps the grid rectangle independent of the axis ranges. Axes and data can extend beyond the last gridline without adding more gridlines."),
        ParamDef::float("grid_xmin", "Grid left edge", -1e15, 1e15, 1.0, 0.0),
        ParamDef::float("grid_xmax", "Grid right edge", -1e15, 1e15, 1.0, 10.0),
        ParamDef::float("grid_ymin", "Grid bottom edge", -1e15, 1e15, 1.0, 0.0),
        ParamDef::float("grid_ymax", "Grid top edge", -1e15, 1e15, 1.0, 10.0),
        ParamDef::long("x_ticks", "Explicit x tick labels", "").hint("Optional comma-separated tick positions to label; e.g. 200,400,600,800. Empty uses the grid step. This changes labels without changing grid spacing."),
        ParamDef::long("y_ticks", "Explicit y tick labels", "").hint("Optional comma-separated tick positions to label; empty uses the grid step."),
        ParamDef::bool("zero_labels", "Print zero tick labels", true),
        ParamDef::choice("grid_directions", "Grid directions", &["Horizontal", "Both"], "Horizontal"),
        ParamDef::color("grid_color", "Grid colour", &["#dfe3ea", "#777777", "#000000", "#b0b0b0"], "#dfe3ea"),
        ParamDef::int("x_major_every", "Darker vertical gridline every", 1, 100, 1)
            .hint("Counts existing x grid steps from zero; 1 keeps every line in Grid colour. Does not add lines or change tick labels."),
        ParamDef::int("y_major_every", "Darker horizontal gridline every", 1, 100, 1)
            .hint("Counts existing y grid steps from zero; intervening lines use Minor grid colour."),
        ParamDef::color("minor_grid_color", "Minor grid colour", &["#dfe3ea", "#c7c7c7", "#b0b0b0", "#777777"], "#dfe3ea"),
        ParamDef::choice("axis_style", "Axes", &["Left and bottom", "Box", "None"], "Left and bottom"),
        ParamDef::float("axis_x_extension", "x-axis extra length (grid steps)", 0.0, 4.0, 0.05, 0.0)
            .hint("Extends only the right axis stroke into extra canvas space. Gridlines, tick positions and supplied data coordinates stay fixed. With Box axes the bottom axis runs past the box."),
        ParamDef::float("axis_y_extension", "y-axis extra length (grid steps)", 0.0, 4.0, 0.05, 0.0)
            .hint("Extends only the upper axis stroke into extra canvas space; does not add gridlines, numbers, points or a top border."),
        ParamDef::float("axis_width", "Axis thickness", 0.0, 4.0, 0.1, 2.0),
        ParamDef::bool("axis_arrows", "Arrowheads on the axis ends", false)
            .hint("Filled arrowheads at the right end of the x-axis and the top of the y-axis, as printed on many test graphs. Pair with the axis extensions when the source arrow runs past the grid or box."),
        ParamDef::text("x_end_label", "Letter at the x-axis end", "")
            .hint("A variable printed just past the arrow end of the x-axis, such as x. Separate from the centred axis title."),
        ParamDef::text("y_end_label", "Letter at the y-axis end", "")
            .hint("A variable printed just above the top of the y-axis, such as y. Separate from the rotated axis title."),
        ParamDef::bool("tick_marks", "Tick marks outside the grid", true),
        ParamDef::bool("square_plot", "Square plot area", false),
        ParamDef::choice("point_color", "Point colour", &["Automatic", "#0000ff", "#000000", "#ff0000"], "Automatic"),
        ParamDef::bool("point_outline", "Outline the points", true),
        ParamDef::bool("title_blank", "Blank chart title", false),
        ParamDef::text("title", "Title", ""),
        ParamDef::bool("x_title_blank", "Blank horizontal axis title", false),
        ParamDef::text("x_title", "Horizontal axis title", "Hours studied"),
        ParamDef::bool("y_title_blank", "Blank vertical axis title", false),
        ParamDef::text("y_title", "Vertical axis title", "Score"),
        ParamDef::choice("y_title_at", "Vertical axis title sits", &["Turned, left of the axis", "Across, above the axis"], "Turned, left of the axis")
            .hint("Across prints the title level, just above the top of the y-axis, as some exam graphs do"),
        svg::style_param(),
        svg::label_size_param(),
        answers_param().hint("Off hides the fitted line and written answers. Points and any equation blank stay visible."),
    ]
}

/// Least-squares line through a set of points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub slope: f64,
    pub intercept: f64,
    /// Correlation; None when y does not vary at all.
    pub r: Option<f64>,
}

/// The line of best fit, or None with fewer than two points, all the same x, or overflow.
pub fn fit(pts: &[(f64, f64)]) -> Option<Fit> {
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for (x, y) in pts {
        sxx += (x - mx) * (x - mx);
        sxy += (x - mx) * (y - my);
        syy += (y - my) * (y - my);
    }
    if !(sxx > 0.0 && sxx.is_finite() && sxy.is_finite() && syy.is_finite()) {
        return None;
    }
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    if !(slope.is_finite() && intercept.is_finite()) {
        return None;
    }
    let r = (syy > 0.0).then(|| (sxy / (sxx * syy).sqrt()).clamp(-1.0, 1.0));
    Some(Fit { slope, intercept, r })
}

fn coefficient(text: &str) -> Option<f64> {
    let number = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let value = if let Some((numerator, denominator)) = text.split_once('/') {
        number(numerator)? / number(denominator)?
    } else {
        number(text)?
    };
    value.is_finite().then_some(value)
}

fn typed_line(input: &str) -> Option<Fit> {
    let (left, right) = input.split_once('=')?;
    if !left.trim().eq_ignore_ascii_case("y") {
        return None;
    }
    let right = right.trim().replace('\u{2212}', "-");
    let (slope, intercept) = if let Some((m, b)) = right.split_once(['x', 'X']) {
        let m = m.trim();
        let slope = match m {
            "" | "+" => 1.0,
            "-" => -1.0,
            _ => coefficient(m.strip_suffix(['*', '\u{d7}', '\u{b7}']).unwrap_or(m))?,
        };
        let intercept = match b.trim() {
            "" => 0.0,
            b if b.starts_with('+') => coefficient(&b[1..])?,
            b if b.starts_with('-') => -coefficient(&b[1..])?,
            _ => return None,
        };
        (slope, intercept)
    } else {
        (0.0, coefficient(&right)?)
    };
    Some(Fit { slope, intercept, r: None })
}

fn rounded(value: f64, scale: f64) -> f64 {
    let scaled = value * scale;
    if scaled.is_finite() { scaled.round() / scale } else { value }
}

/// "y = 2.5x + 4" with coefficients rounded to the given power of ten.
fn equation(f: &Fit, scale: f64) -> String {
    let m = rounded(f.slope, scale);
    let b = rounded(f.intercept, scale);
    let mut s = String::from("y = ");
    if m == 0.0 {
        return s + &chart::fmt(b);
    }
    s += &match m {
        1.0 => "x".to_string(),
        -1.0 => "\u{2212}x".to_string(),
        _ => format!("{}x", chart::fmt(m)),
    };
    if b > 0.0 {
        s += &format!(" + {}", chart::fmt(b));
    } else if b < 0.0 {
        s += &format!(" \u{2212} {}", chart::fmt(-b));
    }
    s
}

/// The scatterplot's axes: about six intervals, padded (see `chart::axis_range`).
pub fn axis_range(lo: f64, hi: f64) -> (f64, f64, f64) {
    chart::axis_range(lo, hi, 6.0)
}

fn axis_with_bounds(base: (f64, f64, f64), from: &str, to: &str) -> Option<(f64, f64, f64)> {
    if from.trim().is_empty() && to.trim().is_empty() {
        return Some(base);
    }
    let bound = |input: &str, automatic| {
        let input = input.trim();
        if input.is_empty() {
            Some(automatic)
        } else {
            coefficient(&input.replace('\u{2212}', "-")).filter(|v| v.abs() <= 1e15)
        }
    };
    let lo = bound(from, base.0)?;
    let hi = bound(to, base.1)?;
    if lo >= hi {
        return None;
    }
    let intervals = (hi - lo) / base.2;
    let step = if !(1.0..=12.0).contains(&intervals) {
        chart::nice_step(hi - lo, 6.0)
    } else {
        base.2
    };
    Some((lo, hi, step))
}

#[derive(Debug)]
struct TypedAxis {
    step: f64,
    values: Vec<f64>,
}

impl TypedAxis {
    fn intervals(&self) -> usize {
        self.values.len() - 1
    }

    fn range(&self) -> (f64, f64, f64) {
        (self.values[0], self.values[self.intervals()], self.step)
    }

    fn ticks(&self, lo: f64, hi: f64) -> Vec<chart::Tick> {
        let tolerance = self.step * 1e-9;
        self.values.iter().copied()
            .filter(|v| lo - v <= tolerance && v - hi <= tolerance)
            .map(|v| (v, typed_tick_label(v, self.step)))
            .collect()
    }

    /// Map each interval to the same length on the page, including when a large origin
    /// makes adjacent floating-point tick values differ by slightly different amounts.
    fn fraction(&self, value: f64) -> f64 {
        let hi = self.values.partition_point(|tick| *tick <= value).clamp(1, self.intervals());
        let (left, right) = (self.values[hi - 1], self.values[hi]);
        ((hi - 1) as f64 + (value - left) / (right - left)) / self.intervals() as f64
    }
}

/// Use the round-trip decimal representations to align the grid before converting the
/// tick coordinates back to floats. A coincident bound then parses to the same float.
fn decimal_ticks(from: f64, to: f64, step: f64) -> Option<Vec<f64>> {
    let parts = |v: f64| -> Option<(i128, i32)> {
        let text = format!("{v:e}");
        let (mantissa, exponent) = text.split_once('e')?;
        let places = mantissa.split_once('.').map_or(0, |(_, fraction)| fraction.len() as i32);
        Some((mantissa.replace('.', "").parse().ok()?, exponent.parse::<i32>().ok()? - places))
    };
    let (from, to, step) = (parts(from)?, parts(to)?, parts(step)?);
    let power = from.1.min(to.1).min(step.1);
    let scale = |(digits, exponent): (i128, i32)| {
        if digits == 0 { return Some(0); }
        digits.checked_mul(10_i128.checked_pow((exponent - power) as u32)?)
    };
    let (from, to, step) = (scale(from)?, scale(to)?, scale(step)?);
    let span = to.checked_sub(from)?.max(0);
    let intervals = (span / step + i128::from(span % step > step / 1_000_000_000)).max(1);
    if intervals > MAX_TYPED_INTERVALS as i128 {
        return Some(Vec::new());
    }
    (0..=intervals).map(|i| {
        let digits = from.checked_add(step.checked_mul(i)?)?;
        format!("{digits}e{power}").parse().ok()
    }).collect()
}

/// Rare decimal scales exceed the integer representation even though their float range
/// is usable. Keep a relative tolerance for the endpoint in those cases.
fn float_ticks(from: f64, to: f64, step: f64) -> Vec<f64> {
    let ratio = (to - from) / step;
    let nearest = ratio.round().max(1.0);
    let tolerance = (from.abs().max(to.abs()) * f64::EPSILON).min(step * 0.01).max(step * 1e-9);
    let intervals = if (from + nearest * step - to).abs() <= tolerance {
        nearest
    } else {
        ratio.ceil().max(1.0)
    };
    if intervals > MAX_TYPED_INTERVALS as f64 {
        return Vec::new();
    }
    (0..=intervals as usize).map(|i| {
        let value = from + i as f64 * step;
        if i > 0 && value.abs() <= step * 1e-12 { 0.0 } else { value }
    }).collect()
}

fn typed_tick_label(value: f64, step: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    // Fifteen significant digits remove floating-point noise. Keep the full value if
    // that rounding would move a label by a visible fraction of the typed interval.
    let exponent = value.abs().log10().floor();
    let scientific = !(-6.0..15.0).contains(&exponent);
    let label = if scientific {
        let text = format!("{value:.14e}");
        let (mantissa, exponent) = text.split_once('e').expect("scientific notation");
        format!("{}e{exponent}", mantissa.trim_end_matches('0').trim_end_matches('.'))
    } else {
        let places = (14.0 - exponent).max(1.0) as usize;
        format!("{value:.places$}").trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let label = if label.parse::<f64>().is_ok_and(|v| (v - value).abs() <= step * 1e-3) {
        label
    } else if scientific {
        format!("{value:e}")
    } else {
        value.to_string()
    };
    label.replace('-', "\u{2212}")
}

fn axis_with_step(base: (f64, f64, f64), input: &str, auto_end: Option<f64>) -> Option<TypedAxis> {
    let step = coefficient(&input.replace('\u{2212}', "-"))?;
    let (from, hi, _) = base;
    let target_end = auto_end.unwrap_or(hi);
    let span = target_end - from;
    if step <= 0.0 || !span.is_finite() {
        return None;
    }
    let mut values = decimal_ticks(from, target_end, step).unwrap_or_else(|| float_ticks(from, target_end, step));
    if values.len() < 2 {
        return None;
    }
    let last = values.last_mut()?;
    *last = last.max(target_end);
    (last.is_finite() && values.windows(2).all(|pair| pair[0] < pair[1])).then_some(TypedAxis { step, values })
}

type AxisRange = (f64, f64, f64);

fn automatic_axis(p: &Params, points: &[(f64, f64)], horizontal: bool) -> Option<(AxisRange, Option<TypedAxis>)> {
    let (from, to, count_by) = if horizontal {
        ("x_from", "x_to", "x_count_by")
    } else {
        ("y_from", "y_to", "y_count_by")
    };
    let (base, observed_max) = if points.is_empty() {
        ((0.0, 10.0, 1.0), None)
    } else {
        let (lo, hi) = points.iter()
            .map(|&(x, y)| if horizontal { x } else { y })
            .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        (axis_range(lo, hi), Some(hi))
    };
    let bounds = axis_with_bounds(base, p.s(from), p.s(to))?;
    let input = p.s(count_by).trim();
    let typed = if input.is_empty() {
        None
    } else {
        let auto_end = p.s(to).trim().is_empty().then(|| observed_max.unwrap_or(bounds.0));
        axis_with_step(bounds, input, auto_end)
    };
    Some((bounds, typed))
}

pub(crate) fn count_by_warning(p: &Params, key: &str) -> Option<&'static str> {
    let horizontal = match key {
        "x_count_by" => true,
        "y_count_by" => false,
        _ => return None,
    };
    if p.s("axes_mode") == "Manual" || p.s(key).trim().is_empty() {
        return None;
    }
    let points = data::pairs(&point_rows(p.s("pts")));
    let (_, typed) = automatic_axis(p, &points, horizontal)?;
    typed.is_none().then_some("Enter a positive step that gives at most 50 intervals.")
}

fn grid_ticks(lo: f64, hi: f64, step: f64, origin: Option<f64>, include_end: bool) -> Vec<chart::Tick> {
    let Some(origin) = origin else {
        return chart::ticks(lo, hi, step);
    };
    let mut ticks: Vec<_> = chart::ticks(lo - origin, hi - origin, step)
        .into_iter()
        .map(|(offset, _)| {
            let value = origin + offset;
            (value, chart::fmt(value))
        })
        .collect();
    if include_end && ticks.last().is_none_or(|(last, _)| hi - *last > step * 1e-9) {
        let end = (hi, chart::fmt(hi));
        if ticks.len() > 1 && let Some(last) = ticks.last_mut() {
            // The endpoint replaces the last full step so the final two labels have at least
            // one regular interval between them.
            *last = end;
        } else {
            ticks.push(end);
        }
    }
    ticks
}

fn minor_divisions(choice: &str) -> usize {
    match choice {
        "2 per block" => 2,
        "4 per block" => 4,
        "5 per block" => 5,
        _ => 1,
    }
}

fn minor_grid_positions(
    major_ticks: &[chart::Tick], step: f64, bounds: (f64, f64), divisions: usize,
    position: impl Fn(f64) -> f64,
) -> Vec<f64> {
    let (Some((first, _)), Some((last, _))) = (major_ticks.first(), major_ticks.last()) else {
        return Vec::new();
    };
    let (a, b) = (position(bounds.0), position(bounds.1));
    let clip = a.min(b) - 1e-9..=a.max(b) + 1e-9;
    let mut left = position(*first - step);
    let mut positions = Vec::new();
    // The two extra endpoints allow a clipped grid to show the visible part of a block.
    for right in major_ticks.iter().map(|(value, _)| *value).chain([*last + step]) {
        let right = position(right);
        if right != left {
            positions.extend((1..divisions).map(|i| left + (right - left) * i as f64 / divisions as f64)
                .filter(|pos| clip.contains(pos)));
        }
        left = right;
    }
    positions
}

fn numbering_stride(choice: &str) -> Option<usize> {
    match choice {
        "Every line" => Some(1),
        "Every 2nd line" => Some(2),
        "Every 5th line" => Some(5),
        "Every 10th line" => Some(10),
        "No numbers" => Some(0),
        _ => None,
    }
}

/// Keep the tick locations even when the teacher asks to number fewer of them.
fn number_tick_labels(ticks: &mut [chart::Tick], stride: usize) {
    for (i, (_, label)) in ticks.iter_mut().enumerate() {
        if stride == 0 || i % stride != 0 {
            label.clear();
        }
    }
}

fn label_spacing(ticks: &[chart::Tick], position: impl Fn(f64) -> f64) -> f64 {
    let mut previous: Option<f64> = None;
    let mut spacing = f64::INFINITY;
    for (value, label) in ticks {
        if !label.is_empty() {
            let current = position(*value);
            if let Some(previous) = previous {
                spacing = spacing.min((current - previous).abs());
            }
            previous = Some(current);
        }
    }
    spacing
}

/// Expand parenthesized point lists into the rows understood by the data reader.
pub(crate) fn point_rows(text: &str) -> Cow<'_, str> {
    if !text.lines().any(|line| line.trim_start().starts_with('(')) {
        return Cow::Borrowed(text);
    }
    let mut rows = String::with_capacity(text.len());
    for line in text.lines() {
        if !line.trim_start().starts_with('(') {
            rows.push_str(line);
            rows.push('\n');
            continue;
        }
        for item in line.split_inclusive(')') {
            let item = item.trim().trim_start_matches(',').trim_start();
            let row = item.strip_prefix('(').and_then(|tuple| tuple.strip_suffix(')'));
            rows.push_str(match row {
                Some(pair) if pair.split(',').count() == 2 => pair,
                _ => item,
            });
            rows.push('\n');
        }
    }
    Cow::Owned(rows)
}

/// The part of the line y = m x + b inside the box, if any (Liang-Barsky on y).
pub fn clip(m: f64, b: f64, x0: f64, x1: f64, y0: f64, y1: f64) -> Option<((f64, f64), (f64, f64))> {
    let (ya, yb) = (m * x0 + b, m * x1 + b);
    let dy = yb - ya;
    if !ya.is_finite() || !yb.is_finite() || !dy.is_finite() {
        return None;
    }
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    if dy == 0.0 {
        if ya < y0 || ya > y1 {
            return None;
        }
    } else {
        let (ta, tb) = ((y0 - ya) / dy, (y1 - ya) / dy);
        t0 = t0.max(ta.min(tb));
        t1 = t1.min(ta.max(tb));
        if t0 > t1 {
            return None;
        }
    }
    Some(((x0 + t0 * (x1 - x0), ya + t0 * dy), (x0 + t1 * (x1 - x0), ya + t1 * dy)))
}

fn draw_cross(d: &mut Doc, x: f64, y: f64, radius: f64, color: &str, outline: bool) {
    let arm = radius * std::f64::consts::FRAC_1_SQRT_2;
    let width = (radius * 0.45).min(4.0);
    for (stroke, width) in outline.then_some((INK, width + 1.5)).into_iter().chain([(color, width)]) {
        d.line(x - arm, y - arm, x + arm, y + arm, stroke, width);
        d.line(x - arm, y + arm, x + arm, y - arm, stroke, width);
    }
}

/// Neutralize the shared chart palette in Print without changing the teacher's label text.
fn neutral_chart_paints(svg: String) -> String {
    let ink = format!("=\"{INK}\"");
    let print_ink = format!("=\"{PRINT_INK}\"");
    let grid = format!("=\"{}\"", chart::GRID);
    let print_grid = format!("=\"{PRINT_GRID}\"");
    let mut neutral = String::with_capacity(svg.len());
    for part in svg.split_inclusive('>') {
        if let Some((text, tag)) = part.split_once('<') {
            neutral.push_str(text);
            neutral.push('<');
            neutral.push_str(&tag.replace(&ink, &print_ink).replace(&grid, &print_grid));
        } else {
            neutral.push_str(part);
        }
    }
    neutral
}

fn grid_paint(colour: &str, print: bool) -> Cow<'_, str> {
    if !print || colour == "none" {
        return Cow::Borrowed(colour);
    }
    let Some(hex) = colour.strip_prefix('#') else {
        return Cow::Borrowed(PRINT_GRID);
    };
    let Ok(rgb) = u32::from_str_radix(hex, 16) else {
        return Cow::Borrowed(PRINT_GRID);
    };
    let (red, green, blue) = match hex.len() {
        3 => ((rgb >> 8) * 17, ((rgb >> 4) & 15) * 17, (rgb & 15) * 17),
        6 => (rgb >> 16, (rgb >> 8) & 255, rgb & 255),
        _ => return Cow::Borrowed(PRINT_GRID),
    };
    let grey = (54 * red + 183 * green + 19 * blue + 128) / 256;
    Cow::Owned(format!("#{grey:02x}{grey:02x}{grey:02x}"))
}

fn render(p: &Params) -> String {
    render_impl(p, false).0
}

/// Render normally while describing only this candidate's emitted SVG geometry.
/// No source/reference inputs, coordinate repair, raster-region claims or grading gate.
pub(crate) fn render_with_diagnostics(p: &Params) -> (String, serde_json::Value) {
    render_impl(p, true)
}

fn render_impl(p: &Params, capture: bool) -> (String, serde_json::Value) {
    let fills = Fills::new(p);
    let message = |reason, text| {
        let svg = chart::message(text);
        let svg = if fills.is_print() { neutral_chart_paints(svg) } else { svg };
        let report = if capture { diagnostics::unavailable(&svg, reason) } else { serde_json::Value::Null };
        (svg, report)
    };
    let point_text = p.s("pts");
    let pts = data::pairs(&point_rows(point_text));
    let manual = p.s("axes_mode") == "Manual";
    if pts.is_empty() && !manual && !point_text.trim().is_empty() {
        return message("empty_automatic_data", "Enter some (x, y) pairs");
    }
    let ((x_axis, new_x), (y_axis, new_y)) = if manual {
        (
            ((p.f("xmin"), p.f("xmax"), p.f("xstep")), None),
            ((p.f("ymin"), p.f("ymax"), p.f("ystep")), None),
        )
    } else {
        let Some(x) = automatic_axis(p, &pts, true) else {
            return message("invalid_x_bounds", "Horizontal axis bounds need increasing numbers");
        };
        let Some(y) = automatic_axis(p, &pts, false) else {
            return message("invalid_y_bounds", "Vertical axis bounds need increasing numbers");
        };
        (x, y)
    };
    let edited_x_bounds = !manual && ["x_from", "x_to"].iter().any(|key| !p.s(key).trim().is_empty());
    let edited_y_bounds = !manual && ["y_from", "y_to"].iter().any(|key| !p.s(key).trim().is_empty());
    let edited_bounds = edited_x_bounds || edited_y_bounds;
    let (edited_x_step, edited_y_step) = (new_x.is_some(), new_y.is_some());
    let (new_x, new_y) = (new_x.as_ref(), new_y.as_ref());
    let (x_axis, y_axis) = (new_x.map_or(x_axis, TypedAxis::range), new_y.map_or(y_axis, TypedAxis::range));
    let ((ax0, ax1, xs), (ay0, ay1, ys)) = (x_axis, y_axis);
    if manual && (!(ax1>ax0 && ay1>ay0 && xs>0.0 && ys>0.0) || (ax1-ax0)/xs>400.0 || (ay1-ay0)/ys>400.0) {return message("invalid_manual_axes", "Manual axes need increasing ranges and at most 400 grid intervals");}
    let k = svg::label_factor(p.s("label_size"));
    let fs = 14.0 * k;
    let (title_blank, x_blank, y_blank) = (p.b("title_blank"), p.b("x_title_blank"), p.b("y_title_blank"));
    let xt = if x_blank { "" } else { p.s("x_title").trim() };
    let yt = if y_blank { "" } else { p.s("y_title").trim() };
    let title = p.s("title").trim();
    let explicit_grid = p.s("grid_bounds_mode") == "Explicit";
    let (gx0, gx1, gy0, gy1) = if explicit_grid {
        (p.f("grid_xmin").max(ax0), p.f("grid_xmax").min(ax1), p.f("grid_ymin").max(ay0), p.f("grid_ymax").min(ay1))
    } else { (ax0, ax1, ay0, ay1) };
    if explicit_grid && !(gx0 < gx1 && gy0 < gy1) {
        return message("invalid_explicit_grid", "The explicit grid rectangle must have increasing bounds inside the axes");
    }
    let xgrid = new_x.map_or_else(
        || grid_ticks(gx0, gx1, xs, edited_x_bounds.then_some(ax0), !explicit_grid),
        |axis| axis.ticks(gx0, gx1),
    );
    let ygrid = new_y.map_or_else(
        || grid_ticks(gy0, gy1, ys, edited_y_bounds.then_some(ay0), !explicit_grid),
        |axis| axis.ticks(gy0, gy1),
    );
    let (x_every, y_every) = (numbering_stride(p.s("x_numbers")), numbering_stride(p.s("y_numbers")));
    let ticks = |key: &str, grid: &[chart::Tick], lo: f64, hi: f64, every: Option<usize>| {
        if every.is_some() || p.s(key).trim().is_empty() {
            grid.to_vec()
        } else {
            data::numbers(p.s(key)).into_iter().filter(|v| (lo..=hi).contains(v))
                .take(400).map(|v| (v, chart::fmt(v))).collect()
        }
    };
    let mut xticks = ticks("x_ticks", &xgrid, ax0, ax1, x_every);
    let mut yticks = ticks("y_ticks", &ygrid, ay0, ay1, y_every);
    let show_tick = |v: f64, typed| p.b("zero_labels") || v.abs() > if typed { 0.0 } else { 1e-12 };
    if x_every.is_none() {
        xticks.retain(|(v, _)| show_tick(*v, edited_x_step));
    }
    if y_every.is_none() {
        yticks.retain(|(v, _)| show_tick(*v, edited_y_step));
    }
    let label_chars = yticks.iter().filter(|(v, _)| show_tick(*v, edited_y_step))
        .map(|t| t.1.chars().count()).max().unwrap_or(1) as f64;
    let x_label_width = if edited_x_bounds || edited_x_step {
        xticks.iter().filter(|(v, _)| show_tick(*v, edited_x_step))
            .map(|(_, label)| super::bar::tw(label, fs)).fold(0.0, f64::max)
    } else {
        0.0
    };
    let x_label_margin = x_label_width / 2.0 + 5.0;
    let (w, h) = (640.0, 420.0 + (k - 1.0) * 60.0);
    let mut frame = Frame {
        w,
        h,
        l: (34.0 + fs * 1.4 + label_chars * fs * 0.62).max(x_label_margin),
        r: 28.0_f64.max(x_label_margin),
        t: if title.is_empty() && !title_blank { 24.0 } else { 34.0 + fs * 1.4 },
        b: 22.0 + fs * 1.9 + if xt.is_empty() && !x_blank { 0.0 } else { fs * 1.7 },
        x0: ax0,
        x1: ax1,
        y0: ay0,
        y1: ay1,
    };
    if p.b("square_plot"){frame.h=frame.w-frame.l-frame.r+frame.t+frame.b;}
    let x_minimum = new_x.filter(|_| x_every.is_none() && p.s("x_ticks").trim().is_empty()).map_or(1, |axis| {
        ((x_label_width + fs * 0.3) * axis.intervals() as f64 / (frame.right() - frame.left())).ceil().max(1.0) as usize
    });
    let y_minimum = new_y.filter(|_| y_every.is_none() && p.s("y_ticks").trim().is_empty()).map_or(1, |axis| {
        (fs * 1.3 * axis.intervals() as f64 / (frame.bottom() - frame.top())).ceil().max(1.0) as usize
    });
    number_tick_labels(&mut xticks, x_every.unwrap_or(x_minimum));
    number_tick_labels(&mut yticks, y_every.unwrap_or(y_minimum));
    xticks.retain(|(v, _)| show_tick(*v, edited_x_step));
    yticks.retain(|(v, _)| show_tick(*v, edited_y_step));
    let (rotate_x_numbers, x_tick_size, rotated_width) = if x_every.is_some_and(|n| n > 0) {
        let spacing = label_spacing(&xticks, |v| new_x.map_or_else(
            || frame.px(v),
            |axis| axis.fraction(v) * (frame.right() - frame.left()),
        ));
        let widest = xticks.iter().map(|(_, label)| super::bar::tw(label, fs)).fold(0.0, f64::max);
        if spacing < widest + fs * 0.3 {
            let size = fs.min(spacing / 1.15);
            (true, size, widest * size / fs)
        } else {
            (false, fs, 0.0)
        }
    } else {
        (false, fs, 0.0)
    };
    let y_tick_size = if y_every.is_some_and(|n| n > 0) {
        let spacing = label_spacing(&yticks, |v| new_y.map_or_else(
            || frame.py(v),
            |axis| axis.fraction(v) * (frame.bottom() - frame.top()),
        ));
        fs.min(spacing / 1.3)
    } else {
        fs
    };
    if rotate_x_numbers {
        let extra = (rotated_width - fs).max(0.0) + 5.0;
        frame.b += extra;
        frame.h += extra;
    }
    let (xext,yext)=if p.s("axis_style")!="None" {
        (p.f("axis_x_extension").clamp(0.0,4.0)*xs/(ax1-ax0)*(frame.right()-frame.left()),p.f("axis_y_extension").clamp(0.0,4.0)*ys/(ay1-ay0)*(frame.bottom()-frame.top()))
    } else {(0.0,0.0)};
    let ends=p.s("axis_style")!="None";
    let (x_end,y_end)=if ends {(p.s("x_end_label").trim().to_string(),p.s("y_end_label").trim().to_string())} else {(String::new(),String::new())};
    let arrows=ends&&p.b("axis_arrows");
    // Room past the axis ends for an end letter.
    let y_above=p.s("y_title_at")=="Across, above the axis";
    let (xroom,yroom)=(if x_end.is_empty(){0.0}else{fs*1.6},if y_end.is_empty()&&!y_above{0.0}else{fs*1.5});
    // Preserve the plot's size and mapping. Only the new upper/right margin grows.
    frame.t+=yext+yroom;frame.h+=yext+yroom;
    let px = |v| new_x.map_or_else(|| frame.px(v), |axis| frame.left() + axis.fraction(v) * (frame.right() - frame.left()));
    let py = |v| new_y.map_or_else(|| frame.py(v), |axis| frame.bottom() - axis.fraction(v) * (frame.bottom() - frame.top()));
    let answers = p.b(SHOW_ANSWERS);
    let f = fit(&pts);
    let line = if p.s("fit_source") == "Typed equation" {
        typed_line(p.s("fit_equation"))
    } else {
        f
    };
    let eq_blank = p.b("fit") && p.b("eq_blank");
    let decimals = if p.0.contains_key("answer_decimals") {
        p.i("answer_decimals").clamp(0, 4)
    } else {
        DEFAULT_DECIMAL_PLACES
    };
    let scale = 10.0_f64.powi(decimals as i32);
    let eq_text = if answers && p.b("fit") && p.b("eq") && !eq_blank {
        line.as_ref().map(|line| equation(line, scale))
    } else {
        None
    };
    let (eq_footer, eq_plate) = if p.s("eq_position") == "Below plot" {
        (eq_text, None)
    } else {
        (None, eq_text)
    };
    let r_text = if answers && p.b("rval") {
        f.and_then(|f| f.r).map(|r| {
            let (label, value) = if p.s("r_statistic") == "r squared" {
                ("r\u{b2}", r * r)
            } else {
                ("r", r)
            };
            format!("{label} = {}", chart::fmt(rounded(value, scale)))
        })
    } else {
        None
    };
    let (r_footer, r_plate) = if p.s("r_position") == "Below plot" {
        (r_text, None)
    } else {
        (None, r_text)
    };
    let equation_row = eq_blank || eq_footer.is_some();
    let footer_height = match (equation_row, r_footer.is_some()) {
        (true, true) => fs * 3.85,
        (false, false) => 0.0,
        _ => fs * 2.3,
    };
    let mut d = Doc::new(frame.w+xext+xroom, frame.h + footer_height);
    let mut captured = capture.then(|| diagnostics::Capture::new(pts.len(), p.s("axis_style"), p.b("grid")));
    d.defs(&fills.defs());
    let blank_half_width = (fs * 7.0).min((frame.right() - frame.left()) * 0.35);
    if title_blank {
        let y = 14.0 + fs * 1.4;
        d.line(w / 2.0 - blank_half_width, y, w / 2.0 + blank_half_width, y, INK, 1.4);
    } else if !title.is_empty() {
        chart::text(&mut d, w / 2.0, 14.0 + fs * 1.4, fs * 1.3, "middle", title);
    }
    let grid_weight = if p.b("grid") { p.s("grid_weight") } else { "Standard" };
    let subdivisions = if p.b("grid") { minor_divisions(p.s("minor_gridlines")) } else { 1 };
    let (grid_width, grid_shade) = match (grid_weight, fills.is_print()) {
        ("Light", false) => (0.7, Some("#e9ecf1")),
        ("Light", true) => (0.7, Some("#ececec")),
        ("Bold", false) => (1.8, Some("#949cab")),
        ("Bold", true) => (1.8, Some("#666666")),
        _ => (1.0, None),
    };
    let custom=manual||edited_x_step||edited_y_step||rotate_x_numbers||y_tick_size!=fs||grid_shade.is_some()||subdivisions>1||explicit_grid||xext>0.0||yext>0.0||p.i("x_major_every")>1||p.i("y_major_every")>1||p.s("grid_directions")=="Both"||p.s("grid_color")!="#dfe3ea"||p.s("axis_style")!="Left and bottom"||p.f("axis_width")!=2.0||!p.b("tick_marks")||!p.b("zero_labels")||!p.s("x_ticks").trim().is_empty()||!p.s("y_ticks").trim().is_empty()||arrows||!x_end.is_empty()||!y_end.is_empty()||y_above;
    if !custom {
        let from = d.len();
        chart::axes(&mut d, &frame, &AxesOpts { xticks: &xticks, yticks: &yticks, grid: p.b("grid"), x_title: xt, y_title: yt, fs });
        if let Some(c) = &mut captured { c.legacy_axes(d.fragment(from), if p.b("grid") { yticks.len() } else { 0 }); }
    }
    else {
        let grid_paint_for = |key| {
            let colour = p.s(key);
            if let Some(shade) = grid_shade && colour == chart::GRID {
                Cow::Borrowed(shade)
            } else {
                grid_paint(colour, fills.is_print())
            }
        };
        let major_colour = grid_paint_for("grid_color");
        let minor_colour = grid_paint_for("minor_grid_color");
        let grid_colour = |v: f64, step: f64, key: &str| {
            if ((v / step).round() as i64).rem_euclid(p.i(key).max(1)) == 0 { major_colour.as_ref() } else { minor_colour.as_ref() }
        };
        let from = d.len();
        if p.b("grid") {
            let both = p.s("grid_directions") == "Both";
            if subdivisions > 1 {
                let fine_shade = if p.s("minor_grid_color") != chart::GRID {
                    minor_colour.as_ref()
                } else {
                    match (grid_weight, fills.is_print()) {
                        ("Bold", false) => "#b4bcc9",
                        ("Bold", true) => "#ababab",
                        ("Light", false) => "#edf0f4",
                        ("Light", true) => "#efefef",
                        (_, false) => "#e7eaf0",
                        (_, true) => "#e8e8e8",
                    }
                };
                let fine_width = grid_width * 0.55;
                let yblocks: Cow<'_, [chart::Tick]> = if explicit_grid {
                    Cow::Owned(new_y.map_or_else(
                        || grid_ticks(ay0, ay1, ys, edited_y_bounds.then_some(ay0), false),
                        |axis| axis.ticks(ay0, ay1),
                    ))
                } else {
                    Cow::Borrowed(&ygrid)
                };
                for y in minor_grid_positions(&yblocks, ys, (gy0, gy1), subdivisions, py) {
                    d.line(px(gx0), y, px(gx1), y, fine_shade, fine_width);
                }
                if both {
                    let xblocks: Cow<'_, [chart::Tick]> = if explicit_grid {
                        Cow::Owned(new_x.map_or_else(
                            || grid_ticks(ax0, ax1, xs, edited_x_bounds.then_some(ax0), false),
                            |axis| axis.ticks(ax0, ax1),
                        ))
                    } else {
                        Cow::Borrowed(&xgrid)
                    };
                    for x in minor_grid_positions(&xblocks, xs, (gx0, gx1), subdivisions, px) {
                        d.line(x, py(gy1), x, py(gy0), fine_shade, fine_width);
                    }
                }
            }
            for (v, _) in &ygrid {
                let y = py(*v);
                d.line(px(gx0), y, px(gx1), y, grid_colour(*v, ys, "y_major_every"), grid_width);
            }
            if both {
                for (v, _) in &xgrid {
                    let x = px(*v);
                    d.line(x, py(gy1), x, py(gy0), grid_colour(*v, xs, "x_major_every"), grid_width);
                }
            }
        }
        if let Some(c) = &mut captured { c.grid(d.fragment(from)); }
        let from = d.len();
        if p.s("axis_style")!="None" {
            if arrows {d.arrow(frame.left(),frame.bottom(),frame.right()+xext,frame.bottom(),INK,p.f("axis_width").max(0.5));d.arrow(frame.left(),frame.bottom(),frame.left(),frame.top()-yext,INK,p.f("axis_width").max(0.5));}
            else {d.line(frame.left(),frame.bottom(),frame.right()+xext,frame.bottom(),INK,p.f("axis_width"));d.line(frame.left(),frame.top()-yext,frame.left(),frame.bottom(),INK,p.f("axis_width"));}
            if p.s("axis_style")=="Box"{d.line(frame.left(),frame.top(),frame.right(),frame.top(),INK,p.f("axis_width"));d.line(frame.right(),frame.top(),frame.right(),frame.bottom(),INK,p.f("axis_width"));}
        }
        if let Some(c) = &mut captured {
            let roles: &[&str] = match p.s("axis_style") {
                "None" => &[], "Box" => &["bottom", "left", "top", "right"], _ => &["bottom", "left"],
            };
            c.axes(d.fragment(from), roles);
            if arrows { c.arrows(); }
        }
        for (v, label) in &xticks {
            let x = px(*v);
            if p.b("tick_marks") {
                d.line(x, frame.bottom(), x, frame.bottom() + 6.0, INK, 1.6);
            }
            if !label.is_empty() {
                if rotate_x_numbers {
                    chart::vtext(&mut d, x + x_tick_size * 0.35, frame.bottom() + 10.0 + rotated_width / 2.0, x_tick_size, label);
                } else {
                    chart::text(&mut d, x, frame.bottom() + 8.0 + fs * 1.05, fs, "middle", label);
                }
            }
        }
        for (v, label) in &yticks {
            let y = py(*v);
            if p.b("tick_marks") {
                d.line(frame.left() - 6.0, y, frame.left(), y, INK, 1.6);
            }
            if !label.is_empty() {
                chart::text(&mut d, frame.left() - 10.0, y + y_tick_size * 0.35, y_tick_size, "end", label);
            }
        }
        if !x_end.is_empty(){chart::text(&mut d,frame.right()+xext+5.0,frame.bottom()+fs*0.35,fs*1.1,"start",&x_end);}
        if !y_end.is_empty(){chart::text(&mut d,frame.left(),frame.top()-yext-6.0,fs*1.1,"middle",&y_end);}
        if !xt.is_empty(){chart::text(&mut d,(frame.left()+frame.right())/2.0,frame.h-10.0,fs*1.1,"middle",xt);}if !yt.is_empty(){if y_above{chart::text(&mut d,frame.left()+if y_end.is_empty(){0.0}else{fs*1.2},frame.top()-yext-6.0,fs*1.1,"start",yt);}else{chart::vtext(&mut d,18.0+fs*0.2,(frame.top()+frame.bottom())/2.0,fs*1.1,yt);}}
    }
    if x_blank {
        let x = (frame.left() + frame.right()) / 2.0;
        let y = frame.h - 10.0;
        d.line(x - blank_half_width, y, x + blank_half_width, y, INK, 1.4);
    }
    if y_blank {
        if y_above {
            let x = frame.left() + if y_end.is_empty() { 0.0 } else { fs * 1.2 };
            let y = frame.top() - yext - 6.0;
            d.line(x, y, x + blank_half_width * 2.0, y, INK, 1.4);
        } else {
            let x = 18.0 + fs * 0.2;
            let y = (frame.top() + frame.bottom()) / 2.0;
            let half_height = (fs * 7.0).min((frame.bottom() - frame.top()) * 0.35);
            d.line(x, y - half_height, x, y + half_height, INK, 1.4);
        }
    }

    if answers && p.b("fit") {
        if let Some(f) = &line {
            if let Some(((xa, ya), (xb, yb))) = clip(f.slope, f.intercept, ax0, ax1, ay0, ay1) {
                let dash = fills.dash(1);
                d.raw(&format!(
                    r#"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{}" stroke-width="2.6" stroke-linecap="round"{}/>"#,
                    px(xa),
                    py(ya),
                    px(xb),
                    py(yb),
                    fills.line(1),
                    if dash.is_empty() { String::new() } else { format!(r#" stroke-dasharray="{dash}""#) }
                ));
            }
        }
    }
    let radius = if p.f("point_radius") > 0.0 { p.f("point_radius").min(64.0) } else { match p.s("point_size") {
        "Small" => 3.2,
        "Large" => 6.4,
        _ => 4.6,
    }};
    let crosses = p.s("point_mark") == "Crosses";
    let outline = p.b("point_outline");
    let color = if p.s("point_color") == "Automatic" || fills.is_print() {
        fills.series(0)
    } else {
        p.s("point_color").to_string()
    };
    for (index, (x, y)) in pts.iter().enumerate() {
        if (manual || edited_bounds) && (*x<ax0||*x>ax1||*y<ay0||*y>ay1){
            if let Some(c) = &mut captured { c.skipped(index + 1); }
            continue;
        }
        let (px, py) = (px(*x), py(*y));
        if crosses {
            let stroke = if fills.is_print() { fills.line(0) } else { &color };
            draw_cross(&mut d, px, py, radius, stroke, outline);
            if let Some(c) = &mut captured {
                c.cross_marker();
            }
        } else {
            let from = d.len();
            let ink = if fills.is_print() { PRINT_INK } else { INK };
            d.circle(px, py, radius, &color, if outline { ink } else { "none" }, if outline { 1.5 } else { 0.0 });
            if let Some(c) = &mut captured {
                c.marker(index + 1, d.fragment(from));
            }
        }
    }
    if answers {
        let mut notes: Vec<String> = Vec::new();
        if let Some(eq) = eq_plate {
            notes.push(eq);
        }
        if let Some(r) = r_plate {
            notes.push(r);
        }
        // the notes sit in the corner the line stays away from: top-left for a rising line, top-right for a falling one
        let right = line.is_some_and(|f| f.slope < 0.0) && p.b("fit");
        for (i, n) in notes.iter().enumerate() {
            let w = n.chars().count() as f64 * fs * 0.56 + 14.0;
            let y = frame.top() + 10.0 + i as f64 * (fs * 1.5);
            let (plate_x, text_x, anchor) = if right { (frame.right() - 14.0 - w, frame.right() - 14.0 - 6.0, "end") } else { (frame.left() + 14.0 - 6.0, frame.left() + 14.0, "start") };
            // a white plate keeps the note readable over gridlines and points
            d.rect(plate_x, y, w, fs * 1.4, "#fff", chart::GRID, 1.0);
            chart::text(&mut d, text_x, y + fs * 1.05, fs, anchor, n);
        }
    }
    let note_x = (frame.left() + frame.right()) / 2.0;
    let note_y = frame.h + fs * 1.25;
    if eq_blank {
        chart::text(&mut d, note_x - fs * 3.7, note_y, fs, "end", "y =");
        d.line(note_x - fs * 3.2, note_y + 1.0, note_x + fs * 5.5, note_y + 1.0, INK, 1.2);
    } else if let Some(eq) = eq_footer {
        chart::text(&mut d, note_x, note_y, fs, "middle", &eq);
    }
    if let Some(r) = r_footer {
        let y = if equation_row { note_y + fs * 1.55 } else { note_y };
        chart::text(&mut d, note_x, y, fs, "middle", &r);
    }
    let svg = d.finish();
    let svg = if fills.is_print() { neutral_chart_paints(svg) } else { svg };
    let report = captured.map(|c| c.finish(&svg)).unwrap_or(serde_json::Value::Null);
    (svg, report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Params { Params::defaults(&params()) }

    #[test]
    fn custom_markers_can_touch_an_axis_and_overlap_without_moving_data() {
        let mut p=defaults();p.set_s("axes_mode","Manual");p.set_f("xmin",0.0);p.set_f("xmax",10.0);p.set_f("xstep",1.0);p.set_f("ymin",0.0);p.set_f("ymax",10.0);p.set_f("ystep",1.0);
        p.set_s("pts","0.18,5\n0.52,5");p.set_s("point_size","Large");p.set_b("point_outline",false);p.set_b("fit",false);p.set_b("square_plot",true);
        let before=render(&p);p.set_f("point_radius",12.0);let after=render(&p);
        let old=roxmltree::Document::parse(&before).unwrap();let new=roxmltree::Document::parse(&after).unwrap();
        let circles=|doc:&roxmltree::Document|doc.descendants().filter(|n|n.has_tag_name("circle")).map(|n|["cx","cy","r"].map(|k|n.attribute(k).unwrap().parse::<f64>().unwrap())).collect::<Vec<_>>();
        let a=circles(&old);let b=circles(&new);assert_eq!(a.len(),2);assert_eq!(b.len(),2);
        assert_eq!(a.iter().map(|c|[c[0],c[1]]).collect::<Vec<_>>(),b.iter().map(|c|[c[0],c[1]]).collect::<Vec<_>>(),"changing marker radius cannot move supplied observations");
        let axis=new.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke")==Some(INK)&&n.attribute("x1")==n.attribute("x2")).map(|n|n.attribute("x1").unwrap().parse::<f64>().unwrap()).next().unwrap();
        assert!(a[0][0]-a[0][2]>axis,"the old largest preset cannot reach this axis");
        assert!(b[0][0]-b[0][2]<axis,"an explicit radius can preserve a visible marker/axis overlap");
        assert!(a[1][0]-a[0][0]>a[0][2]+a[1][2]);assert!(b[1][0]-b[0][0]<b[0][2]+b[1][2],"marker overlap changes without altering the data or inventing observations");
        assert_eq!(old.descendants().filter(|n|n.has_tag_name("line")).count(),new.descendants().filter(|n|n.has_tag_name("line")).count());
        let defs=params();let sections=crate::figures::layout::sections("scatterplot",&defs,None);
        assert!(sections.iter().any(|s|s.items.iter().any(|i|defs[*i].key=="point_radius")),"custom radius is in the existing Figures tab");
    }

    #[test]
    fn zero_custom_radius_preserves_all_legacy_size_presets() {
        for (size,radius) in [("Small",3.2),("Medium",4.6),("Large",6.4)] {
            let mut p=defaults();p.set_s("point_size",size);let before=render(&p);p.set_f("point_radius",0.0);assert_eq!(before,render(&p));
            let xml=roxmltree::Document::parse(&before).unwrap();assert!(xml.descendants().filter(|n|n.has_tag_name("circle")).all(|n|n.attribute("r").unwrap().parse::<f64>().unwrap()==radius));
        }
    }

    #[test]
    fn explicit_grid_can_stop_before_axes_and_given_points() {
        let mut p=defaults();
        p.set_s("axes_mode","Manual");p.set_f("xmin",-2.0);p.set_f("xmax",14.0);p.set_f("xstep",2.0);
        p.set_f("ymin",-1.0);p.set_f("ymax",9.0);p.set_f("ystep",1.0);
        p.set_s("grid_bounds_mode","Explicit");p.set_f("grid_xmin",0.0);p.set_f("grid_xmax",12.0);p.set_f("grid_ymin",0.0);p.set_f("grid_ymax",8.0);
        p.set_s("grid_directions","Both");p.set_s("grid_color","#777777");p.set_s("pts","13,8.5");p.set_b("fit",false);
        let svg=render(&p);let xml=roxmltree::Document::parse(&svg).unwrap();
        let val=|n:roxmltree::Node,k:&str|n.attribute(k).unwrap().parse::<f64>().unwrap();
        let grid:Vec<_>=xml.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke")==Some("#777777")).collect();
        assert_eq!(grid.len(),16,"seven vertical and nine horizontal lines, no added outer cell");
        let right=grid.iter().map(|n|val(*n,"x2")).fold(f64::NEG_INFINITY,f64::max);
        let top=grid.iter().map(|n|val(*n,"y1")).fold(f64::INFINITY,f64::min);
        let point=xml.descendants().find(|n|n.has_tag_name("circle")).unwrap();
        assert!(val(point,"cx")>right && val(point,"cy")<top,"a supplied point beyond the grid stays visible inside the axes");
        assert!(xml.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke")==Some(INK)).any(|n|val(n,"x2")>val(point,"cx")),"axis extends beyond the last gridline and point");
        assert!(!svg.contains("y = ")&&!svg.contains("r = "));
    }

    #[test]
    fn major_minor_grid_colours_preserve_lines_labels_and_data() {
        let mut p=defaults();p.set_s("axes_mode","Manual");p.set_f("xmin",-3.0);p.set_f("xmax",3.0);p.set_f("xstep",1.0);p.set_f("ymin",-0.3);p.set_f("ymax",0.3);p.set_f("ystep",0.1);
        p.set_s("grid_directions","Both");p.set_s("grid_color","#777777");p.set_s("minor_grid_color","#c7c7c7");p.set_b("fit",false);p.set_s("pts","-1,0.1\n2,-0.2");
        let before=render(&p);p.set_i("x_major_every",3);p.set_i("y_major_every",2);let after=render(&p);
        let bx=roxmltree::Document::parse(&before).unwrap();let ax=roxmltree::Document::parse(&after).unwrap();
        let texts=|x:&roxmltree::Document|x.descendants().filter(|n|n.has_tag_name("text")).map(|n|n.text().unwrap_or("").to_string()).collect::<Vec<_>>();
        assert_eq!(texts(&bx),texts(&ax),"shading does not change tick cadence or labels");
        let grids:Vec<_>=ax.descendants().filter(|n|n.has_tag_name("line")&&matches!(n.attribute("stroke"),Some("#777777"|"#c7c7c7"))).collect();
        assert_eq!(grids.len(),14);assert_eq!(grids.iter().filter(|n|n.attribute("stroke")==Some("#777777")).count(),6,"three vertical and three horizontal major lines, anchored at zero across negative/fractional values");
        let points=|x:&roxmltree::Document|x.descendants().filter(|n|n.has_tag_name("circle")).map(|n|(n.attribute("cx").unwrap().to_string(),n.attribute("cy").unwrap().to_string())).collect::<Vec<_>>();
        assert_eq!(points(&bx),points(&ax));
    }

    #[test]
    fn inactive_grid_overrides_leave_legacy_svg_unchanged() {
        let mut p=defaults();let before=render(&p);
        p.set_f("grid_xmin",123.0);p.set_f("grid_xmax",456.0);p.set_f("grid_ymin",10.0);p.set_f("grid_ymax",20.0);p.set_s("minor_grid_color","#000000");
        assert_eq!(render(&p),before,"Follow axes and every1 retain the exact previous render path");
        p.set_s("grid_bounds_mode","Explicit");p.set_f("grid_xmin",20.0);p.set_f("grid_xmax",10.0);
        assert!(render(&p).contains("explicit grid rectangle"),"reversed new controls are reported, not silently substituted");
    }

    #[test]
    fn axis_arrows_and_end_letters_are_drawn_only_when_asked() {
        // Holdout v5 (STAAR hotel costs): arrowed axes with x and y at their ends, plus centred titles.
        let mut p=defaults();
        let plain=render(&p);
        p.set_b("axis_arrows",false);p.set_s("x_end_label","");p.set_s("y_end_label","");
        assert_eq!(render(&p),plain,"the defaults keep the previous render");
        p.set_s("axes_mode","Manual");p.set_f("xmin",0.0);p.set_f("xmax",7.0);p.set_f("xstep",1.0);p.set_f("ymin",0.0);p.set_f("ymax",700.0);p.set_f("ystep",100.0);
        let before=render(&p);
        p.set_b("axis_arrows",true);p.set_s("x_end_label","x");p.set_s("y_end_label","y");
        let svg=render(&p);
        let xml=roxmltree::Document::parse(&svg).unwrap();
        assert_eq!(xml.descendants().filter(|n|n.has_tag_name("polygon")&&n.attribute("fill")==Some(INK)).count(),2,"one head per axis");
        let texts:Vec<_>=xml.descendants().filter(|n|n.has_tag_name("text")).filter_map(|n|n.text()).collect();
        assert!(texts.contains(&"x")&&texts.contains(&"y"),"{texts:?}");
        assert_ne!(svg,before);
        // Boxed axes keep their ends too (the STAAR graph is boxed); no axes have none.
        p.set_s("axis_style","Box");
        let boxed=render(&p);
        assert!(boxed.contains(">x<")&&roxmltree::Document::parse(&boxed).unwrap().descendants().filter(|n|n.has_tag_name("polygon")&&n.attribute("fill")==Some(INK)).count()==2);
        p.set_s("axis_style","None");
        let none=render(&p);
        assert!(!none.contains(">x<")&&roxmltree::Document::parse(&none).unwrap().descendants().filter(|n|n.has_tag_name("polygon")&&n.attribute("fill")==Some(INK)).count()==0);
    }

    #[test]
    fn axis_stroke_extensions_do_not_expand_the_grid_or_move_data_relative_to_it() {
        let mut p=defaults();p.set_s("axes_mode","Manual");p.set_f("xmin",0.0);p.set_f("xmax",24.0);p.set_f("xstep",3.0);p.set_f("ymin",0.0);p.set_f("ymax",8.0);p.set_f("ystep",2.0);p.set_s("grid_directions","Both");p.set_s("grid_color","#777777");p.set_s("pts","21,6");p.set_b("fit",false);p.set_b("tick_marks",false);
        let old=render(&p);p.set_f("axis_x_extension",0.75);p.set_f("axis_y_extension",0.5);let new=render(&p);
        let oldx=roxmltree::Document::parse(&old).unwrap();let newx=roxmltree::Document::parse(&new).unwrap();
        let grid=|x:&roxmltree::Document|x.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke")==Some("#777777")).count();
        assert_eq!(grid(&oldx),14);assert_eq!(grid(&newx),14,"axis extensions do not create another cell or gridline");
        let num=|n:roxmltree::Node,k:&str|n.attribute(k).unwrap().parse::<f64>().unwrap();
        let point=|x:&roxmltree::Document|{let n=x.descendants().find(|n|n.has_tag_name("circle")).unwrap();(num(n,"cx"),num(n,"cy"))};
        let a=point(&oldx);let b=point(&newx);assert_eq!(a.0,b.0);
        let lower=|x:&roxmltree::Document|x.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke")==Some("#777777")).map(|n|num(n,"y2")).fold(f64::NEG_INFINITY,f64::max);
        assert!(((lower(&newx)-b.1)-(lower(&oldx)-a.1)).abs()<0.011,"data mapping relative to the grid is unchanged");
        let right=newx.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke")==Some("#777777")).map(|n|num(n,"x2")).fold(f64::NEG_INFINITY,f64::max);
        assert!(newx.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke")==Some(INK)).any(|n|num(n,"x2")>right));
        let defs=params();let sections=crate::figures::layout::sections("scatterplot",&defs,None);
        for key in ["axis_x_extension","axis_y_extension","grid_bounds_mode","grid_xmin","grid_xmax","grid_ymin","grid_ymax","x_major_every","y_major_every","minor_grid_color"] {assert!(sections.iter().any(|s|s.items.iter().any(|i|defs[*i].key==key)),"Figures tab exposes {key}");}
    }

    #[test]
    fn manual_million_axes_keep_exact_tick_labels_full_grid_and_plain_points() {
        let mut p=defaults();p.set_s("axes_mode","Manual");p.set_f("xmin",0.0);p.set_f("xmax",100.0);p.set_f("xstep",10.0);p.set_f("ymin",0.0);p.set_f("ymax",5_000_000.0);p.set_f("ystep",500_000.0);p.set_s("x_ticks","20,40,60,80");p.set_s("y_ticks","1000000,2000000,3000000,4000000");p.set_s("pts","20,1000000\n80,4000000");p.set_s("x_title","");p.set_s("y_title","");p.set_b("fit",false);p.set_b("zero_labels",false);p.set_s("grid_directions","Both");p.set_s("grid_color","#777777");p.set_b("point_outline",false);p.set_s("point_color","#0000ff");p.set_b("tick_marks",false);p.set_b("square_plot",true);
        let s=render(&p);let xml=roxmltree::Document::parse(&s).unwrap();let ts:Vec<_>=xml.descendants().filter(|n|n.has_tag_name("text")).map(|n|n.text().unwrap()).collect();
        assert_eq!(ts,vec!["20","40","60","80","1000000","2000000","3000000","4000000"]);
        let lines:Vec<_>=xml.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke")==Some("#777777")).collect();assert_eq!(lines.len(),22);
        assert!(lines.iter().any(|n|n.attribute("x1")==n.attribute("x2")));assert!(lines.iter().any(|n|n.attribute("y1")==n.attribute("y2")));
        let pts:Vec<_>=xml.descendants().filter(|n|n.has_tag_name("circle")).collect();assert_eq!(pts.len(),2);for p in pts{assert_eq!(p.attribute("fill"),Some("#0000ff"));assert_eq!(p.attribute("stroke"),Some("none"));}
        assert!(!s.contains("y = ")&&!s.contains("r = "));
    }

    #[test]
    fn manual_blank_grid_has_no_synthetic_points_or_answers() {
        let mut p = defaults();
        p.set_s("pts", "");
        p.set_s("x_title", "");
        p.set_s("y_title", "");
        p.set_b("zero_labels", false);
        p.set_b("eq", true);
        p.set_b("rval", true);
        let blank = render(&p);
        assert_eq!(blank.matches(">10<").count(), 2, "both blank axes extend to 10");
        assert!(!blank.contains("<circle") && !blank.contains("Enter some"));
        assert!(!blank.contains("y = ") && !blank.contains("r = "));
        p.set_b(SHOW_ANSWERS, false);
        assert_eq!(blank, render(&p), "the blank plot works as a student copy");
        p.set_s("axes_mode", "Manual");
        assert_eq!(blank, render(&p), "manual axes start with the same scale");
        p.set_f("xmax", p.f("xmin"));
        assert!(render(&p).contains("Manual axes need"));
    }

    #[test]
    fn fit_recovers_an_exact_line_and_its_correlation() {
        let f = fit(&[(0.0, 1.0), (1.0, 3.0), (2.0, 5.0), (3.0, 7.0)]).unwrap();
        assert!((f.slope - 2.0).abs() < 1e-12 && (f.intercept - 1.0).abs() < 1e-12);
        assert_eq!(f.r, Some(1.0));
        let neg = fit(&[(0.0, 9.0), (1.0, 6.0), (2.0, 3.0)]).unwrap();
        assert_eq!(neg.r, Some(-1.0));
    }

    #[test]
    fn fit_refuses_what_has_no_line() {
        assert!(fit(&[]).is_none() && fit(&[(1.0, 1.0)]).is_none());
        assert!(fit(&[(2.0, 1.0), (2.0, 5.0)]).is_none(), "a vertical set has no slope");
        let flat = fit(&[(0.0, 4.0), (1.0, 4.0), (2.0, 4.0)]).unwrap();
        assert_eq!((flat.slope, flat.r), (0.0, None), "a flat set has a line but no r");
        assert!(fit(&[(0.0, 0.0), (1e300, 1e300), (2e300, -1e300)]).is_none(), "overflow is not a line");
    }

    #[test]
    fn fit_matches_the_generator() {
        let pts = data::generate_pairs(500, 5, 10.0, 3.0, 2.5, 4.0, 1.0, 3);
        let f = fit(&pts).unwrap();
        assert!((f.slope - 2.5).abs() < 0.1 && f.r.unwrap() > 0.95, "{f:?}");
    }

    #[test]
    fn equations_read_naturally() {
        let eq = |m, b| equation(&Fit { slope: m, intercept: b, r: None }, 1000.0);
        assert_eq!(eq(2.0, 1.0), "y = 2x + 1");
        assert_eq!(eq(1.0, -3.5), "y = x \u{2212} 3.5");
        assert_eq!(eq(-1.0, 0.0), "y = \u{2212}x");
        assert_eq!(eq(0.0, 4.25), "y = 4.25");
        assert_eq!(eq(0.12345, 10.0), "y = 0.123x + 10");
    }

    #[test]
    fn axis_ranges_have_air_around_the_data() {
        let (a, b, step) = axis_range(1.0, 9.0);
        assert!(a < 1.0 && b > 9.0 && step > 0.0);
        let (a, b, _) = axis_range(5.0, 5.0);
        assert!(a < 5.0 && b > 5.0, "no spread still has a range");
        let (a, b, _) = axis_range(0.0, 10.0);
        assert!(a < 0.0 && b > 10.0, "points on a tick are not on the frame");
    }

    #[test]
    fn typed_axis_bounds_can_override_each_endpoint_independently() {
        assert_eq!(axis_with_bounds((0.0, 10.0, 2.0), "-2", ""), Some((-2.0, 10.0, 2.0)));
        assert_eq!(axis_with_bounds((50.0, 100.0, 10.0), "", "110"), Some((50.0, 110.0, 10.0)));
        assert!(axis_with_bounds((0.0, 10.0, 2.0), "12", "10").is_none());
        let mut p = defaults();
        p.set_s("x_from", "-2");
        p.set_s("x_to", "12");
        let svg = render(&p);
        assert!(svg.contains(">−2</text>") && svg.contains(">12</text>") && svg.contains(">50</text>"));
        p.set_s("y_from", "40");
        p.set_s("y_to", "110");
        let svg = render(&p);
        assert!(svg.contains(">40</text>") && svg.contains(">110</text>"));
        p.set_s("x_from", "2.1");
        p.set_s("x_to", "3.1");
        let narrow = render(&p);
        assert!(narrow.contains(">2.1</text>") && narrow.contains(">3.1</text>"));
        p.set_s("x_from", "-2");
        p.set_s("x_to", "12.01");
        let partial_interval = render(&p);
        assert!(partial_interval.contains(">12.01</text>") && !partial_interval.contains(">12</text>"));
        let (lo, hi, step) = axis_with_bounds((0.0, 10.0, 2.0), "-2", "112").unwrap();
        assert!(grid_ticks(lo, hi, step, Some(lo), true).len() <= 13);
        let irregular = grid_ticks(0.1, 23.15, 2.0, Some(0.1), true);
        let last_two = &irregular[irregular.len() - 2..];
        assert_eq!(last_two[1].0, 23.15);
        assert!(last_two[1].0 - last_two[0].0 >= 2.0);
    }

    #[test]
    fn typed_count_by_changes_the_intervals_on_only_one_axis() {
        let mut p = defaults();
        p.set_s("x_count_by", "2.5");
        let x = render(&p);
        assert!(x.contains(">2.5</text>") && x.contains(">7.5</text>") && x.contains(">60</text>"));
        p.set_s("y_count_by", "25");
        let both = render(&p);
        assert!(both.contains(">75</text>") && !both.contains(">60</text>") && both.contains(">2.5</text>"));
        assert_eq!(both.matches("<circle").count(), x.matches("<circle").count());
        let axis = (0.0, 10.0, 2.0);
        let range = |input, end| axis_with_step(axis, input, end).as_ref().map(TypedAxis::range);
        assert_eq!(range("1/5", None), Some((0.0, 10.0, 0.2)));
        assert_eq!(range("3", None), Some((0.0, 12.0, 3.0)));
        assert_eq!(range("3", Some(9.0)), Some((0.0, 9.0, 3.0)));
        assert_eq!(range("12", None), Some((0.0, 12.0, 12.0)));
        let fractional = axis_with_step((0.0, 1.0, 1.0), "1/3", None).unwrap();
        assert_eq!(fractional.range().1, 1.0);
        assert_eq!(fractional.intervals(), 3);
        assert!(axis_with_step(axis, "-2", None).is_none() && axis_with_step(axis, "0", None).is_none());
        p.set_s("x_count_by", "0.1");
        assert!(count_by_warning(&p, "x_count_by").is_some());
        assert!(count_by_warning(&p, "y_count_by").is_none());
        let fallback = render(&p);
        p.set_s("x_count_by", "");
        assert_eq!(fallback, render(&p), "the validation note stays in the editor");
        assert!(fallback.contains(">10</text>") && fallback.contains(">75</text>"));
        assert_eq!(fallback.matches("<circle").count(), both.matches("<circle").count());
    }

    #[test]
    fn long_typed_interval_labels_fit_in_the_canvas() {
        let mut p = defaults();
        p.set_s("x_from", "0");
        p.set_s("x_to", "10");
        p.set_s("x_count_by", "3.333333");
        for size in ["Medium", "Large"] {
            p.set_s("label_size", size);
            let svg = render(&p);
            assert!(svg.contains(">13.333332</text>"));
            let png = crate::figures::to_png(&svg, 1.5).unwrap();
            let img = image::load_from_memory(&png).unwrap().to_rgba8();
            let right = img.width() - 1;
            assert!((0..img.height()).all(|y| img.get_pixel(right, y)[0] >= 248));
        }
    }

    #[test]
    fn typed_intervals_keep_the_endpoint_at_decimal_offsets() {
        for (lo, hi, input, count) in [
            (2024.0, 2024.0004, "0.0001", 4),
            (100000000.0, 100000000.3, "0.1", 3),
        ] {
            let axis = axis_with_step((lo, hi, 1.0), input, None).unwrap();
            let ticks = axis.ticks(lo, axis.range().1);
            assert_eq!(ticks.len(), count + 1);
            let (end, _) = ticks.last().unwrap();
            assert_eq!(*end, hi);
        }
        let lo = 1e12;
        let axis = axis_with_step((lo, 1000000000000.0022, 1.0), "0.001", None).unwrap();
        assert_eq!(axis.range().1, 1000000000000.003);
        let ticks = axis.ticks(lo, axis.range().1);
        assert_eq!(ticks.len(), 4);
        for (i, (value, _)) in ticks.iter().enumerate() {
            assert_eq!(axis.fraction(*value), i as f64 / 3.0);
        }
        let axis = axis_with_step((0.1, 0.4, 0.1), "0.1", None).unwrap();
        let clipped = axis.ticks(0.1, 0.3);
        assert_eq!(clipped.iter().map(|(_, label)| label.as_str()).collect::<Vec<_>>(), ["0.1", "0.2", "0.3"]);

        let axis = axis_with_step((10.000001, 10.000002, 1.0), "0.000001", None).unwrap();
        assert_eq!(axis.range().1, 10.000002);
        assert_eq!(axis.intervals(), 1);
        let axis = axis_with_step((2024.0001, 2024.0005, 1.0), "0.0001", None).unwrap();
        assert_eq!(axis.intervals(), 4);
        let axis = axis_with_step((2024.0005, 2024.0013, 1.0), "0.0001", None).unwrap();
        assert_eq!(axis.ticks(2024.0005, 2024.001).last().unwrap().1, "2024.001");
    }

    #[test]
    fn typed_fine_intervals_have_distinct_labels() {
        let mut p = defaults();
        p.set_s("pts", "");
        p.set_s("x_from", "0");
        p.set_s("x_to", "0.0000002");
        p.set_s("x_count_by", "0.0000001");
        let svg = render(&p);
        assert!(svg.contains(">1e−7</text>") && svg.contains(">2e−7</text>"));
        p.set_s("x_from", "0.0000015");
        p.set_s("x_to", "0.0000045");
        p.set_s("x_count_by", "0.000001");
        let svg = render(&p);
        for label in ["0.0000015", "0.0000025", "0.0000035", "0.0000045"] {
            assert!(svg.contains(&format!(">{label}</text>")));
        }
        p.set_s("x_from", "0");
        p.set_s("x_to", "1e-12");
        p.set_s("x_count_by", "2e-13");
        p.set_b("zero_labels", false);
        let svg = render(&p);
        assert!(!svg.contains(">0</text>"));
        assert!(svg.contains(">2e−13</text>") && svg.contains(">1e−12</text>"));
        p.set_s("x_from", "-0.3");
        p.set_s("x_to", "0.3");
        p.set_s("x_count_by", "0.1");
        p.set_b("zero_labels", true);
        let svg = render(&p);
        for label in ["−0.3", "−0.2", "−0.1", "0", "0.1", "0.2", "0.3"] {
            assert!(svg.contains(&format!(">{label}</text>")));
        }
        assert!(!svg.contains("e−17"), "round-off at zero must not become a tick label");
    }

    #[test]
    fn numbering_each_axis_keeps_grid_and_data_positions() {
        let mut p = defaults();
        p.set_s("x_from", "0");
        p.set_s("x_to", "10");
        p.set_s("x_count_by", "1");
        p.set_s("y_from", "50");
        p.set_s("y_to", "100");
        p.set_s("y_count_by", "5");
        p.set_s("grid_directions", "Both");
        let geometry = |svg: &str| {
            svg.split('<').filter(|tag| tag.starts_with("line ") || tag.starts_with("circle "))
                .map(str::to_string).collect::<Vec<_>>()
        };
        let baseline = geometry(&render(&p));
        p.set_s("x_numbers", "Every 2nd line");
        p.set_s("y_numbers", "Every 5th line");
        let svg = render(&p);
        for label in ["0", "2", "4", "6", "8", "10", "50", "75", "100"] {
            assert!(svg.contains(&format!(">{label}</text>")));
        }
        for label in ["1", "3", "5", "7", "9", "55", "60", "70", "80", "90"] {
            assert!(!svg.contains(&format!(">{label}</text>")));
        }
        assert_eq!(geometry(&svg), baseline);

        p.set_s("x_numbers", "Every 10th line");
        p.set_s("y_numbers", "No numbers");
        let svg = render(&p);
        let doc = roxmltree::Document::parse(&svg).unwrap();
        let labels: Vec<_> = doc.descendants().filter(|n| n.has_tag_name("text")).filter_map(|n| n.text()).collect();
        assert_eq!(labels, ["0", "10", "Hours studied", "Score"]);
        assert_eq!(geometry(&svg), baseline);

        p.set_s("x_numbers", "Automatic");
        p.set_s("x_ticks", "1, 9");
        let svg = render(&p);
        assert!(svg.contains(">1</text>") && svg.contains(">9</text>") && !svg.contains(">10</text>"));
    }

    #[test]
    fn dense_axes_keep_the_selected_numbering_interval() {
        let mut p = defaults();
        p.set_s("pts", "");
        p.set_s("x_from", "100000");
        p.set_s("x_to", "100050");
        p.set_s("x_count_by", "1");
        p.set_s("x_numbers", "Every 2nd line");
        let svg = render(&p);
        for value in 100000..=100050 {
            assert_eq!(svg.contains(&format!(">{value}</text>")), value % 2 == 0);
        }
        p.set_s("x_numbers", "Every line");
        let svg = render(&p);
        for value in 100000..=100050 {
            assert!(svg.contains(&format!(">{value}</text>")));
        }

        p.set_s("x_from", "0");
        p.set_s("x_to", "10");
        p.set_s("x_count_by", "0.2");
        p.set_s("x_numbers", "Automatic");
        p.set_b("zero_labels", false);
        let svg = render(&p);
        assert!(svg.contains(">0.2</text>") && svg.contains(">0.8</text>"));
        assert!(!svg.contains(">0.6</text>"));
    }

    #[test]
    fn grid_weight_changes_only_the_grid_paint() {
        let mut p = defaults();
        p.set_s("grid_directions", "Both");
        let lines = |svg: &str, stroke: &str, width: &str| {
            let doc = roxmltree::Document::parse(svg).unwrap();
            doc.descendants().filter(|n| n.has_tag_name("line")
                && n.attribute("stroke") == Some(stroke)
                && n.attribute("stroke-width") == Some(width))
                .map(|n| ["x1", "y1", "x2", "y2"].map(|key| n.attribute(key).unwrap().to_string()))
                .collect::<Vec<_>>()
        };
        let standard = render(&p);
        let positions = lines(&standard, chart::GRID, "1");
        assert!(!positions.is_empty());
        let shapes = |svg: &str| {
            svg.split('<').filter(|tag| tag.starts_with("circle ") || tag.contains(r#"stroke-width="2.6""#))
                .map(str::to_string).collect::<Vec<_>>()
        };
        for (weight, colour, width) in [("Light", "#e9ecf1", "0.7"), ("Bold", "#949cab", "1.8")] {
            p.set_s("grid_weight", weight);
            let svg = render(&p);
            assert_eq!(lines(&svg, colour, width), positions);
            assert_eq!(shapes(&svg), shapes(&standard));
        }
        p.set_s("style", "Print");
        assert_eq!(lines(&render(&p), "#666666", "1.8"), positions);
        p.set_b("grid", false);
        let hidden = render(&p);
        p.set_s("grid_weight", "Light");
        assert_eq!(render(&p), hidden);
    }

    #[test]
    fn minor_grid_divides_blocks_without_changing_major_lines() {
        let mut p = defaults();
        p.set_s("pts", "");
        p.set_s("grid_directions", "Both");
        let standard = render(&p);
        for (choice, divisions) in [("2 per block", 2), ("4 per block", 4), ("5 per block", 5)] {
            p.set_s("minor_gridlines", choice);
            let svg = render(&p);
            let doc = roxmltree::Document::parse(&svg).unwrap();
            let fine: Vec<_> = doc.descendants()
                .filter(|n| n.has_tag_name("line") && n.attribute("stroke") == Some("#e7eaf0"))
                .collect();
            let (horizontal, vertical): (Vec<_>, Vec<_>) = fine.iter().partition(|n| n.attribute("y1") == n.attribute("y2"));
            assert_eq!(horizontal.len(), 10 * (divisions - 1));
            assert_eq!(vertical.len(), 10 * (divisions - 1));
            let x = |node: &roxmltree::Node<'_, '_>| node.attribute("x1").unwrap().parse::<f64>().unwrap();
            let first_block = (0..divisions - 1).map(|i| x(&vertical[i])).collect::<Vec<_>>();
            let major: Vec<_> = doc.descendants().filter(|n| n.has_tag_name("line") &&
                n.attribute("stroke") == Some(chart::GRID) && n.attribute("x1") == n.attribute("x2")).collect();
            for (i, fine) in first_block.iter().enumerate() {
                let expected = x(&major[0]) + (x(&major[1]) - x(&major[0])) * (i + 1) as f64 / divisions as f64;
                assert!((fine - expected).abs() < 0.015);
            }
            let without_fine = svg.split('<').filter(|tag| !tag.contains("#e7eaf0")).collect::<Vec<_>>().join("<");
            assert_eq!(without_fine, standard);
        }
        p.set_s("grid_directions", "Horizontal");
        assert_eq!(render(&p).matches(r##"stroke="#e7eaf0""##).count(), 40);
        p.set_b("grid", false);
        let off = render(&p);
        p.set_s("minor_gridlines", "None");
        assert_eq!(render(&p), off);

        let ticks = chart::ticks(0.0, 3.0, 1.0);
        let clipped = minor_grid_positions(&ticks, 1.0, (0.4, 2.3), 4, |v| v);
        assert_eq!(clipped, [0.5, 0.75, 1.25, 1.5, 1.75, 2.25]);
    }

    #[test]
    fn clipping_keeps_the_line_inside_the_box() {
        let ((xa, ya), (xb, yb)) = clip(1.0, 0.0, 0.0, 10.0, 2.0, 8.0).unwrap();
        assert_eq!((xa, ya, xb, yb), (2.0, 2.0, 8.0, 8.0));
        assert!(clip(0.0, 20.0, 0.0, 10.0, 0.0, 10.0).is_none(), "a flat line above the box");
        assert!(clip(1.0, 50.0, 0.0, 10.0, 0.0, 10.0).is_none(), "a line that misses the box");
        assert_eq!(clip(0.0, 5.0, 0.0, 10.0, 0.0, 10.0).unwrap(), ((0.0, 5.0), (10.0, 5.0)));
    }

    #[test]
    fn typed_slope_intercept_line_controls_the_fit_stroke() {
        for (text, slope, intercept) in [
            ("y = 3x + 65", 3.0, 65.0),
            ("Y = −X", -1.0, 0.0),
            ("y = 1/2 * x - 2.5", 0.5, -2.5),
            ("y = 1e-2x + 1e+1", 0.01, 10.0),
            ("y = 3", 0.0, 3.0),
        ] {
            assert_eq!(typed_line(text), Some(Fit { slope, intercept, r: None }));
        }
        for text in ["", "x = 4", "y = 1/0x", "y = 3x^2", "y = 2+3x", "y = 3x + NaN"] {
            assert_eq!(typed_line(text), None, "{text:?}");
        }

        let mut p = defaults();
        p.set_s("fit_source", "Typed equation");
        p.set_s("fit_equation", "y = 3x + 65");
        p.set_b("eq", true);
        let key = render(&p);
        assert!(key.contains("y = 3x + 65") && key.contains("stroke-width=\"2.6\""));
        p.set_b(SHOW_ANSWERS, false);
        let student = render(&p);
        assert!(!student.contains("y = ") && !student.contains("stroke-width=\"2.6\""));
    }

    #[test]
    fn default_draws_every_point() {
        let p = defaults();
        let svg = render(&p);
        assert_eq!(svg.matches("<circle").count(), data::pairs(p.s("pts")).len());
        assert!(svg.contains("stroke-width=\"2.6\""), "the line of best fit");
    }

    #[test]
    fn crosses_keep_the_same_observation_centers_in_a_student_copy() {
        let mut p = defaults();
        p.set_b("point_outline", false);
        p.set_b(SHOW_ANSWERS, false);
        let dots = render(&p);
        p.set_s("point_mark", "Crosses");
        let (crosses, report) = render_with_diagnostics(&p);
        let dots = roxmltree::Document::parse(&dots).unwrap();
        let crosses = roxmltree::Document::parse(&crosses).unwrap();
        let number = |n: roxmltree::Node, key| n.attribute(key).unwrap().parse::<f64>().unwrap();
        let centers = dots.descendants().filter(|n| n.has_tag_name("circle"))
            .map(|n| (number(n, "cx"), number(n, "cy"))).collect::<Vec<_>>();
        let diagonals = crosses.descendants().filter(|n| {
            n.has_tag_name("line") && n.attribute("x1") != n.attribute("x2")
                && n.attribute("y1") != n.attribute("y2")
        }).collect::<Vec<_>>();
        assert!(!crosses.descendants().any(|n| n.has_tag_name("circle")));
        assert_eq!(diagonals.len(), centers.len() * 2);
        for ((x, y), lines) in centers.iter().zip(diagonals.chunks_exact(2)) {
            assert!(number(lines[0], "y2") > number(lines[0], "y1"));
            assert!(number(lines[1], "y2") < number(lines[1], "y1"));
            for &line in lines {
                assert!(((number(line, "x1") + number(line, "x2")) / 2.0 - x).abs() <= 0.011);
                assert!(((number(line, "y1") + number(line, "y2")) / 2.0 - y).abs() <= 0.011);
            }
        }
        assert_eq!(report["counts"]["emitted"], centers.len());
        assert_eq!(report["status"], "partial", "circle envelope diagnostics only analyze dots");
    }

    #[test]
    fn parenthesized_pairs_match_ordinary_rows_and_keep_input_precision() {
        let mut p = defaults();
        p.set_s("pts", "3, 72\n5, 80");
        let ordinary = render(&p);
        p.set_s("pts", "(3, 72), (5, 80)");
        assert_eq!(render(&p), ordinary);

        let mixed = "x,y\n(-0.125, 1e-8), (2, 4, 6), (3, 7)\n8\t9\n(1, 2";
        assert_eq!(
            data::pairs(&point_rows(mixed)),
            vec![(-0.125, 1e-8), (3.0, 7.0), (8.0, 9.0)]
        );
    }

    #[test]
    fn student_copy_keeps_the_points_and_hides_the_answers() {
        let def = def();
        let mut p = defaults();
        p.set_b("eq", true);
        p.set_b("rval", true);
        let (student, key) = crate::figures::answer_pair(&def, &p).unwrap();
        let points = data::pairs(p.s("pts")).len();
        assert_eq!(student.matches("<circle").count(), points);
        assert!(!student.contains("stroke-width=\"2.6\"") && !student.contains("r = ") && !student.contains("y = "));
        assert!(key.contains("stroke-width=\"2.6\"") && key.contains("r = 0.") && key.contains("y = "));
    }

    #[test]
    fn print_style_is_grey_only_with_a_dashed_line() {
        let mut p = defaults();
        p.set_s("style", "Print");
        let title = format!("Ink =\"{INK}\"");
        p.set_s("title", &title);
        for (x_step, y_step) in [("", ""), ("2.5", "25")] {
            p.set_s("x_count_by", x_step);
            p.set_s("y_count_by", y_step);
            if !x_step.is_empty() {
                p.set_s("grid_color", "#ff0033");
            }
            let svg = render(&p);
            assert!(svg.contains(&title), "the teacher's title text stays intact");
            assert!(!svg.contains("#4f7cd4") && !svg.contains("#e0803c"), "no series colours");
            assert!(svg.contains("stroke-dasharray"), "the line is told apart by its dashes");
            let png = crate::figures::to_png(&svg, 1.0).unwrap();
            let img = image::load_from_memory(&png).unwrap().to_rgba8();
            assert!(img.pixels().all(|px| px[0] == px[1] && px[1] == px[2]), "only grey pixels");
        }
    }

    #[test]
    fn odd_input_never_panics() {
        let mut p = defaults();
        for text in ["", "abc", "1", "1, 2", "5, 5\n5, 5", "1, 2\n1, 9", "-1e308, 1e308\n1e308, -1e308", "1e300, 1\n2e300, 2", "0, 0\n0.0001, 1000000"] {
            p.set_s("pts", text);
            for answers in [true, false] {
                p.set_b(SHOW_ANSWERS, answers);
                p.set_b("eq", true);
                p.set_b("rval", true);
                let svg = render(&p);
                assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"), "{text:?}");
                assert!(!svg.contains("NaN") && !svg.contains("inf"), "{text:?}");
            }
        }
        p.set_s("pts", "abc");
        assert!(render(&p).contains("Enter some"));
    }

    #[test]
    fn notes_move_away_from_a_falling_line() {
        let mut p = defaults();
        p.set_b("eq", true);
        let plate_x = |svg: &str| -> f64 {
            // the plate is the white rect with the grid-coloured stroke
            let i = svg.find(r##"fill="#fff" stroke="#dfe3ea""##).expect("a plate");
            let head = &svg[..i];
            let x = &head[head.rfind("<rect x=\"").unwrap() + 9..];
            x[..x.find('"').unwrap()].parse().unwrap()
        };
        let rising = plate_x(&render(&p));
        p.set_s("pts", "1, 9\n2, 7\n3, 6\n4, 3\n5, 2");
        let falling = plate_x(&render(&p));
        assert!(rising < 200.0 && falling > 320.0, "rising {rising}, falling {falling}");
    }

    #[test]
    fn equation_can_sit_below_the_axis_title() {
        let mut p = defaults();
        p.set_b("eq", true);
        let inside = render(&p);
        p.set_s("eq_position", "Below plot");
        let below = render(&p);
        let baseline = |svg: &str, prefix: &str| {
            roxmltree::Document::parse(svg).unwrap().descendants()
                .find(|n| n.has_tag_name("text") && n.text().is_some_and(|t| t.starts_with(prefix)))
                .unwrap().attribute("y").unwrap().parse::<f64>().unwrap()
        };
        assert!(baseline(&inside, "y = ") < baseline(&inside, "Hours studied"));
        assert!(baseline(&below, "y = ") > baseline(&below, "Hours studied"));
        assert_eq!(below.matches("y = ").count(), 1);
        assert_eq!(baseline(&inside, "Hours studied"), baseline(&below, "Hours studied"));
        p.set_b(SHOW_ANSWERS, false);
        assert!(!render(&p).contains("y = "));
    }

    #[test]
    fn equation_blank_replaces_written_equation_and_survives_the_student_copy() {
        let mut p = defaults();
        p.set_b("eq", true);
        p.set_b("eq_blank", true);
        for answers in [true, false] {
            p.set_b(SHOW_ANSWERS, answers);
            let svg = render(&p);
            assert!(svg.contains(">y =</text>") && svg.contains("stroke-width=\"1.2\""));
            assert!(!svg.contains("5.234x"), "leave room to write the answer");
            assert_eq!(svg.contains("stroke-width=\"2.6\""), answers);
        }
        p.set_b("fit", false);
        assert!(!render(&p).contains(">y =</text>"));
    }

    #[test]
    fn correlation_below_the_plot_works_with_or_without_a_line() {
        let mut p = defaults();
        p.set_b("rval", true);
        p.set_s("r_position", "Below plot");
        let baseline = |svg: &str, text: &str| {
            roxmltree::Document::parse(svg).unwrap().descendants()
                .find(|n| n.has_tag_name("text") && n.text() == Some(text))
                .unwrap().attribute("y").unwrap().parse::<f64>().unwrap()
        };
        p.set_b("fit", false);
        let svg = render(&p);
        assert!(baseline(&svg, "r = 0.991") > baseline(&svg, "Hours studied"));
        assert!(!svg.contains("stroke-width=\"2.6\""));
        p.set_b("fit", true);
        p.set_b("eq_blank", true);
        let svg = render(&p);
        assert!(baseline(&svg, "r = 0.991") > baseline(&svg, "y ="));
        p.set_b(SHOW_ANSWERS, false);
        assert!(!render(&p).contains("r = "));
    }

    #[test]
    fn squared_correlation_uses_the_unrounded_pearson_value() {
        let mut p = defaults();
        p.set_b("rval", true);
        assert!(render(&p).contains("r = 0.991"));
        p.set_s("r_statistic", "r squared");
        let squared = render(&p);
        assert!(squared.contains("r\u{b2} = 0.982") && !squared.contains("r = "));
        p.set_s("pts", "1, 0\n2, 1\n3, 4");
        assert!(render(&p).contains("r\u{b2} = 0.923"), "squaring r rounded to 0.961 would give 0.924");
        p.set_s("pts", "1, 4\n2, 3\n3, 2");
        assert!(render(&p).contains("r\u{b2} = 1"));
        p.set_b(SHOW_ANSWERS, false);
        assert!(!render(&p).contains("r\u{b2} = "));
    }

    #[test]
    fn decimal_places_applies_to_both_written_annotations() {
        let mut p = defaults();
        p.set_b("eq", true);
        p.set_b("rval", true);
        let original = render(&p);
        assert!(original.contains("y = 5.234x + 46.066") && original.contains("r = 0.991"));
        p.0.remove("answer_decimals");
        assert_eq!(render(&p), original);
        p.set_i("answer_decimals", 1);
        let shortened = render(&p);
        assert!(shortened.contains("y = 5.2x + 46.1") && shortened.contains(">r = 1</text>"));
        p.set_i("answer_decimals", 0);
        assert!(render(&p).contains("y = 5x + 46"));
        p.set_i("answer_decimals", 4);
        assert!(render(&p).contains("y = 5.2343x + 46.0662"));
    }

    #[test]
    fn title_blanks_replace_only_the_selected_titles() {
        let mut p = defaults();
        p.set_s("title", "Study time and test scores");
        for (key, text) in [
            ("title_blank", "Study time and test scores"),
            ("x_title_blank", "Hours studied"),
            ("y_title_blank", "Score"),
        ] {
            assert!(render(&p).contains(text));
            p.set_b(key, true);
            assert!(!render(&p).contains(text));
        }
        p.set_b(SHOW_ANSWERS, false);
        for (position, vertical_count) in [("Turned, left of the axis", 1), ("Across, above the axis", 0)] {
            p.set_s("y_title_at", position);
            let svg = render(&p);
            let doc = roxmltree::Document::parse(&svg).unwrap();
            let blanks = doc.descendants().filter(|n| {
                n.has_tag_name("line") && n.attribute("stroke-width") == Some("1.4")
            }).collect::<Vec<_>>();
            assert_eq!(blanks.len(), 3);
            assert_eq!(blanks.iter().filter(|n| n.attribute("x1") == n.attribute("x2")).count(), vertical_count);
        }
    }

    #[test]
    fn eq_only_matters_with_the_line() {
        let mut p = defaults();
        assert!(relevant("scatterplot", "eq", &p));
        p.set_b("fit", false);
        assert!(!relevant("scatterplot", "eq", &p) && relevant("scatterplot", "rval", &p));
    }

    #[test]
    fn examples_build_and_render() {
        for e in examples("scatterplot").unwrap() {
            let mut p = defaults();
            for (k, v) in e.params {
                p.0.insert(k.to_string(), v);
            }
            assert!(render(&p).contains("<circle"), "{}", e.name);
        }
    }
}
