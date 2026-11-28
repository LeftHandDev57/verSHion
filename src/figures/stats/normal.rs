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

pub fn relevant(fig: &str, key: &str, p: &Params) -> bool {
    match (fig, key) {
        ("normal-curve", "a") => p.s("by") != "Area" && matches!(p.s("region"), "Above" | "Between" | "Outside"),
        ("normal-curve", "b") => p.s("by") != "Area" && matches!(p.s("region"), "Below" | "Between" | "Outside"),
        ("normal-curve", "area") => p.s("by") == "Area" && p.s("region") != "None",
        ("normal-curve", "sd_guide_style") => p.b("sd_guides"),
        ("normal-curve", "by" | "show_prob") => p.s("region") != "None",
        _ => true,
    }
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
    vec![
        ParamDef::float("mean", "Mean", -10000.0, 10000.0, 1.0, 100.0),
        ParamDef::float("sd", "Standard deviation", 0.001, 10000.0, 1.0, 15.0),
        ParamDef::choice("region", "Shade", &["None", "Below", "Above", "Between", "Outside"], "Between").hint("Below and Above use one bound; Between shades the middle; Outside shades both tails"),
        ParamDef::choice("by", "Find bounds from", &["x values", "z-scores", "Area"], "x values"),
        ParamDef::text("area", "Shaded area", "")
            .hint("Enter a decimal, fraction or percent. Two-bound regions use equal distances from the mean."),
        ParamDef::float("a", "Lower bound", -10000.0, 10000.0, 0.5, 85.0),
        ParamDef::float("b", "Upper bound", -10000.0, 10000.0, 0.5, 115.0),
        ParamDef::bool("show_prob", "Write the area as a probability", true),
        ParamDef::bool("sd_guides", "Show standard-deviation guides", false),
        ParamDef::choice("sd_guide_style", "Guide style", &["Dashed", "Solid"], "Dashed"),
        ParamDef::choice("section_percent", "Section percentages", &["Off", "Empirical rule", "Exact"], "Off"),
        ParamDef::choice("tick_extent", "Tick extent", &["3 SD", "4 SD"], "3 SD"),
        ParamDef::choice("ticks", "Axis labels", &["Values", "z-scores", "Mean and SD", "Values and z-scores", "Blank lines", "None"], "Values"),
        ParamDef::choice("second_ticks", "Second axis row", &["Automatic", "None", "Values", "z-scores", "Mean and SD", "Blank lines"], "Automatic")
            .hint("Automatic adds a z-score row for Values and z-scores. An explicit choice sets the second row independently."),
        ParamDef::text("extra_ticks", "Additional ticks", "")
            .hint("Enter x values separated by commas. Decimals and fractions are accepted."),
        ParamDef::choice("tick_direction", "Tick direction", &["Below", "Above"], "Below"),
        ParamDef::text("title", "Title", ""),
        ParamDef::text("x_title", "Horizontal axis title", ""),
        svg::style_param(),
        svg::label_size_param(),
        answers_param().hint("Off keeps the shaded region and hides the result students need to find"),
    ]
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
    let region = p.s("region");
    let by_z = p.s("by") == "z-scores";
    let to_z = |v: f64| if by_z { v } else { (v - mean) / sd };
    let (ra, rb) = region_bounds(region, p.f("a"), p.f("b"));
    let area_mode = p.s("by") == "Area" && region != "None";
    let area = if area_mode { parse_area(p.s("area")) } else { None };
    let invalid_area = area_mode && area.is_none();
    let (za, zb) = if let Some(area) = area {
        bounds_for_area(region, area)
    } else {
        if !(ra.is_finite() && rb.is_finite()) {
            return message("Enter the bounds as numbers");
        }
        (to_z(ra), to_z(rb))
    };
    let show_answers = p.b(SHOW_ANSWERS);
    let k = svg::label_factor(p.s("label_size"));
    let fs = 14.0 * k;
    let (title, x_title) = (p.s("title").trim(), p.s("x_title").trim());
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
    let readout = region != "None" && (p.b("show_prob") || invalid_area);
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
    let (plot_lo, plot_hi) = (-plot_extent, plot_extent);
    let margin = (tick_width / 2.0 + 8.0).max(28.0);
    let w = (2.0 * range_sd * (tick_width + 6.0) + 2.0 * margin).max(640.0);
    let x_px = |z| margin + (z - plot_lo) / (plot_hi - plot_lo) * (w - 2.0 * margin);

    let mut primary_levels = Vec::new();
    let mut secondary_levels = Vec::new();
    let mut axis_labels = Vec::new();
    let blank_width = |size: f64| size * 3.25;
    for (z, text) in &extra_ticks {
        let x = x_px(*z);
        let depth = axis_label_level(&mut primary_levels, x, label_width(text, fs));
        axis_labels.push((x, 0, depth, false, text.clone()));
    }
    if !extra_ticks.is_empty() {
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
    let h = 360.0 + (k - 1.0) * 50.0 + if two_line { fs * 1.2 } else { 0.0 } + extra_height;
    let top = if title.is_empty() { 22.0 } else { 32.0 + fs * 1.4 } + if readout { fs * 2.2 } else { 0.0 };
    let bottom = 26.0 + fs * if two_line { 3.2 } else { 2.0 } + if x_title.is_empty() { 0.0 } else { fs * 1.7 } + extra_height;
    let f = chart::Frame { w, h, l: margin, r: margin, t: top, b: bottom, x0: plot_lo, x1: plot_hi, y0: 0.0, y1: pdf(0.0) * 1.12 };

    let closest_curve_y = |left: f64, right: f64| {
        let nearest = f.px(0.0).clamp(left, right);
        let z = (nearest - f.left()) / (f.right() - f.left()) * (plot_hi - plot_lo) + plot_lo;
        f.py(pdf(z))
    };

    let mut d = Doc::new(w, h);
    d.defs(&fills.defs());
    if !title.is_empty() {
        label(&mut d, w / 2.0, 14.0 + fs * 1.4, fs * 1.3, "middle", title);
    }

    let region_fill = fills.series(usize::from(fills.is_print()));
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
    let shade = if invalid_area { "None" } else { region };
    for (lo, hi) in intervals(shade, za, zb, plot_lo, plot_hi) {
        let mut points = vec![(f.px(lo), f.bottom())];
        points.extend(curve_points(lo, hi));
        points.push((f.px(hi), f.bottom()));
        d.poly(&points, &region_fill, "none", 0.0);
    }
    if p.b("sd_guides") {
        let guide_ink = if fills.is_print() { "#666666" } else { "#59616d" };
        for step in -tick_extent..=tick_extent {
            let z = f64::from(step);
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
    d.line(f.left() - 8.0, f.bottom(), f.right() + 8.0, f.bottom(), ink, 2.2);

    let mut occupied_labels = Vec::<(f64, f64, f64, f64)>::new();
    // Bound markers give the cutoff. In area mode that cutoff is the answer.
    if shade != "None" && (!area_mode || show_answers) {
        let marks: Vec<f64> = match region {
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
            let (x, y) = (f.px(z), f.py(pdf(z)));
            d.raw(&format!(r#"<line x1="{x:.2}" y1="{:.2}" x2="{x:.2}" y2="{y:.2}" stroke="{ink}" stroke-width="1.6" stroke-dasharray="5 4"/>"#, f.bottom()));
            let value = if by_z { z } else { mean + z * sd };
            let text = if by_z { format!("z = {}", chart::fmt((value * 1000.0).round() / 1000.0)) } else { chart::fmt((value * 1000.0).round() / 1000.0) };
            let size = fs * 0.95;
            let width = label_width(&text, size);
            // Put a pair on opposite sides so close bounds can both be read.
            let prefer_left = if paired { index == 0 } else { z < 0.0 };
            let outside = if prefer_left { x - 7.0 - width < 8.0 } else { x + 7.0 + width > w - 8.0 };
            let to_left = prefer_left != ((tick_extent == 4 || !extra_ticks.is_empty()) && outside);
            let (lx, anchor) = if to_left { (x - 7.0, "end") } else { (x + 7.0, "start") };
            let (left, right) = if to_left { (lx - width, lx) } else { (lx, lx + width) };
            let mut ly = y - 7.0;
            if tick_extent == 4 || !extra_ticks.is_empty() {
                // The point nearest the mean is the highest curve point under the label.
                ly = ly.min(closest_curve_y(left, right) - 7.0);
                if let Some((old_left, old_right, old_y)) = previous_label {
                    if left < old_right && old_left < right && (ly - old_y).abs() < size + 4.0 {
                        ly = old_y - size - 4.0;
                    }
                }
                previous_label = Some((left, right, ly));
            }
            label(&mut d, lx, ly, size, anchor, &text);
            occupied_labels.push((left - 2.0, right + 2.0, ly - size - 2.0, ly + 3.0));
        }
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
                let x = f.px(z).clamp(inset, w - inset);
                let peak_height = f.bottom() - f.py(pdf(z));
                let left = x - width / 2.0 - 2.0;
                let right = x + width / 2.0 + 2.0;
                let mut y = f.bottom() - (0.29 * peak_height).max(fs);
                if peak_height < size * 4.0 {
                    y = y.min(closest_curve_y(x - width / 2.0, x + width / 2.0) - 4.0);
                }
                // Lift an annotation clear of previously drawn cutoff or percentage labels.
                while let Some(top) = occupied_labels.iter()
                    .filter(|&&(lo, hi, top, bottom)| left < hi && lo < right && y - size - 2.0 < bottom && top < y + 3.0)
                    .map(|&(_, _, top, _)| top).min_by(f64::total_cmp)
                {
                    y = top - 4.0;
                }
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
        if !extra_ticks.is_empty() {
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
    if !x_title.is_empty() {
        label(&mut d, w / 2.0, h - 10.0, fs * 1.1, "middle", x_title);
    }

    if invalid_area {
        label(&mut d, w / 2.0, top - fs * 0.9, fs * 1.15, "middle", "Enter an area greater than 0 and less than 1");
    } else if readout && show_answers {
        let prob = prob_text(area.unwrap_or_else(|| probability(region, za, zb)));
        let (va, vb) = if area.is_some() {
            (mean + za * sd, mean + zb * sd)
        } else {
            (ra, rb)
        };
        let var = if by_z { "Z" } else { "X" };
        let num = |v: f64| chart::fmt((v * 1000.0).round() / 1000.0);
        let event = match region {
            "Below" => format!("{var} < {}", num(vb)),
            "Above" => format!("{var} > {}", num(va)),
            "Between" => format!("{} < {var} < {}", num(va), num(vb)),
            _ => format!("{var} < {} or {var} > {}", num(va), num(vb)),
        };
        label(&mut d, w / 2.0, top - fs * 0.9, fs * 1.15, "middle", &format!("P({event}) = {prob}"));
    } else if area_mode && readout {
        let area_label = format!("Shaded area = {}", p.s("area").trim());
        label(&mut d, w / 2.0, top - fs * 0.9, fs * 1.15, "middle", &area_label);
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
    fn default_shades_one_region_and_writes_the_area() {
        let svg = render(&defaults());
        assert_eq!(svg.matches("<polygon").count(), 1);
        assert!(svg.contains("P(85 &lt; X &lt; 115) = 0.6827"), "{svg}");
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
