//! Normal curve with a shaded region (below, above, between or outside two bounds, given as values
//! or z-scores) and the area under it. Area mode reverses the task and finds the bounds.
//! The student copy keeps the shading while hiding the quantity the student has to solve for.
use crate::figures::chart::{self, INK};
use crate::figures::svg::{self, Doc, Fills};
use crate::figures::{answers_param, Example, FigureDef, ParamDef, Params, Subject, Value, SHOW_ANSWERS};

pub fn def() -> FigureDef {
    FigureDef {
        id: "normal-curve",
        subject: Subject::Math,
        title: "Normal Curve",
        blurb: "A bell curve from a mean and standard deviation, with a shaded region and its area as a probability.",
        params,
        render,
    }
}

#[derive(Clone, Copy)]
struct RegionKeys {
    shape: &'static str,
    by: &'static str,
    area: &'static str,
    lower: &'static str,
    upper: &'static str,
    show_prob: &'static str,
    area_display: &'static str,
    blank_area: &'static str,
}

const REGION_KEYS: [RegionKeys; 4] = [
    RegionKeys { shape: "region", by: "by", area: "area", lower: "a", upper: "b", show_prob: "show_prob", area_display: "area_display", blank_area: "blank_area" },
    RegionKeys { shape: "region_2", by: "by_2", area: "area_2", lower: "a_2", upper: "b_2", show_prob: "show_prob_2", area_display: "area_display_2", blank_area: "blank_area_2" },
    RegionKeys { shape: "region_3", by: "by_3", area: "area_3", lower: "a_3", upper: "b_3", show_prob: "show_prob_3", area_display: "area_display_3", blank_area: "blank_area_3" },
    RegionKeys { shape: "region_4", by: "by_4", area: "area_4", lower: "a_4", upper: "b_4", show_prob: "show_prob_4", area_display: "area_display_4", blank_area: "blank_area_4" },
];

struct MarkKeys {
    value: &'static str,
    display: &'static str,
    caption: &'static str,
    name: &'static str,
}

const MARK_KEYS: [MarkKeys; 6] = [
    MarkKeys { value: "mark_1", display: "mark_display_1", caption: "mark_text_1", name: "Value 1" },
    MarkKeys { value: "mark_2", display: "mark_display_2", caption: "mark_text_2", name: "Value 2" },
    MarkKeys { value: "mark_3", display: "mark_display_3", caption: "mark_text_3", name: "Value 3" },
    MarkKeys { value: "mark_4", display: "mark_display_4", caption: "mark_text_4", name: "Value 4" },
    MarkKeys { value: "mark_5", display: "mark_display_5", caption: "mark_text_5", name: "Value 5" },
    MarkKeys { value: "mark_6", display: "mark_display_6", caption: "mark_text_6", name: "Value 6" },
];
const MARK_LIMIT_SD: f64 = 6.0;

pub fn relevant(fig: &str, key: &str, p: &Params) -> bool {
    if fig != "normal-curve" {
        return true;
    }
    if key == "sd_guide_style" {
        return p.b("sd_guides");
    }
    for (slot, keys) in MARK_KEYS.iter().enumerate() {
        if key == keys.value {
            return slot == 0 || !p.s(key).trim().is_empty() || !p.s(MARK_KEYS[slot - 1].value).trim().is_empty();
        }
        if key == keys.display {
            return !p.s(keys.value).trim().is_empty();
        }
        if key == keys.caption {
            return !p.s(keys.value).trim().is_empty() && p.s(keys.display) == "Text";
        }
    }
    for keys in REGION_KEYS {
        let shape = p.s(keys.shape);
        let area_mode = p.s(keys.by) == "Area";
        if key == keys.lower {
            return !area_mode && matches!(shape, "Above" | "Between" | "Outside");
        }
        if key == keys.upper {
            return !area_mode && matches!(shape, "Below" | "Between" | "Outside");
        }
        let active = !matches!(shape, "" | "None");
        if key == keys.area {
            return active && area_mode;
        }
        if key == keys.by || key == keys.show_prob {
            return active;
        }
        if key == keys.area_display {
            return active && p.b(keys.show_prob);
        }
        if key == keys.blank_area {
            return active && p.b(keys.show_prob) && !area_mode;
        }
    }
    true
}

pub fn examples(id: &str) -> Option<Vec<Example>> {
    let s = |v: &str| Value::S(v.to_string());
    Some(match id {
        "normal-curve" => vec![
            Example { name: "Within one standard deviation", params: vec![] },
            Example {
                name: "Standard normal, 95%",
                params: vec![("mean", Value::F(0.0)), ("sd", Value::F(1.0)), ("by", s("z-scores")), ("a", Value::F(-1.96)), ("b", Value::F(1.96)), ("ticks", s("z-scores"))],
            },
            Example {
                name: "Scores above a cutoff",
                params: vec![("mean", Value::F(72.0)), ("sd", Value::F(8.0)), ("region", s("Above")), ("a", Value::F(85.0)), ("x_title", s("Exam score"))],
            },
            Example {
                name: "Both tails",
                params: vec![("region", s("Outside")), ("a", Value::F(70.0)), ("b", Value::F(130.0)), ("ticks", s("Values and z-scores"))],
            },
        ],
        _ => return None,
    })
}

fn params() -> Vec<ParamDef> {
    let mut defs = vec![
        ParamDef::float("mean", "Mean", -10000.0, 10000.0, 1.0, 100.0),
        ParamDef::float("sd", "Standard deviation", 0.001, 10000.0, 1.0, 15.0),
    ];
    for (slot, keys) in REGION_KEYS.into_iter().enumerate() {
        defs.extend([
            ParamDef::choice(keys.shape, "Shade", &["None", "Below", "Above", "Between", "Outside"], if slot == 0 { "Between" } else { "None" })
                .hint("Below and Above use one bound. Between shades the middle, and Outside shades both tails."),
            ParamDef::choice(keys.by, "Find bounds from", &["x values", "z-scores", "Area"], "x values"),
            ParamDef::text(keys.area, "Shaded area", "")
                .hint("Enter a decimal, fraction or percent. Two-bound regions use equal distances from the mean."),
            ParamDef::float(keys.lower, "Lower bound", -10000.0, 10000.0, 0.5, 85.0 + 15.0 * slot as f64),
            ParamDef::float(keys.upper, "Upper bound", -10000.0, 10000.0, 0.5, if slot == 0 { 115.0 } else { 100.0 + 15.0 * slot as f64 }),
            ParamDef::bool(keys.show_prob, "Write the shaded area", true),
            ParamDef::choice(keys.area_display, "Area display", &["Probability", "Percent"], "Probability"),
            ParamDef::bool(keys.blank_area, "Blank area in student copy", false),
        ]);
    }
    for keys in MARK_KEYS {
        defs.extend([
            ParamDef::text(keys.value, keys.name, ""),
            ParamDef::choice(keys.display, "Mark label", &["Value", "z-score", "Percentile", "Text"], "Value"),
            ParamDef::text(keys.caption, "Custom label", ""),
        ]);
    }
    defs.extend([
        ParamDef::bool("sd_guides", "Show standard-deviation guides", false),
        ParamDef::choice("sd_guide_style", "Guide style", &["Dashed", "Solid"], "Dashed"),
        ParamDef::choice("section_percent", "Section percentages", &["Off", "Empirical rule", "Exact"], "Off"),
        ParamDef::choice("tick_extent", "Tick extent", &["3 SD", "4 SD"], "3 SD"),
        ParamDef::choice("ticks", "Axis labels", &["Values", "z-scores", "Mean and SD", "Values and z-scores", "Blank lines", "None"], "Values"),
        ParamDef::choice("second_ticks", "Second axis row", &["Automatic", "None", "Values", "z-scores", "Mean and SD", "Blank lines"], "Automatic")
            .hint("Automatic adds a z-score row for Values and z-scores. An explicit choice sets the second row independently."),
        ParamDef::text("extra_ticks", "Additional ticks", "")
            .hint("Enter x values separated by commas. Decimals and fractions are accepted."),
        ParamDef::bool("density_axis", "Show density axis", false),
        ParamDef::choice("tick_direction", "Tick direction", &["Below", "Above"], "Below"),
        ParamDef::text("title", "Title", ""),
        ParamDef::bool("blank_title", "Blank chart title for students", false),
        ParamDef::text("x_title", "Horizontal axis title", ""),
        ParamDef::bool("blank_x_title", "Blank axis title for students", false),
        svg::style_param(),
        svg::label_size_param(),
        answers_param().hint("Off keeps the shaded region and hides the result students need to find"),
    ]);
    defs
}

// ───────────────────────── the maths ─────────────────────────

/// The error function: a series for small arguments, a continued fraction for the tails (both
/// good to about 1e-12).
pub fn erf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let ax = x.abs();
    let v = if ax <= 3.0 {
        let (mut term, mut sum) = (ax, ax);
        for n in 1..120 {
            term *= -ax * ax / n as f64;
            let add = term / (2 * n + 1) as f64;
            sum += add;
            if add.abs() < 1e-17 * sum.abs() {
                break;
            }
        }
        sum * 2.0 / std::f64::consts::PI.sqrt()
    } else {
        1.0 - erfc_tail(ax)
    };
    if x < 0.0 { -v } else { v }
}

/// erfc for x > 3 (continued fraction, evaluated from the tail inward).
fn erfc_tail(x: f64) -> f64 {
    if x > 27.0 {
        return 0.0;
    }
    let mut t = x;
    for k in (1..=60).rev() {
        t = x + (k as f64 / 2.0) / t;
    }
    (-x * x).exp() / (std::f64::consts::PI.sqrt() * t)
}

/// P(Z <= z) for the standard normal.
pub fn cdf(z: f64) -> f64 {
    if z.is_nan() {
        return f64::NAN;
    }
    if z < -3.0 * std::f64::consts::SQRT_2 {
        return 0.5 * erfc_tail(-z / std::f64::consts::SQRT_2);
    }
    0.5 * (1.0 + erf(z / std::f64::consts::SQRT_2))
}

fn parse_number(text: &str) -> Option<f64> {
    if let Some((numerator, denominator)) = text.split_once('/') {
        Some(numerator.trim().parse::<f64>().ok()? / denominator.trim().parse::<f64>().ok()?)
    } else {
        text.trim().parse().ok()
    }
}

fn parse_area(text: &str) -> Option<f64> {
    let text = text.trim();
    let (number, scale) = match text.strip_suffix('%') {
        Some(percent) => (percent.trim(), 100.0),
        None => (text, 1.0),
    };
    let area = parse_number(number)? / scale;
    (area > 0.0 && area < 1.0).then_some(area)
}

/// Find the boundary where a monotone test changes from true to false on [0, hi].
fn bisect_bound(mut hi: f64, below_bound: impl Fn(f64) -> bool) -> f64 {
    let mut lo = 0.0;
    for _ in 0..64 {
        let mid = (lo + hi) * 0.5;
        if below_bound(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) * 0.5
}

fn lower_tail_quantile(area: f64) -> f64 {
    if area == 0.5 {
        return 0.0;
    }
    let tail = area.min(1.0 - area);
    let z = bisect_bound(40.0, |z| cdf(-z) > tail);
    if area <= 0.5 { -z } else { z }
}

fn bounds_for_area(region: &str, area: f64) -> (f64, f64) {
    match region {
        "Below" => {
            let z = lower_tail_quantile(area);
            (z, z)
        }
        "Above" => {
            let z = -lower_tail_quantile(area);
            (z, z)
        }
        "Between" => {
            // For small middle areas, invert the mass around the mean directly
            // to avoid rounding (1 + area) / 2 to 0.5.
            let z = if area <= 0.5 {
                bisect_bound(2.0 * area, |z| erf(z / std::f64::consts::SQRT_2) < area)
            } else {
                -lower_tail_quantile((1.0 - area) * 0.5)
            };
            (-z, z)
        }
        _ => {
            let z = -lower_tail_quantile(area * 0.5);
            (-z, z)
        }
    }
}

pub fn pdf(z: f64) -> f64 {
    (-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

fn region_bounds(region: &str, a: f64, b: f64) -> (f64, f64) {
    match region {
        "Above" => (a, a),
        "Below" => (b, b),
        _ if a > b => (b, a),
        _ => (a, b),
    }
}

/// Shaded z-intervals inside the plotted range [lo, hi]. One-sided regions use
/// their single visible cutoff. Two-sided regions accept the bounds in either order.
pub fn intervals(region: &str, a: f64, b: f64, lo: f64, hi: f64) -> Vec<(f64, f64)> {
    let (a, b) = region_bounds(region, a, b);
    let raw: Vec<(f64, f64)> = match region {
        "Below" => vec![(lo, b)],
        "Above" => vec![(a, hi)],
        "Between" => vec![(a, b)],
        "Outside" => vec![(lo, a), (b, hi)],
        _ => vec![],
    };
    raw.into_iter().map(|(x, y)| (x.max(lo), y.min(hi))).filter(|(x, y)| x < y).collect()
}

/// The probability the region covers, using the same bound selection as the shaded intervals.
pub fn probability(region: &str, za: f64, zb: f64) -> f64 {
    let (za, zb) = region_bounds(region, za, zb);
    match region {
        "Below" => cdf(zb),
        "Above" => cdf(-za),
        "Between" => cdf(zb) - cdf(za),
        "Outside" => cdf(za) + cdf(-zb),
        _ => 0.0,
    }
}

/// A probability as text: four decimals, but never "0.0000" or "1.0000" for a value that is not
/// exactly 0 or 1.
pub fn prob_text(p: f64) -> String {
    if !p.is_finite() {
        return "?".into();
    }
    let p = p.clamp(0.0, 1.0);
    if p == 0.0 {
        "0".into()
    } else if p == 1.0 {
        "1".into()
    } else if p < 0.00005 {
        "< 0.0001".into()
    } else if p > 0.99995 {
        "> 0.9999".into()
    } else {
        format!("{p:.4}")
    }
}

fn percent_text(area: f64) -> String {
    if !area.is_finite() {
        return "?".into();
    }
    let percent = 100.0 * area.clamp(0.0, 1.0);
    if percent > 0.0 && percent < 0.005 {
        "< 0.01%".into()
    } else if percent > 99.995 && percent < 100.0 {
        "> 99.99%".into()
    } else {
        format!("{percent:.2}%")
    }
}

fn mark_value_text(value: f64) -> String {
    let text = if value == 0.0 {
        "0".into()
    } else if (1e-6..1e15).contains(&value.abs()) {
        value.to_string()
    } else {
        format!("{value:e}")
    };
    text.replace('-', "−")
}

fn mark_percentile(z: f64) -> String {
    let rank = (100.0 * cdf(z)).round() as u32;
    match rank {
        0 => "<1st".into(),
        100 => ">99th".into(),
        _ => {
            let suffix = match rank {
                11..=13 => "th",
                _ => match rank % 10 {
                    1 => "st",
                    2 => "nd",
                    3 => "rd",
                    _ => "th",
                },
            };
            format!("{rank}{suffix}")
        }
    }
}

fn density_ticks(sd: f64) -> Vec<(f64, String)> {
    let peak = pdf(0.0);
    let log_peak = peak.log10() - sd.log10();
    let exponent = log_peak.floor();
    let scaled_peak = 10.0_f64.powf(log_peak - exponent);
    let step = chart::nice_step(scaled_peak, 12.0);
    let last_tick = (scaled_peak / step).ceil() as usize;
    (0..=last_tick).map(|tick| {
        let scaled = tick as f64 * step;
        let label = if tick == 0 {
            "0".into()
        } else if (-5.0..15.0).contains(&exponent) {
            chart::fmt(scaled * 10.0_f64.powf(exponent))
        } else {
            format!("{}e{}", chart::fmt(scaled), chart::fmt(exponent))
        };
        (peak * (scaled / scaled_peak), label)
    }).collect()
}

// ───────────────────────── drawing ─────────────────────────

const RANGE_SD: f64 = 4.0;

fn symbolic_tick(tick: i32) -> String {
    if tick == 0 {
        return "μ".into();
    }
    let sign = if tick < 0 { "−" } else { "+" };
    match tick.abs() {
        1 => format!("μ {sign} σ"),
        magnitude => format!("μ {sign} {magnitude}σ"),
    }
}

/// Assign a separate line to a label when its horizontal span is already occupied.
fn axis_label_level(levels: &mut Vec<Vec<(f64, f64)>>, x: f64, width: f64) -> usize {
    let left = x - width / 2.0 - 2.0;
    let right = x + width / 2.0 + 2.0;
    for (level, spans) in levels.iter_mut().enumerate() {
        if spans.iter().all(|&(lo, hi)| right <= lo || left >= hi) {
            spans.push((left, right));
            return level;
        }
    }
    levels.push(vec![(left, right)]);
    levels.len() - 1
}

#[cfg(test)]
#[test]
fn unlabelled_source_bell_curve_keeps_seven_upward_ticks_without_answers() {
    let mut p=Params::defaults(&params());p.set_s("region","None");p.set_s("ticks","None");p.set_s("tick_direction","Above");p.set_b("show_prob",false);let s=render(&p);let xml=roxmltree::Document::parse(&s).unwrap();assert_eq!(xml.descendants().filter(|n|n.has_tag_name("text")).count(),0);assert_eq!(xml.descendants().filter(|n|n.has_tag_name("polyline")).count(),1);let ticks:Vec<_>=xml.descendants().filter(|n|n.has_tag_name("line")&&n.attribute("stroke-width")==Some("1.8")).collect();assert_eq!(ticks.len(),7);for t in ticks{assert!(t.attribute("y2").unwrap().parse::<f64>().unwrap()<t.attribute("y1").unwrap().parse::<f64>().unwrap());}
}

struct ShadedRegion<'a> {
    shape: &'a str,
    slot: usize,
    by_z: bool,
    target: Option<&'a str>,
    area: Option<f64>,
    z: (f64, f64),
    values: (f64, f64),
    show_prob: bool,
    area_as_percent: bool,
    blank_area: bool,
    error: Option<&'static str>,
}

impl<'a> ShadedRegion<'a> {
    fn read(p: &'a Params, slot: usize, keys: RegionKeys, mean: f64, sd: f64) -> Option<Self> {
        let shape = p.s(keys.shape);
        if matches!(shape, "" | "None") {
            return None;
        }
        let by_z = p.s(keys.by) == "z-scores";
        let target = (p.s(keys.by) == "Area").then(|| p.s(keys.area).trim());
        let area = target.and_then(parse_area);
        let values = region_bounds(shape, p.f(keys.lower), p.f(keys.upper));
        let error = if target.is_some() && area.is_none() {
            Some("Enter an area greater than 0 and less than 1")
        } else if area.is_none() && !(values.0.is_finite() && values.1.is_finite()) {
            Some("Enter the bounds as numbers")
        } else {
            None
        };
        let z = if let Some(area) = area {
            bounds_for_area(shape, area)
        } else if by_z {
            values
        } else {
            ((values.0 - mean) / sd, (values.1 - mean) / sd)
        };
        let values = if area.is_some() { (mean + z.0 * sd, mean + z.1 * sd) } else { values };
        let area_as_percent = p.s(keys.area_display) == "Percent";
        let blank_area = p.b(keys.blank_area);
        Some(Self { shape, slot, by_z, target, area, z, values, show_prob: p.b(keys.show_prob), area_as_percent, blank_area, error })
    }

    fn readout(&self, show_answers: bool) -> Option<String> {
        if let Some(error) = self.error {
            return Some(error.into());
        }
        if !self.show_prob {
            return None;
        }
        if !show_answers {
            if let Some(area) = self.target {
                return Some(format!("Shaded area = {area}"));
            }
            if !self.blank_area {
                return None;
            }
        }
        let var = if self.by_z { "Z" } else { "X" };
        let num = |v: f64| chart::fmt((v * 1000.0).round() / 1000.0);
        let (a, b) = (num(self.values.0), num(self.values.1));
        let event = match self.shape {
            "Below" => format!("{var} < {b}"),
            "Above" => format!("{var} > {a}"),
            "Between" => format!("{a} < {var} < {b}"),
            _ => format!("{var} < {a} or {var} > {b}"),
        };
        let text = if show_answers {
            let area = self.area.unwrap_or_else(|| probability(self.shape, self.z.0, self.z.1));
            if self.area_as_percent { percent_text(area) } else { prob_text(area) }
        } else if self.area_as_percent {
            "______%".into()
        } else {
            "______".into()
        };
        Some(format!("P({event}) = {text}"))
    }
}

struct CutoffLabel {
    z: f64,
    by_z: bool,
    visible: bool,
    draw_guide: bool,
    guide_x: f64,
    guide_y: f64,
    x: f64,
    y: f64,
    anchor: &'static str,
    text: String,
    bounds: (f64, f64, f64, f64),
}

struct MarkLabel {
    guide_x: f64,
    guide_y: f64,
    draw_guide: bool,
    x: f64,
    first_y: f64,
    lines: Vec<String>,
    bounds: (f64, f64, f64, f64),
}

fn above_overlapping_labels(
    mut y: f64, size: f64, left: f64, right: f64, labels: &[(f64, f64, f64, f64)],
) -> f64 {
    while let Some(top) = labels.iter()
        .filter(|&&(lo, hi, top, bottom)| left < hi && lo < right && y - size - 2.0 < bottom && top < y + 3.0)
        .map(|&(_, _, top, _)| top).min_by(f64::total_cmp)
    {
        y = top - 4.0;
    }
    y
}

fn render(p: &Params) -> String {
    let fills = Fills::new(p);
    let ink = if fills.is_print() { "#181818" } else { INK };
    let label = |d: &mut Doc, x: f64, y: f64, size: f64, anchor: &str, text: &str| {
        if fills.is_print() {
            d.raw(&format!(
                r##"<text x="{x:.2}" y="{y:.2}" font-size="{size}" text-anchor="{anchor}" font-family="Noto Sans, Liberation Sans, DejaVu Sans, Arial, sans-serif" fill="{ink}">{}</text>"##,
                svg::esc(text)
            ));
        } else {
            chart::text(d, x, y, size, anchor, text);
        }
    };
    let message = |text: &str| {
        let mut d = Doc::new(420.0, 120.0);
        label(&mut d, 210.0, 64.0, 15.0, "middle", text);
        d.finish()
    };
    let (mean, sd) = (p.f("mean"), p.f("sd"));
    if !(mean.is_finite() && sd.is_finite() && sd > 0.0) {
        return message("The standard deviation must be above 0");
    }
    let regions: Vec<_> = REGION_KEYS.into_iter().enumerate()
        .filter_map(|(slot, keys)| ShadedRegion::read(p, slot, keys, mean, sd))
        .collect();
    if let [region] = regions.as_slice() {
        if region.target.is_none() {
            if let Some(error) = region.error {
                return message(error);
            }
        }
    }
    let multiple = regions.len() > 1;
    let show_answers = p.b(SHOW_ANSWERS);
    let readout_count = regions.iter().filter(|r| r.show_prob || r.error.is_some()).count();
    let region_fill = |slot: usize| fills.series(slot + usize::from(fills.is_print()));
    let k = svg::label_factor(p.s("label_size"));
    let fs = 14.0 * k;
    let (title, x_title) = (p.s("title").trim(), p.s("x_title").trim());
    let (blank_title, blank_x_title) = (p.b("blank_title"), p.b("blank_x_title"));
    let tick_mode = p.s("ticks");
    let combined = tick_mode == "Values and z-scores";
    let primary = if combined { "Values" } else { tick_mode };
    let second_setting = p.s("second_ticks");
    let secondary = match second_setting {
        "Automatic" | "" if combined => "z = score",
        "Automatic" | "" => "None",
        mode => mode,
    };
    let rows: Vec<_> = [primary, secondary].into_iter().filter(|mode| *mode != "None").collect();
    let two_line = rows.len() == 2;
    let row_size = |row: usize| if row == 0 { fs } else { fs * 0.9 };
    let tick_label = |tick: i32, mode| match mode {
        "z-scores" => chart::fmt(f64::from(tick)),
        "z = score" => format!("z = {}", chart::fmt(f64::from(tick))),
        "Mean and SD" => symbolic_tick(tick),
        _ => chart::fmt(mean + f64::from(tick) * sd),
    };
    let tick_extent = if p.s("tick_extent") == "4 SD" { 4 } else { 3 };
    let range_sd = if tick_extent == 4 { RANGE_SD + 0.25 } else { RANGE_SD };

    // Use a conservative width for digits, signs and punctuation in numeric labels.
    let label_width = |text: &str, size: f64| text.chars().count() as f64 * size * 0.67;
    let mut tick_width = 0.0_f64;
    let explicit_row = !matches!(second_setting, "Automatic" | "" | "None");
    for (row, &mode) in rows.iter().enumerate() {
        let size = row_size(row);
        if mode == "Blank lines" {
            tick_width = tick_width.max(size * 3.25);
        } else if tick_extent == 4 || mode == "Mean and SD" || explicit_row {
            for tick in -tick_extent..=tick_extent {
                tick_width = tick_width.max(label_width(&tick_label(tick, mode), size));
            }
        }
    }
    let mut extra_ticks = Vec::<(f64, String)>::new();
    for value in p.s("extra_ticks").split([',', ';', '\n']).filter_map(parse_number) {
        let z = (value - mean) / sd;
        if z.is_finite() && z.abs() <= 1e15 && !extra_ticks.iter().any(|(old, _)| (z - old).abs() < 1e-9) {
            let rendered = format!("{value:.10}");
            let compact = rendered.trim_end_matches('0').trim_end_matches('.');
            let text = if compact == "-0" { "0".into() } else { compact.replace('-', "−") };
            tick_width = tick_width.max(label_width(&text, fs));
            extra_ticks.push((z, text));
        }
    }
    let mut plot_extent = range_sd;
    for &(z, _) in &extra_ticks {
        if z.abs() > range_sd {
            plot_extent = plot_extent.max(z.abs() + 0.35);
        }
    }
    let mut marked_values = Vec::new();
    for keys in MARK_KEYS {
        let Some(value) = parse_number(p.s(keys.value)) else { continue };
        let z = (value - mean) / sd;
        if z.abs() <= MARK_LIMIT_SD {
            let display = p.s(keys.display);
            let caption = p.s(keys.caption).trim();
            let custom = display == "Text" && !caption.is_empty();
            let text = match display {
                "z-score" => {
                    let score = (100.0 * z + 0.5).floor() / 100.0;
                    format!("z = {}", mark_value_text(score))
                }
                "Percentile" => mark_percentile(z),
                "Text" if custom => caption.into(),
                _ => mark_value_text(value),
            };
            if marked_values.iter().any(|(other, label, _)| *other == z && *label == text) {
                continue;
            }
            if z.abs() > range_sd {
                plot_extent = plot_extent.max(z.abs() + 0.35);
            }
            marked_values.push((z, text, custom));
        }
    }
    let same_position = |a: f64, b: f64| (a - b).abs() <= 1e-9;
    let has_mark = |z: f64| marked_values.iter().any(|(mark, _, _)| same_position(*mark, z));
    let (plot_lo, plot_hi) = (-plot_extent, plot_extent);
    let margin = (tick_width / 2.0 + 8.0).max(28.0);
    let base_width = (2.0 * range_sd * (tick_width + 6.0) + 2.0 * margin).max(640.0);
    let density_ticks = if p.b("density_axis") { density_ticks(sd) } else { Vec::new() };
    let density_size = fs * 0.9;
    let density_inset = density_ticks.iter().map(|(_, text)| label_width(text, density_size) + 12.0).fold(0.0, f64::max);
    let left_margin = margin + density_inset;
    let w = base_width + density_inset;
    let x_px = |z| left_margin + (z - plot_lo) / (plot_hi - plot_lo) * (base_width - 2.0 * margin);

    let mut primary_levels = Vec::new();
    let mut secondary_levels = Vec::new();
    let mut axis_labels = Vec::new();
    let blank_width = |size: f64| size * 3.25;
    for (z, text) in &extra_ticks {
        let x = x_px(*z);
        let depth = axis_label_level(&mut primary_levels, x, label_width(text, fs));
        axis_labels.push((x, 0, depth, false, text.clone()));
    }
    let arrange_axis_labels = !extra_ticks.is_empty() || plot_extent > range_sd;
    if arrange_axis_labels {
        for tick in -tick_extent..=tick_extent {
            let z = f64::from(tick);
            let x = x_px(z);
            let custom = extra_ticks.iter().any(|(extra_z, _)| (z - extra_z).abs() < 1e-9);
            for (row, &mode) in rows.iter().enumerate() {
                if custom && row == 0 {
                    continue;
                }
                let size = row_size(row);
                let blank = mode == "Blank lines";
                let text = if blank { String::new() } else { tick_label(tick, mode) };
                let width = if blank { blank_width(size) } else { label_width(&text, size) };
                let levels = if row == 0 { &mut primary_levels } else { &mut secondary_levels };
                let depth = axis_label_level(levels, x, width);
                axis_labels.push((x, row, depth, blank, text));
            }
        }
    }
    let extra_height = (primary_levels.len().saturating_sub(1) + secondary_levels.len().saturating_sub(1)) as f64 * fs * 1.2;
    let h = 360.0 + (k - 1.0) * 50.0 + if two_line { fs * 1.2 } else { 0.0 } + extra_height + fs * 1.6 * readout_count.saturating_sub(1) as f64;
    let top = if title.is_empty() && !blank_title { 22.0 } else { 32.0 + fs * 1.4 } + if readout_count > 0 { fs * (2.2 + 1.6 * readout_count.saturating_sub(1) as f64) } else { 0.0 };
    let bottom = 26.0 + fs * if two_line { 3.2 } else { 2.0 } + if x_title.is_empty() && !blank_x_title { 0.0 } else { fs * 1.7 } + extra_height;
    let f = chart::Frame { w, h, l: left_margin, r: margin, t: top, b: bottom, x0: plot_lo, x1: plot_hi, y0: 0.0, y1: pdf(0.0) * 1.12 };
    let annotation_left = if density_ticks.is_empty() { 0.0 } else { f.left() };

    let closest_curve_y = |left: f64, right: f64| {
        let nearest = f.px(0.0).clamp(left, right);
        let z = (nearest - f.left()) / (f.right() - f.left()) * (plot_hi - plot_lo) + plot_lo;
        f.py(pdf(z))
    };

    let mut occupied_labels = Vec::<(f64, f64, f64, f64)>::new();
    let mut cutoff_labels = Vec::<CutoffLabel>::new();
    let adjust_cutoffs = multiple || tick_extent == 4 || !extra_ticks.is_empty() || !density_ticks.is_empty();
    // Lay out the key's labels before drawing so student and key copies have the same size.
    for region in regions.iter().filter(|region| region.error.is_none()) {
        let visible = region.target.is_none() || show_answers;
        let (za, zb) = region.z;
        let by_z = region.by_z;
        let marks: Vec<f64> = match region.shape {
            "Below" => vec![zb],
            "Above" => vec![za],
            _ => vec![za, zb],
        };
        let paired = tick_extent == 4 && marks.len() == 2;
        let mut previous_label: Option<(f64, f64, f64)> = None;
        for (index, z) in marks.into_iter().enumerate() {
            if z < plot_lo || z > plot_hi {
                continue;
            }
            if multiple {
                if let Some(cutoff) = cutoff_labels.iter_mut().find(|cutoff| cutoff.z == z && cutoff.by_z == by_z) {
                    cutoff.visible |= visible;
                    continue;
                }
            }
            let (x, y) = (f.px(z), f.py(pdf(z)));
            let value = if by_z { z } else { mean + z * sd };
            let text = if by_z { format!("z = {}", chart::fmt((value * 1000.0).round() / 1000.0)) } else { chart::fmt((value * 1000.0).round() / 1000.0) };
            // A mark already supplies the dotted guide and may also supply the label.
            if marked_values.iter().any(|(mark, label, _)| same_position(*mark, z) && *label == text) {
                continue;
            }
            let draw_guide = !has_mark(z);
            let size = fs * 0.95;
            let width = label_width(&text, size);
            // Put a pair on opposite sides so close bounds can both be read.
            let prefer_left = if paired { index == 0 } else { z < 0.0 };
            let outside = if prefer_left { x - 7.0 - width < annotation_left + 8.0 } else { x + 7.0 + width > w - 8.0 };
            let to_left = prefer_left != (adjust_cutoffs && outside);
            let (lx, anchor) = if to_left { (x - 7.0, "end") } else { (x + 7.0, "start") };
            let (left, right) = if to_left { (lx - width, lx) } else { (lx, lx + width) };
            let mut ly = y - 7.0;
            if adjust_cutoffs {
                // The point nearest the mean is the highest curve point under the label.
                ly = ly.min(closest_curve_y(left, right) - 7.0);
                if let Some((old_left, old_right, old_y)) = previous_label {
                    if left < old_right && old_left < right && (ly - old_y).abs() < size + 4.0 {
                        ly = old_y - size - 4.0;
                    }
                }
            }
            if multiple {
                ly = above_overlapping_labels(ly, size, left, right, &occupied_labels);
            }
            previous_label = Some((left, right, ly));
            let bounds = (left - 2.0, right + 2.0, ly - size - 2.0, ly + 3.0);
            occupied_labels.push(bounds);
            cutoff_labels.push(CutoffLabel { z, by_z, visible, draw_guide, guide_x: x, guide_y: y, x: lx, y: ly, anchor, text, bounds });
        }
    }

    let mark_size = fs * 0.95;
    let mark_line_height = mark_size * 1.2;
    let mut mark_labels = Vec::new();
    for (index, &(z, ref text, custom)) in marked_values.iter().enumerate() {
        let (x, y) = (f.px(z), f.py(pdf(z)));
        let (lines, width) = if custom {
            let lines = super::bar::wrap(text, w * 0.55, mark_size, true).unwrap_or_default();
            let width = lines.iter().map(|line| super::bar::tw(line, mark_size)).fold(0.0, f64::max);
            (lines, width)
        } else {
            (vec![text.clone()], label_width(text, mark_size))
        };
        let extra_label_height = mark_line_height * lines.len().saturating_sub(1) as f64;
        let label_height = mark_size + extra_label_height;
        let inset = width / 2.0 + 4.0;
        let label_x = x.clamp(annotation_left + inset, w - inset);
        let (left, right) = (label_x - inset, label_x + inset);
        let label_y = (y - 7.0).min(closest_curve_y(left, right) - 7.0);
        let label_y = above_overlapping_labels(label_y, label_height, left, right, &occupied_labels);
        let bounds = (left, right, label_y - label_height - 2.0, label_y + 3.0);
        occupied_labels.push(bounds);
        let draw_guide = !marked_values[..index].iter().any(|(earlier, _, _)| same_position(*earlier, z));
        mark_labels.push(MarkLabel {
            guide_x: x, guide_y: y, draw_guide, x: label_x,
            first_y: label_y - extra_label_height, lines, bounds,
        });
    }

    let cutoff_padding = if multiple || !mark_labels.is_empty() {
        occupied_labels.iter().map(|&(_, _, label_top, _)| top + 4.0 - label_top).fold(0.0, f64::max)
    } else {
        0.0
    };
    let density_padding = density_ticks.last().map_or(0.0, |(height, _)| (top - f.py(*height)).max(0.0));
    let annotation_padding = cutoff_padding.max(density_padding);
    let f = chart::Frame { t: f.t + annotation_padding, h: f.h + annotation_padding, ..f };

    let mut d = Doc::new(w, f.h);
    d.defs(&fills.defs());
    let draw_title = |d: &mut Doc, text: &str, blank: bool, y: f64, size: f64| {
        let x = w / 2.0;
        if blank && !show_answers {
            let half_width = fs * 6.0;
            d.line(x - half_width, y, x + half_width, y, ink, 1.4);
        } else if !text.is_empty() {
            label(d, x, y, size, "middle", text);
        }
    };
    draw_title(&mut d, title, blank_title, 14.0 + fs * 1.4, fs * 1.3);

    // Keep sampling near the mean even when a custom tick is far into a tail.
    let curve_points = |lo: f64, hi: f64| {
        let point = |z| (f.px(z), f.py(pdf(z)));
        let inside_lo = lo.max(-range_sd);
        let inside_hi = hi.min(range_sd);
        if inside_lo >= inside_hi {
            return vec![point(lo), point(hi)];
        }
        let steps = (((inside_hi - inside_lo) / (2.0 * range_sd)) * 160.0).ceil().max(2.0) as usize;
        let mut points = Vec::with_capacity(steps + 3);
        if lo < inside_lo {
            points.push(point(lo));
        }
        for i in 0..=steps {
            let z = inside_lo + (inside_hi - inside_lo) * i as f64 / steps as f64;
            points.push(point(z));
        }
        if hi > inside_hi {
            points.push(point(hi));
        }
        points
    };
    for region in regions.iter().filter(|region| region.error.is_none()) {
        let fill = region_fill(region.slot);
        if multiple {
            d.raw("<g opacity=\"0.62\">");
        }
        for (lo, hi) in intervals(region.shape, region.z.0, region.z.1, plot_lo, plot_hi) {
            let mut points = vec![(f.px(lo), f.bottom())];
            points.extend(curve_points(lo, hi));
            points.push((f.px(hi), f.bottom()));
            d.poly(&points, &fill, "none", 0.0);
        }
        if multiple {
            d.raw("</g>");
        }
    }
    if p.b("sd_guides") {
        let guide_ink = if fills.is_print() { "#666666" } else { "#59616d" };
        for step in -tick_extent..=tick_extent {
            let z = f64::from(step);
            if has_mark(z) {
                continue;
            }
            let x = f.px(z);
            let y = f.py(pdf(z));
            if p.s("sd_guide_style") == "Solid" {
                d.line(x, f.bottom(), x, y, guide_ink, 1.35);
            } else {
                d.raw(&format!(
                    r#"<line x1="{x:.2}" y1="{:.2}" x2="{x:.2}" y2="{y:.2}" stroke="{guide_ink}" stroke-width="1.35" stroke-dasharray="4 4"/>"#,
                    f.bottom()
                ));
            }
        }
    }
    let curve = curve_points(plot_lo, plot_hi);
    d.polyline(&curve, ink, 2.6);
    let baseline_start = if density_ticks.is_empty() { f.left() - 8.0 } else { f.left() };
    d.line(baseline_start, f.bottom(), f.right() + 8.0, f.bottom(), ink, 2.2);
    if let Some((upper, _)) = density_ticks.last() {
        let x = f.left();
        d.line(x, f.bottom(), x, f.py(*upper), ink, 1.8);
        for (height, text) in &density_ticks {
            let y = f.py(*height);
            d.line(x - 6.0, y, x, y, ink, 1.5);
            label(&mut d, x - 11.0, y + density_size * 0.34, density_size, "end", text);
        }
    }

    occupied_labels.clear();
    for cutoff in cutoff_labels.into_iter().filter(|cutoff| cutoff.visible) {
        if cutoff.draw_guide {
            let (x, y) = (cutoff.guide_x, cutoff.guide_y + annotation_padding);
            d.raw(&format!(r#"<line x1="{x:.2}" y1="{:.2}" x2="{x:.2}" y2="{y:.2}" stroke="{ink}" stroke-width="1.6" stroke-dasharray="5 4"/>"#, f.bottom()));
        }
        label(&mut d, cutoff.x, cutoff.y + annotation_padding, fs * 0.95, cutoff.anchor, &cutoff.text);
        let (left, right, label_top, label_bottom) = cutoff.bounds;
        occupied_labels.push((left, right, label_top + annotation_padding, label_bottom + annotation_padding));
    }
    for mark in mark_labels {
        if mark.draw_guide {
            let (x, y) = (mark.guide_x, mark.guide_y + annotation_padding);
            d.raw(&format!(r#"<line x1="{x:.2}" y1="{:.2}" x2="{x:.2}" y2="{y:.2}" stroke="{ink}" stroke-width="1.7" stroke-linecap="round" stroke-dasharray="1 4"/>"#, f.bottom()));
        }
        for (line, text) in mark.lines.iter().enumerate() {
            let y = mark.first_y + line as f64 * mark_line_height + annotation_padding;
            label(&mut d, mark.x, y, mark_size, "middle", text);
        }
        let (left, right, label_top, label_bottom) = mark.bounds;
        occupied_labels.push((left, right, label_top + annotation_padding, label_bottom + annotation_padding));
    }

    let percentages: Vec<(f64, String)> = match p.s("section_percent") {
        "Empirical rule" => ["34%", "13.5%", "2.35%", "0.15%"]
            .into_iter().enumerate().map(|(i, text)| (i as f64 + 0.5, text.into())).collect(),
        "Exact" => (0..=tick_extent).map(|band| {
            let inner = f64::from(band);
            let (position, mass) = if band == tick_extent {
                ((inner + range_sd) / 2.0, cdf(-inner))
            } else {
                (inner + 0.5, cdf(-inner) - cdf(-inner - 1.0))
            };
            let percent = 100.0 * mass;
            let text = if percent < 0.01 {
                // Keep four decimal places in the tiny tail without overstating its mass.
                let display = (percent * 10_000.0).floor() / 10_000.0;
                format!("{display:.4}%")
            } else {
                format!("{percent:.2}%")
            };
            (position, text)
        }).collect(),
        _ => Vec::new(),
    };
    if !percentages.is_empty() {
        let size = fs * 0.86;
        for (distance, text) in &percentages {
            for side in [-1.0, 1.0] {
                let z = side * distance;
                let width = label_width(text, size);
                let inset = width / 2.0 + 4.0;
                let x = f.px(z).clamp(annotation_left + inset, w - inset);
                let peak_height = f.bottom() - f.py(pdf(z));
                let left = x - width / 2.0 - 2.0;
                let right = x + width / 2.0 + 2.0;
                let mut y = f.bottom() - (0.29 * peak_height).max(fs);
                if peak_height < size * 4.0 {
                    y = y.min(closest_curve_y(x - width / 2.0, x + width / 2.0) + annotation_padding - 4.0);
                }
                // Lift an annotation clear of previously drawn cutoff or percentage labels.
                y = above_overlapping_labels(y, size, left, right, &occupied_labels);
                occupied_labels.push((left, right, y - size - 2.0, y + 3.0));
                // A light outline keeps the value readable over shaded and hatched regions.
                d.raw(&format!(
                    r##"<text x="{x:.2}" y="{y:.2}" font-size="{size}" text-anchor="middle" font-family="Noto Sans, Liberation Sans, DejaVu Sans, Arial, sans-serif" fill="{ink}" stroke="#fff" stroke-width="2.2" paint-order="stroke">{text}</text>"##
                ));
            }
        }
    }

    // axis ticks at the mean and each standard deviation
    let tick_end = f.bottom() + if p.s("tick_direction") == "Above" { -7.0 } else { 7.0 };
    for kk in -tick_extent..=tick_extent {
        let x = f.px(f64::from(kk));
        d.line(x, f.bottom(), x, tick_end, ink, 1.8);
        if arrange_axis_labels {
            continue;
        }
        for (row, &mode) in rows.iter().enumerate() {
            let size = row_size(row);
            let label_y = f.bottom() + 10.0 + if row == 0 { fs } else { fs * 2.2 };
            if mode == "Blank lines" {
                let half_width = size * 3.25 / 2.0;
                d.line(x - half_width, label_y, x + half_width, label_y, ink, 1.1);
            } else {
                label(&mut d, x, label_y, size, "middle", &tick_label(kk, mode));
            }
        }
    }
    for &(z, _) in &extra_ticks {
        let near_regular = (z - z.round()).abs() < 1e-9 && z.round().abs() <= f64::from(tick_extent);
        if !near_regular {
            let x = f.px(z);
            d.line(x, f.bottom(), x, tick_end, ink, 1.8);
        }
    }
    for (x, row, depth, blank, text) in axis_labels {
        let size = row_size(row);
        let other_rows = if row == 0 { 0 } else { primary_levels.len() };
        let y = f.bottom() + 10.0 + fs + (other_rows + depth) as f64 * fs * 1.2;
        if blank {
            let half_width = blank_width(size) / 2.0;
            d.line(x - half_width, y, x + half_width, y, ink, 1.1);
        } else {
            label(&mut d, x, y, size, "middle", &text);
        }
    }
    draw_title(&mut d, x_title, blank_x_title, f.h - 10.0, fs * 1.1);

    for (index, region) in regions.iter().filter(|r| r.show_prob || r.error.is_some()).enumerate() {
        if let Some(text) = region.readout(show_answers) {
            let y = top - fs * (0.9 + 1.6 * (readout_count - 1 - index) as f64);
            if multiple {
                let x = f.left() + fs * 0.4;
                d.rect(x, y - fs * 0.85, fs, fs * 0.85, &region_fill(region.slot), ink, 0.6);
                label(&mut d, x + fs * 1.5, y, fs * 1.15, "start", &text);
            } else {
                label(&mut d, w / 2.0, y, fs * 1.15, "middle", &text);
            }
        }
    }
    d.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Params { Params::defaults(&params()) }

    #[test]
    fn erf_matches_known_values() {
        for (x, want) in [(0.0, 0.0), (0.5, 0.5204998778130465), (1.0, 0.8427007929497149), (2.0, 0.9953222650189527), (-1.0, -0.8427007929497149), (3.0, 0.9999779095030014), (4.0, 0.9999999845827421)] {
            assert!((erf(x) - want).abs() < 1e-12, "erf({x}) = {} vs {want}", erf(x));
        }
        assert!(erf(f64::NAN).is_nan());
        assert_eq!(erf(40.0), 1.0);
    }

    #[test]
    fn cdf_matches_the_normal_table() {
        for (z, want) in [(0.0, 0.5), (1.0, 0.8413447460685429), (1.96, 0.9750021048517795), (-1.0, 0.15865525393145707), (3.0, 0.9986501019683699), (-5.0, 2.866515718791939e-7)] {
            let got = cdf(z);
            assert!((got - want).abs() < 1e-12 * want.max(1e-3) + 1e-14, "cdf({z}) = {got} vs {want}");
        }
        assert!(cdf(-40.0) >= 0.0 && cdf(-40.0) < 1e-300);
        assert!(cdf(f64::NAN).is_nan());
        assert!((cdf(1.234) + cdf(-1.234) - 1.0).abs() < 1e-14);
    }

    #[test]
    fn regions_partition_the_curve() {
        let (za, zb) = (-0.7, 1.3);
        let between = probability("Between", za, zb);
        assert!((between + probability("Outside", za, zb) - 1.0).abs() < 1e-12);
        assert!((probability("Below", 0.7, 0.7) + probability("Above", 0.7, 0.7) - 1.0).abs() < 1e-12);
        assert!((probability("Below", 0.0, 0.0) - 0.5).abs() < 1e-12);
        assert!((probability("Between", -1.0, 1.0) - 0.6826894921370859).abs() < 1e-12);
        assert_eq!(probability("None", 0.0, 1.0), 0.0);
        assert_eq!(probability("Between", 1.0, -1.0), probability("Between", -1.0, 1.0), "bounds given backwards");
    }

    #[test]
    fn shaded_intervals_follow_the_region() {
        assert_eq!(intervals("Between", -1.0, 1.0, -4.0, 4.0), vec![(-1.0, 1.0)]);
        assert_eq!(intervals("Below", -9.0, 1.0, -4.0, 4.0), vec![(-4.0, 1.0)]);
        assert_eq!(intervals("Above", -1.0, 9.0, -4.0, 4.0), vec![(-1.0, 4.0)]);
        assert_eq!(intervals("Outside", -1.0, 1.0, -4.0, 4.0), vec![(-4.0, -1.0), (1.0, 4.0)]);
        assert!(intervals("None", -1.0, 1.0, -4.0, 4.0).is_empty());
        assert!(intervals("Between", 6.0, 8.0, -4.0, 4.0).is_empty(), "entirely off the plot");
        assert_eq!(intervals("Between", 1.0, -1.0, -4.0, 4.0), vec![(-1.0, 1.0)], "swapped bounds");
    }

    #[test]
    fn one_sided_regions_ignore_the_hidden_bound() {
        for (region, active, cutoff, hidden, readout) in [
            ("Above", "a", 135.0, "b", "P(X &gt; 135) = 0.0098"),
            ("Below", "b", 70.0, "a", "P(X &lt; 70) = 0.0228"),
        ] {
            let mut p = defaults();
            p.set_s("region", region);
            p.set_f(active, cutoff);
            let svg = render(&p);
            assert!(svg.contains(readout));
            p.set_f(hidden, f64::NAN);
            assert_eq!(render(&p), svg);
            p.set_s("by", "z-scores");
            p.set_f(active, 2.0);
            let svg = render(&p);
            assert!(svg.contains(if region == "Above" { "P(Z &gt; 2)" } else { "P(Z &lt; 2)" }));
            p.set_f(hidden, -3.0);
            assert_eq!(render(&p), svg);
        }
    }

    #[test]
    fn area_mode_inverts_all_four_regions() {
        for (region, a, b) in [
            ("Below", -1.2815515655, -1.2815515655),
            ("Above", 1.2815515655, 1.2815515655),
            ("Between", -0.1256613469, 0.1256613469),
            ("Outside", -1.6448536270, 1.6448536270),
        ] {
            let (za, zb) = bounds_for_area(region, 0.1);
            assert!((za - a).abs() < 1e-9 && (zb - b).abs() < 1e-9, "{region}: {za}, {zb}");
            assert!((probability(region, za, zb) - 0.1).abs() < 1e-12);
        }
        assert_eq!(parse_area(" 10% "), Some(0.1));
        assert_eq!(parse_area(" 1 / 10 "), Some(0.1));
        assert_eq!(parse_area("1/2%"), Some(0.005));
        for invalid in ["", "NaN", "1", "0", "100%", "-10%", "10", "a10%", "1/0", "1/2/3"] {
            assert_eq!(parse_area(invalid), None);
        }
    }

    #[test]
    fn area_mode_solves_for_the_cutoff_and_blanks_it_in_the_student_copy() {
        let mut p = defaults();
        p.set_s("by", "Area");
        p.set_s("region", "Above");
        p.set_s("area", "10%");
        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        assert!(key.contains("P(X &gt; 119.223) = 0.1000"));
        assert!(student.contains("Shaded area = 10%"));
        assert!(!student.contains("119.223"));
        assert_eq!(student.matches("<polygon").count(), 1);
        assert!(relevant("normal-curve", "area", &p));
        assert!(!relevant("normal-curve", "a", &p));
    }

    #[test]
    fn probabilities_read_sensibly() {
        assert_eq!(prob_text(0.0), "0");
        assert_eq!(prob_text(1.0), "1");
        assert_eq!(prob_text(0.6826894), "0.6827");
        assert_eq!(prob_text(0.00001), "< 0.0001");
        assert_eq!(prob_text(0.999999), "> 0.9999");
        assert_eq!(prob_text(0.3), "0.3000");
        assert_eq!(prob_text(f64::NAN), "?", "an unusable probability is not printed as NaN");
    }

    #[test]
    fn area_can_be_written_as_a_percent_for_each_region() {
        let mut p = defaults();
        p.set_s("region", "Above");
        p.set_s("area_display", "Percent");
        p.set_s("region_2", "Below");
        p.set_s("by_2", "z-scores");
        p.set_f("b_2", -1.0);
        p.set_s("region_3", "Between");
        p.set_s("by_3", "Area");
        p.set_s("area_3", "1/10");
        p.set_s("area_display_3", "Percent");
        p.set_s("region_4", "Outside");
        p.set_f("a_4", 70.0);
        p.set_f("b_4", 130.0);
        p.set_s("area_display_4", "Percent");

        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        assert!(key.contains("P(X &gt; 85) = 84.13%"));
        assert!(key.contains("P(Z &lt; −1) = 0.1587"));
        assert!(key.contains("= 10.00%"));
        assert!(key.contains("P(X &lt; 70 or X &gt; 130) = 4.55%"));
        assert!(!student.contains("84.13%"));
        assert!(!student.contains("4.55%"));
        assert!(student.contains("Shaded area = 1/10"));
        assert_eq!(student.matches("<polygon").count(), 5);
        p.set_b("show_prob", false);
        assert!(!render(&p).contains("84.13%"));
        assert!(!relevant("normal-curve", "area_display", &p));
    }

    #[test]
    fn percentages_distinguish_tiny_areas_from_empty_or_full_shading() {
        assert_eq!(percent_text(0.0), "0.00%");
        assert_eq!(percent_text(0.00001), "< 0.01%");
        assert_eq!(percent_text(0.99999), "> 99.99%");
        assert_eq!(percent_text(1.0), "100.00%");
    }

    #[test]
    fn student_area_blanks_are_per_region_and_leave_the_key_complete() {
        let mut p = defaults();
        p.set_s("region", "Above");
        p.set_b("blank_area", true);
        p.set_s("region_2", "Above");
        p.set_s("region_3", "Above");
        p.set_s("by_3", "Area");
        p.set_s("area_3", "1/10");
        p.set_b("blank_area_3", true);
        p.set_s("region_4", "Above");
        p.set_s("area_display_4", "Percent");
        p.set_b("blank_area_4", true);

        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        assert!(student.contains("P(X &gt; 85) = ______"));
        assert!(student.contains("P(X &gt; 130) = ______%"));
        assert!(!student.contains("P(X &gt; 100)") && !student.contains("119.223"));
        assert!(student.contains("Shaded area = 1/10"));
        assert!(key.contains("P(X &gt; 85) = 0.8413") && key.contains("P(X &gt; 130) = 2.28%"));
        assert!(!key.contains("______"));
        assert_eq!(student.matches("<polygon").count(), 4);
        assert_eq!(key.matches("<polygon").count(), 4);
        assert!(!relevant("normal-curve", "blank_area_3", &p));
    }

    #[test]
    fn four_regions_share_one_curve_and_keep_their_own_probabilities() {
        let mut p = defaults();
        for (slot, keys) in REGION_KEYS.into_iter().enumerate() {
            p.set_s(keys.shape, "Above");
            p.set_f(keys.lower, 85.0 + 15.0 * slot as f64);
        }
        let svg = render(&p);
        assert_eq!(svg.matches("<polygon").count(), 4);
        assert_eq!(svg.matches("<polyline").count(), 1);
        for text in ["P(X &gt; 85) = 0.8413", "P(X &gt; 100) = 0.5000", "P(X &gt; 115) = 0.1587", "P(X &gt; 130) = 0.0228"] {
            assert!(svg.contains(text), "Missing {text}");
        }
        for slot in 0..4 {
            let fill = Fills::new(&p).series(slot);
            assert!(svg.contains(&format!(r#"fill="{fill}""#)));
        }
        p.set_b(SHOW_ANSWERS, false);
        let svg = render(&p);
        assert_eq!(svg.matches("<polygon").count(), 4);
        assert!(!svg.contains("P(X"));
        p.set_s("region_2", "None");
        assert_eq!(render(&p).matches("<polygon").count(), 3);
    }

    #[test]
    fn crowded_cutoffs_fit_below_the_title_and_probabilities() {
        let mut p = defaults();
        p.set_s("title", "Closely spaced intervals");
        let cutoffs: Vec<_> = (101..=108).map(|value| value.to_string()).collect();
        for show_prob in [false, true] {
            for (slot, keys) in REGION_KEYS.into_iter().enumerate() {
                p.set_s(keys.shape, "Between");
                p.set_f(keys.lower, 101.0 + 2.0 * slot as f64);
                p.set_f(keys.upper, 102.0 + 2.0 * slot as f64);
                p.set_b(keys.show_prob, show_prob);
            }
            let svg = render(&p);
            let xml = roxmltree::Document::parse(&svg).unwrap();
            let attr = |node: roxmltree::Node<'_, '_>, name| {
                node.attribute(name).unwrap().parse::<f64>().unwrap()
            };
            let mut label_spans = Vec::new();
            let mut header_bottom = 0.0_f64;
            for label in xml.descendants().filter(|node| node.has_tag_name("text")) {
                let text = label.text().unwrap();
                let y = attr(label, "y");
                if cutoffs.iter().any(|cutoff| cutoff == text) {
                    let x = attr(label, "x");
                    let size = attr(label, "font-size");
                    let width = text.len() as f64 * size * 0.67;
                    let left = if label.attribute("text-anchor") == Some("end") { x - width } else { x };
                    label_spans.push((left, left + width, y - size, y));
                } else if text == "Closely spaced intervals" || text.starts_with("P(") {
                    header_bottom = header_bottom.max(y + 3.0);
                }
            }
            assert_eq!(label_spans.len(), cutoffs.len());
            for (i, &(left, right, top, bottom)) in label_spans.iter().enumerate() {
                assert!(top > header_bottom);
                assert!(label_spans[..i].iter().all(|&(lo, hi, up, down)| {
                    right <= lo || hi <= left || bottom <= up || down <= top
                }));
            }
        }
    }

    #[test]
    fn student_copy_shows_a_shared_cutoff_only_when_it_is_given() {
        let mut p = defaults();
        p.set_s("ticks", "None");
        p.set_s("region", "Above");
        p.set_s("by", "Area");
        p.set_s("area", "50%");
        p.set_s("region_2", "Below");
        p.set_f("b_2", 100.0);
        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        assert_eq!(student.matches(">100</text>").count(), 1);
        assert_eq!(key.matches(">100</text>").count(), 1);
        p.set_f("b_2", 101.0);
        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        assert!(!student.contains(">100</text>"));
        assert!(student.contains(">101</text>"));
        let size = |svg: &str| svg.split_once("viewBox=\"").unwrap().1.split('"').next().unwrap().to_owned();
        assert_eq!(size(&student), size(&key));
    }

    #[test]
    fn default_shades_one_region_and_writes_the_area() {
        let svg = render(&defaults());
        assert_eq!(svg.matches("<polygon").count(), 1);
        assert!(svg.contains("P(85 &lt; X &lt; 115) = 0.6827"), "{svg}");
    }

    #[test]
    fn marked_values_draw_independent_dotted_guides_to_the_curve() {
        let mut p = defaults();
        p.set_s("region", "None");
        assert!(!relevant("normal-curve", "mark_2", &p));
        p.set_s("mark_1", "107.5");
        assert!(relevant("normal-curve", "mark_2", &p));
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let guide = xml.descendants().find(|node| node.attribute("stroke-dasharray") == Some("1 4")).unwrap();
        let y = |key| guide.attribute(key).unwrap().parse::<f64>().unwrap();
        let curve = xml.descendants().find(|node| node.has_tag_name("polyline")).unwrap();
        let peak = curve.attribute("points").unwrap().split_whitespace()
            .map(|point| point.split_once(',').unwrap().1.parse::<f64>().unwrap())
            .min_by(f64::total_cmp).unwrap();
        assert_eq!(guide.attribute("x1"), guide.attribute("x2"));
        let height_ratio = (y("y1") - y("y2")) / (y("y1") - peak);
        assert!((height_ratio - (-0.125_f64).exp()).abs() < 0.001);
        assert!(svg.contains(">107.5</text>"));
        assert!(!svg.contains("<polygon"));

        for (slot, keys) in MARK_KEYS.iter().enumerate().skip(1) {
            p.set_s(keys.value, &(107.5 + 0.01 * slot as f64).to_string());
        }
        p.set_s("mark_6", "175");
        let svg = render(&p);
        assert_eq!(svg.matches("stroke-dasharray=\"1 4\"").count(), 6);
        assert!(svg.contains(">175</text>"));
        p.set_s("mark_1", "");
        assert!(relevant("normal-curve", "mark_2", &p));
        p.set_s("mark_6", "NaN");
        assert_eq!(render(&p).matches("stroke-dasharray=\"1 4\"").count(), 4);
    }

    #[test]
    fn marked_values_keep_precision_and_respect_the_reference_reach() {
        let mut p = defaults();
        let unmarked = render(&p);
        for far in ["1000", "190.001", "9.999"] {
            p.set_s("mark_1", far);
            assert_eq!(render(&p), unmarked);
        }
        for boundary in ["10", "190"] {
            p.set_s("mark_1", boundary);
            assert!(render(&p).contains(&format!(">{boundary}</text>")));
        }

        p.set_s("region", "None");
        p.set_f("mean", 0.0);
        p.set_f("sd", 1.0);
        p.set_s("mark_1", "0.0000004");
        p.set_s("mark_2", "0.1234567");
        let svg = render(&p);
        assert!(svg.contains(">4e−7</text>"));
        assert!(svg.contains(">0.1234567</text>"));
    }

    #[test]
    fn mark_z_score_is_calculated_for_each_value_without_moving_its_guide() {
        let mut p = defaults();
        assert!(!relevant("normal-curve", "mark_display_1", &p));
        p.set_s("mark_1", "107.5");
        p.set_s("mark_2", "98.125");
        p.set_s("mark_display_2", "z-score");
        assert!(relevant("normal-curve", "mark_display_1", &p));
        let before = render(&p);
        assert!(before.contains(">107.5</text>"));
        assert!(before.contains(">z = −0.12</text>"));
        p.set_s("mark_display_1", "z-score");
        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        assert!(key.contains(">z = 0.5</text>"));
        assert!(key.contains(">z = −0.12</text>"));
        assert!(!key.contains(">107.5</text>"));
        assert!(student.contains(">z = 0.5</text>"));
        let guide_positions = |svg: &str| {
            let xml = roxmltree::Document::parse(svg).unwrap();
            xml.descendants().filter(|node| node.attribute("stroke-dasharray") == Some("1 4"))
                .map(|node| node.attribute("x1").unwrap().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(guide_positions(&before), guide_positions(&key));
    }

    #[test]
    fn mark_percentiles_use_the_area_below_each_value() {
        for (z, label) in [
            (-6.0, "<1st"), (-2.326, "1st"), (-2.054, "2nd"), (-1.881, "3rd"),
            (-1.227, "11th"), (-0.5, "31st"), (0.0, "50th"), (0.5, "69th"), (6.0, ">99th"),
        ] {
            assert_eq!(mark_percentile(z), label);
        }
        let mut p = defaults();
        p.set_s("mark_1", "107.5");
        p.set_s("mark_display_1", "Percentile");
        p.set_s("mark_2", "92.5");
        p.set_s("mark_display_2", "z-score");
        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        for svg in [student, key] {
            assert!(svg.contains(">69th</text>"));
            assert!(svg.contains(">z = −0.5</text>"));
        }
    }

    #[test]
    fn mark_custom_labels_preserve_text_and_fall_back_to_the_value_when_empty() {
        let mut p = defaults();
        p.set_s("mark_1", "107.5");
        assert!(!relevant("normal-curve", "mark_text_1", &p));
        p.set_s("mark_display_1", "Text");
        assert!(relevant("normal-curve", "mark_text_1", &p));
        assert!(render(&p).contains(">107.5</text>"));
        p.set_s("mark_text_1", "Target < next & final");
        p.set_s("mark_2", "72.5");
        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        for svg in [student, key] {
            assert!(svg.contains(">Target &lt; next &amp; final</text>"));
            assert!(!svg.contains(">107.5</text>"));
            assert!(svg.contains(">72.5</text>"));
        }
    }

    #[test]
    fn long_custom_mark_labels_wrap_inside_the_frame_and_share_coincident_guides() {
        let mut p = defaults();
        p.set_s("mark_1", "175");
        p.set_s("mark_2", "175");
        p.set_s("mark_display_1", "Text");
        p.set_s("title", "Scores");
        let caption = "W".repeat(160);
        p.set_s("mark_text_1", &caption);
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let attr = |node: roxmltree::Node<'_, '_>, name| {
            node.attribute(name).unwrap().parse::<f64>().unwrap()
        };
        let size: Vec<f64> = xml.root_element().attribute("viewBox").unwrap()
            .split_whitespace().map(|part| part.parse().unwrap()).collect();
        let label_lines: Vec<_> = xml.descendants().filter(|node| {
            node.has_tag_name("text") && node.text().is_some_and(|text| text.chars().all(|c| c == 'W'))
        }).collect();
        assert!(label_lines.len() > 1);
        let mut rendered = String::new();
        for node in label_lines {
            let line = node.text().unwrap();
            let fs = attr(node, "font-size");
            let x = attr(node, "x");
            let y = attr(node, "y");
            let half_width = super::super::bar::tw(line, fs) / 2.0;
            assert!(x - half_width > 0.0 && x + half_width < size[2]);
            assert!(y - fs > 0.0 && y < size[3]);
            rendered.push_str(line);
        }
        assert_eq!(rendered, caption);
        assert!(svg.contains(">175</text>"));
        assert_eq!(svg.matches("stroke-dasharray=\"1 4\"").count(), 1);
    }

    #[test]
    fn coincident_mark_cutoff_and_sd_guide_share_one_dotted_line() {
        let mut p = defaults();
        p.set_b("sd_guides", true);
        p.set_s("sd_guide_style", "Solid");
        p.set_s("mark_1", "85");
        p.set_s("mark_2", "85.0");
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let dots: Vec<_> = xml.descendants().filter(|node| node.attribute("stroke-dasharray") == Some("1 4")).collect();
        assert_eq!(dots.len(), 1);
        let x = dots[0].attribute("x1");
        let guides: Vec<_> = xml.descendants().filter(|node| {
            if !node.has_tag_name("line") || node.attribute("x1") != x || node.attribute("x2") != x {
                return false;
            }
            let y = |key| node.attribute(key).unwrap().parse::<f64>().unwrap();
            y("y2") < y("y1")
        }).collect();
        assert_eq!(guides, dots);
        assert_eq!(svg.matches(">85</text>").count(), 2, "one axis tick and one mark label");
    }

    #[test]
    fn z_score_bounds_are_labelled_as_z() {
        let mut p = defaults();
        p.set_s("by", "z-scores");
        p.set_f("a", -1.96);
        p.set_f("b", 1.96);
        let svg = render(&p);
        assert!(svg.contains("z = 1.96") && svg.contains("P(") && svg.contains("0.9500"), "{svg}");
    }

    #[test]
    fn outside_shades_both_tails() {
        let mut p = defaults();
        p.set_s("region", "Outside");
        assert_eq!(render(&p).matches("<polygon").count(), 2);
    }

    #[test]
    fn student_copy_keeps_the_shading_and_hides_the_area() {
        let def = def();
        let (student, key) = crate::figures::answer_pair(&def, &defaults()).unwrap();
        assert_eq!(student.matches("<polygon").count(), 1, "the question is the shaded region");
        assert!(!student.contains("P(") && !student.contains("0.68"), "the probability is the answer");
        assert!(key.contains("P("));
        // the two copies are the same size, so they can be swapped in a document
        let size = |s: &str| s[s.find("viewBox").unwrap()..].split('"').nth(1).unwrap().to_string();
        assert_eq!(size(&student), size(&key));
    }

    #[test]
    fn student_title_blanks_are_independent_and_keep_the_key_layout() {
        let mut p = defaults();
        p.set_s("title", "Class scores");
        p.set_s("x_title", "Test points");
        p.set_b("density_axis", true);
        for (blank_title, blank_x_title) in [(true, false), (false, true), (true, true)] {
            p.set_b("blank_title", blank_title);
            p.set_b("blank_x_title", blank_x_title);
            let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
            assert_eq!(student.contains(">Class scores</text>"), !blank_title);
            assert_eq!(student.contains(">Test points</text>"), !blank_x_title);
            assert!(key.contains(">Class scores</text>") && key.contains(">Test points</text>"));

            let student = roxmltree::Document::parse(&student).unwrap();
            let key = roxmltree::Document::parse(&key).unwrap();
            assert_eq!(student.root_element().attribute("viewBox"), key.root_element().attribute("viewBox"));
            let blanks: Vec<_> = student.descendants().filter(|node| {
                node.has_tag_name("line") && node.attribute("stroke-width") == Some("1.4")
            }).collect();
            assert_eq!(blanks.len(), usize::from(blank_title) + usize::from(blank_x_title));
            for line in blanks {
                assert_eq!(line.attribute("y1"), line.attribute("y2"));
                let x = |key| line.attribute(key).unwrap().parse::<f64>().unwrap();
                assert!(x("x2") - x("x1") > 120.0);
            }
        }
    }

    #[test]
    fn student_title_lines_can_be_used_without_key_text() {
        let mut p = defaults();
        p.set_b("blank_title", true);
        p.set_b("blank_x_title", true);
        let (student, key) = crate::figures::answer_pair(&def(), &p).unwrap();
        assert_eq!(student.matches("stroke-width=\"1.4\"").count(), 2);
        assert!(!key.contains("stroke-width=\"1.4\""));
        let size = |svg: &str| svg.split_once("viewBox=\"").unwrap().1.split('"').next().unwrap().to_owned();
        assert_eq!(size(&student), size(&key));
    }

    #[test]
    fn standard_deviation_guides_reach_the_curve_at_each_tick() {
        let mut p = defaults();
        p.set_s("region", "None");
        p.set_b("sd_guides", true);
        for (extent, count) in [("3 SD", 7), ("4 SD", 9)] {
            p.set_s("tick_extent", extent);
            let svg = render(&p);
            let xml = roxmltree::Document::parse(&svg).unwrap();
            let guides: Vec<_> = xml.descendants().filter(|n| {
                n.has_tag_name("line") && n.attribute("stroke-dasharray") == Some("4 4")
            }).collect();
            assert_eq!(guides.len(), count);
            for line in &guides {
                assert_eq!(line.attribute("x1"), line.attribute("x2"));
                let baseline: f64 = line.attribute("y1").unwrap().parse().unwrap();
                let tip: f64 = line.attribute("y2").unwrap().parse().unwrap();
                assert!(tip < baseline);
            }
        }
    }

    #[test]
    fn density_axis_uses_readable_ticks_for_each_distribution_scale() {
        for (sd, step, last, count) in [
            (0.001, "50", "400", 9),
            (1.0, "0.05", "0.4", 9),
            (2.0, "0.02", "0.2", 11),
            (7.0, "0.005", "0.06", 13),
            (15.0, "0.005", "0.03", 7),
            (10000.0, "0.000005", "0.00004", 9),
        ] {
            let ticks = density_ticks(sd);
            assert_eq!(ticks.len(), count, "SD {sd}");
            assert_eq!(ticks[0], (0.0, "0".into()));
            assert_eq!(ticks[1].1, step);
            assert_eq!(ticks.last().unwrap().1, last);
            assert!(ticks.windows(2).all(|pair| pair[0].0 < pair[1].0));
        }
        for sd in [f64::MIN_POSITIVE, f64::MAX] {
            let ticks = density_ticks(sd);
            assert!(ticks.iter().all(|(height, text)| height.is_finite() && !text.contains('?')));
        }
    }

    #[test]
    fn density_axis_tick_heights_match_the_curves_probability_density() {
        let mut p = defaults();
        p.set_s("region", "None");
        p.set_b("density_axis", true);
        for sd in [1.0, 2.0, 15.0] {
            p.set_f("sd", sd);
            let svg = render(&p);
            let xml = roxmltree::Document::parse(&svg).unwrap();
            let guides: Vec<_> = xml.descendants().filter(|node| {
                node.has_tag_name("line") && node.attribute("stroke-width") == Some("1.5")
            }).collect();
            let y = |node: roxmltree::Node<'_, '_>| node.attribute("y1").unwrap().parse::<f64>().unwrap();
            let points = xml.descendants().find(|node| node.has_tag_name("polyline")).unwrap();
            let peak = points.attribute("points").unwrap().split_whitespace()
                .map(|point| point.split_once(',').unwrap().1.parse::<f64>().unwrap())
                .min_by(f64::total_cmp).unwrap();
            let baseline = y(guides[0]);
            let ticks = density_ticks(sd);
            assert_eq!(guides.len(), ticks.len());
            for (node, (_, value)) in guides.iter().zip(ticks) {
                let observed = (baseline - y(*node)) / (baseline - peak);
                let expected = value.parse::<f64>().unwrap() * sd / pdf(0.0);
                assert!((expected - observed).abs() < 0.001, "SD {sd}, density {value}");
            }
        }
    }

    #[test]
    fn plot_annotations_stay_to_the_right_of_the_density_axis() {
        let mut p = defaults();
        p.set_f("mean", 0.0);
        p.set_f("sd", 1.0);
        p.set_s("region", "Below");
        p.set_f("b", -3.6);
        p.set_b("show_prob", false);
        p.set_b("density_axis", true);
        p.set_s("section_percent", "Exact");
        p.set_s("mark_1", "-4");
        p.set_s("mark_display_1", "Text");
        p.set_s("mark_text_1", "Four SD below mean");
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let attr = |node: roxmltree::Node<'_, '_>, name| {
            node.attribute(name).unwrap().parse::<f64>().unwrap()
        };
        let density_tick = xml.descendants().find(|node| {
            node.has_tag_name("line") && node.attribute("stroke-width") == Some("1.5")
        }).unwrap();
        let axis_x = attr(density_tick, "x2");
        for expected in ["Four SD below mean", "−3.6", "0.13%"] {
            let labels: Vec<_> = xml.descendants().filter(|node| {
                node.has_tag_name("text") && node.text() == Some(expected)
            }).collect();
            assert!(!labels.is_empty());
            for node in labels {
                let font_size = attr(node, "font-size");
                let width = if expected == "Four SD below mean" {
                    super::super::bar::tw(expected, font_size)
                } else {
                    expected.chars().count() as f64 * font_size * 0.67
                };
                let x = attr(node, "x");
                let left = match node.attribute("text-anchor") {
                    Some("end") => x - width,
                    Some("middle") => x - width / 2.0,
                    _ => x,
                };
                assert!(left > axis_x + 2.0, "{expected} crosses the density axis");
            }
        }
    }

    #[test]
    fn empirical_percentages_label_both_halves_at_both_extents() {
        let mut p = defaults();
        p.set_s("region", "None");
        p.set_s("section_percent", "Empirical rule");
        for extent in ["3 SD", "4 SD"] {
            p.set_s("tick_extent", extent);
            let svg = render(&p);
            for percentage in ["34%", "13.5%", "2.35%", "0.15%"] {
                assert_eq!(svg.matches(&format!(">{percentage}</text>")).count(), 2);
            }
        }
        p.set_s("section_percent", "Off");
        assert!(!render(&p).contains(">34%</text>"));
    }

    #[test]
    fn exact_section_percentages_include_the_tails_beyond_the_selected_reach() {
        let mut p = defaults();
        p.set_s("region", "None");
        p.set_s("section_percent", "Exact");
        let svg = render(&p);
        for value in ["34.13%", "13.59%", "2.14%", "0.13%"] {
            assert_eq!(svg.matches(&format!(">{value}</text>")).count(), 2);
        }
        assert!(!svg.contains(">0.0031%</text>"));
        p.set_s("tick_extent", "4 SD");
        let svg = render(&p);
        assert_eq!(svg.matches(">0.0031%</text>").count(), 2);
        assert_eq!(svg.matches(">0.13%</text>").count(), 2);
    }

    #[test]
    fn empirical_percentages_clear_nearby_shading_cutoff_labels() {
        let mut p = defaults();
        p.set_s("region", "Above");
        p.set_s("section_percent", "Empirical rule");
        for (cutoff, text, percent) in [(135.0, "135", "2.35%"), (149.0, "149", "0.15%")] {
            p.set_f("a", cutoff);
            // Seed the inactive bound above the cutoff to isolate label placement.
            p.set_f("b", cutoff + 10.0);
            let svg = render(&p);
            let xml = roxmltree::Document::parse(&svg).unwrap();
            let matching: Vec<_> = xml.descendants().filter(|n| n.has_tag_name("text") && n.text() == Some(percent)).collect();
            let cutoff_label = xml.descendants().find(|n| n.has_tag_name("text") && n.text() == Some(text)).unwrap();
            let y = |node: roxmltree::Node<'_, '_>| node.attribute("y").unwrap().parse::<f64>().unwrap();
            assert!(y(matching[1]) < y(cutoff_label) - 14.0);
        }
    }

    #[test]
    fn solid_sd_guides_leave_other_dash_patterns_unchanged() {
        let mut p = defaults();
        p.set_b("sd_guides", true);
        p.set_s("sd_guide_style", "Solid");
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let guides: Vec<_> = xml.descendants().filter(|n| {
            n.has_tag_name("line") && n.attribute("stroke-width") == Some("1.35")
        }).collect();
        assert_eq!(guides.len(), 7);
        assert!(guides.iter().all(|n| n.attribute("stroke-dasharray").is_none()));
        assert_eq!(svg.matches(r#"stroke-dasharray="5 4""#).count(), 2);
    }

    #[test]
    fn additional_ticks_accept_fractions_extend_the_axis_and_merge_duplicates() {
        let mut p = defaults();
        p.set_s("region", "None");
        p.set_s("extra_ticks", "62.5, 55, 330/2, 62.5");
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let ticks = xml.descendants().filter(|n| {
            n.has_tag_name("line") && n.attribute("stroke-width") == Some("1.8")
        });
        assert_eq!(ticks.count(), 9);
        for number in ["62.5", "55", "165"] {
            assert_eq!(xml.descendants().filter(|n| n.has_tag_name("text") && n.text() == Some(number)).count(), 1);
        }
        let width: f64 = xml.root_element().attribute("width").unwrap().parse().unwrap();
        let mean = xml.descendants().find(|n| n.has_tag_name("text") && n.text() == Some("100")).unwrap();
        let x: f64 = mean.attribute("x").unwrap().parse().unwrap();
        assert!((x - width / 2.0).abs() <= 0.01);

        p.set_s("extra_ticks", "1/3");
        let svg = render(&p);
        assert!(svg.contains(">0.3333333333</text>"));
    }

    #[test]
    fn second_axis_row_can_be_configured_independently() {
        let mut p = defaults();
        p.set_s("region", "None");
        p.set_s("ticks", "Values and z-scores");
        let legacy = render(&p);
        assert!(legacy.contains(">z = 0</text>"));
        p.0.remove("second_ticks");
        assert_eq!(render(&p), legacy);

        p.set_s("ticks", "Values");
        for (mode, middle) in [("Mean and SD", "μ"), ("z-scores", "0"), ("Values", "100")] {
            p.set_s("second_ticks", mode);
            let svg = render(&p);
            let xml = roxmltree::Document::parse(&svg).unwrap();
            let labels: Vec<_> = xml.descendants().filter(|n| n.has_tag_name("text")).collect();
            assert_eq!(labels.len(), 14);
            assert_eq!(labels[6].text(), Some("100"));
            assert_eq!(labels[7].text(), Some(middle));
            assert_ne!(labels[6].attribute("y"), labels[7].attribute("y"));
        }
        p.set_s("second_ticks", "Blank lines");
        assert_eq!(render(&p).matches(r#"stroke-width="1.1""#).count(), 7);
        p.set_s("second_ticks", "Mean and SD");
        p.set_s("ticks", "None");
        let svg = render(&p);
        assert!(svg.contains(">μ</text>") && !svg.contains(">100</text>"));
    }

    #[test]
    fn blank_axis_labels_put_one_writing_line_under_each_tick() {
        let mut p = defaults();
        p.set_s("ticks", "Blank lines");
        p.set_b(SHOW_ANSWERS, false);
        for (extent, expected) in [("3 SD", 7), ("4 SD", 9)] {
            p.set_s("tick_extent", extent);
            let svg = render(&p);
            let xml = roxmltree::Document::parse(&svg).unwrap();
            let lines = xml.descendants().filter(|n| {
                n.has_tag_name("line") && n.attribute("stroke-width") == Some("1.1")
            });
            assert_eq!(lines.count(), expected);
            assert!(!xml.descendants().any(|n| n.has_tag_name("text") && n.text() == Some("100")));
        }
    }

    #[test]
    fn symbolic_axis_ticks_use_signed_standard_deviation_offsets() {
        let mut p = defaults();
        p.set_s("region", "None");
        p.set_s("ticks", "Mean and SD");
        p.set_s("tick_extent", "4 SD");
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let ticks: Vec<_> = xml.descendants().filter(|n| n.has_tag_name("text")).filter_map(|n| n.text()).collect();
        assert_eq!(ticks, ["μ − 4σ", "μ − 3σ", "μ − 2σ", "μ − σ", "μ", "μ + σ", "μ + 2σ", "μ + 3σ", "μ + 4σ"]);
    }

    #[test]
    fn four_standard_deviations_add_both_outer_ticks() {
        let mut p = defaults();
        p.set_s("tick_extent", "4 SD");
        for (labels, left, right) in [("Values", "40", "160"), ("z-scores", "−4", "4")] {
            p.set_s("ticks", labels);
            let svg = render(&p);
            let xml = roxmltree::Document::parse(&svg).unwrap();
            let tick_count = xml.descendants().filter(|n| {
                n.has_tag_name("line") && n.attribute("stroke-width") == Some("1.8")
            }).count();
            assert_eq!(tick_count, 9);
            for endpoint in [left, right] {
                assert!(xml.descendants().any(|n| n.has_tag_name("text") && n.text() == Some(endpoint)));
            }
        }
    }

    #[test]
    fn four_sd_layout_fits_wide_ticks_and_tail_cutoffs() {
        let mut p = defaults();
        p.set_s("tick_extent", "4 SD");
        p.set_s("region", "Above");
        p.set_s("by", "z-scores");
        p.set_f("a", -4.1);
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let cutoff = xml.descendants().find(|n| n.has_tag_name("text") && n.text() == Some("z = −4.1")).unwrap();
        assert_eq!(cutoff.attribute("text-anchor"), Some("start"));

        p.set_f("mean", -1000.12);
        p.set_f("sd", 2500.015);
        p.set_s("label_size", "Large");
        p.set_s("region", "Between");
        p.set_s("by", "x values");
        p.set_f("a", 85.0);
        let svg = render(&p);
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let width: f64 = xml.root_element().attribute("width").unwrap().parse().unwrap();
        assert!(width > 640.0);
        let endpoint = xml.descendants().find(|n| n.has_tag_name("text") && n.text() == Some("−11000.18")).unwrap();
        let left_x: f64 = endpoint.attribute("x").unwrap().parse().unwrap();
        assert!(left_x > 50.0);
        for (value, anchor) in [("85", "end"), ("115", "start")] {
            let label = xml.descendants().find(|n| n.has_tag_name("text") && n.text() == Some(value)).unwrap();
            assert_eq!(label.attribute("text-anchor"), Some(anchor));
        }
    }

    #[test]
    fn print_style_is_hatched_and_grey() {
        let mut p = defaults();
        p.set_s("style", "Print");
        p.set_s("title", "Exam scores");
        p.set_s("x_title", "Score");
        p.set_s("area", "0.1");
        for by in ["x values", "Area"] {
            p.set_s("by", by);
            let svg = render(&p);
            assert!(svg.contains(r##"fill="url(#vs-hatch1)""##) && !svg.contains(INK));
            let png = crate::figures::to_png(&svg, 1.0).unwrap();
            let img = image::load_from_memory(&png).unwrap().to_rgba8();
            assert!(img.pixels().all(|px| px[0] == px[1] && px[1] == px[2]));
        }
    }

    #[test]
    fn odd_input_never_panics_or_prints_nan() {
        let mut p = defaults();
        let nan = f64::NAN;
        for (mean, sd, a, b) in [(100.0, 0.0, 85.0, 115.0), (100.0, -3.0, 85.0, 115.0), (nan, 15.0, 85.0, 115.0), (100.0, nan, 85.0, 115.0), (100.0, 15.0, nan, 115.0), (100.0, 15.0, 85.0, f64::INFINITY),
                                (1e300, 1e-300, -1e300, 1e300), (0.0, 1e-9, -5.0, 5.0), (0.0, 1e9, 1e12, -1e12), (0.0, 1.0, 50.0, 60.0), (0.0, 1.0, -60.0, -50.0)] {
            p.set_f("mean", mean);
            p.set_f("sd", sd);
            p.set_f("a", a);
            p.set_f("b", b);
            for region in ["None", "Below", "Above", "Between", "Outside"] {
                for by in ["x values", "z-scores"] {
                    p.set_s("region", region);
                    p.set_s("by", by);
                    let svg = render(&p);
                    assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"), "{mean} {sd} {a} {b} {region}");
                    assert!(!svg.contains("NaN") && !svg.contains("inf"), "{mean} {sd} {a} {b} {region} {by}: {svg}");
                }
            }
        }
    }

    #[test]
    fn relevance_follows_the_region() {
        let mut p = defaults();
        assert!(relevant("normal-curve", "a", &p) && relevant("normal-curve", "b", &p));
        p.set_s("region", "Below");
        assert!(!relevant("normal-curve", "a", &p) && relevant("normal-curve", "b", &p));
        p.set_s("region", "Above");
        assert!(relevant("normal-curve", "a", &p) && !relevant("normal-curve", "b", &p));
        p.set_s("region", "None");
        assert!(!relevant("normal-curve", "by", &p) && !relevant("normal-curve", "show_prob", &p));
        assert!(relevant("histogram", "a", &p));
    }

    #[test]
    fn examples_render() {
        for e in examples("normal-curve").unwrap() {
            let mut p = defaults();
            for (k, v) in e.params {
                p.0.insert(k.to_string(), v);
            }
            assert!(render(&p).contains("<polygon"), "{}", e.name);
        }
    }
}
