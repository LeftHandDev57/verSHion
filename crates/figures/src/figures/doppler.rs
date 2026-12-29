//! A stationary listener and two point sources compared at the same instant.
//! Each circle expands about the source's position at emission in the medium's frame.
use super::svg::{self, Doc, Fills};
use super::{Example, FigureDef, ParamDef, Params, SHOW_ANSWERS, Subject, Value, answers_param, math};

pub const ID: &str = "doppler-effect";
const TITLE: &str = "Doppler effect";
const FRONTS: i32 = 5;
const RADIUS: f64 = 150.0;
const MID: f64 = 274.0;
const MAX_SPEED: i64 = 180;
const MIN_SOUND: i64 = 300;

pub fn defs() -> Vec<FigureDef> {
    vec![FigureDef {
        id: ID,
        subject: Subject::Physics,
        title: TITLE,
        blurb: "Compare circular sound wavefronts from a stationary source and a moving source at a fixed observer.",
        params,
        render,
    }]
}

fn params() -> Vec<ParamDef> {
    vec![
        ParamDef::int("source_speed", "Source speed (m/s)", 0, MAX_SPEED, 68)
            .hint("Set to zero for two stationary sources. The observer stays on the right."),
        ParamDef::choice("direction", "Source direction", &["Right", "Left"], "Right"),
        ParamDef::int("sound_speed", "Sound speed (m/s)", MIN_SOUND, 400, 340)
            .hint("All wavefronts travel at this speed in the still medium."),
        ParamDef::int("frequency", "Emitted frequency (Hz)", 100, 1000, 340),
        answers_param(),
        svg::style_param(),
        svg::label_size_param(),
    ]
}

pub fn examples(id: &str) -> Option<Vec<Example>> {
    if id != ID {
        return None;
    }
    let setup = |name, speed, direction: &str, freq| Example {
        name,
        params: vec![
            ("source_speed", Value::I(speed)),
            ("direction", Value::S(direction.into())),
            ("frequency", Value::I(freq)),
        ],
    };
    Some(vec![
        setup("Both sources at rest", 0, "Right", 340),
        setup("Approaching the observer", 68, "Right", 340),
        setup("Moving away at the same speed", 68, "Left", 340),
        setup("A horn at half the speed of sound", 170, "Right", 440),
    ])
}

fn observer(d: &mut Doc, x: f64, y: f64) {
    d.poly(&[(x, y - 8.0), (x + 7.0, y), (x, y + 8.0), (x - 7.0, y)], "#111", "#fff", 1.5);
}

fn render(p: &Params) -> String {
    // Disjoint speed ranges also keep the tightest gap at least 12 px wide.
    let c = p.i("sound_speed").clamp(MIN_SOUND, 400) as f64;
    let f = p.i("frequency").clamp(100, 1000) as f64;
    let speed = p.i("source_speed").clamp(0, MAX_SPEED) as f64;
    let left = p.s("direction") == "Left";
    let velocity = if left { -speed } else { speed };
    let direction = if left { "left" } else { "right" };
    let motion = if speed == 0.0 { "At rest".to_string() } else { format!("{speed} m/s {direction}") };

    let mut d = Doc::new(720.0, 575.0);
    let fills = Fills::new(p);
    let wave = fills.line(0);
    let source = fills.line(3);
    let label = svg::label_factor(p.s("label_size"));
    let answers = p.b(SHOW_ANSWERS);
    let spacing_hint = "Spacing is measured horizontally through each source.";
    let comparison = if speed == 0.0 {
        "Both sources are at rest and both sets of circles are evenly spaced.".to_string()
    } else {
        let behind = if left { "right" } else { "left" };
        format!(
            "The left source is at rest and its circles are evenly spaced. The right source moves {direction} at {speed} m/s. Its circles are closer together on the {direction} and farther apart on the {behind}."
        )
    };
    let mut desc = format!(
        "Two snapshots after five periods. Both sources emit at {f} Hz. Sound travels at {c} m/s in all directions. Circles are centred where each crest was emitted. The dot marks the source now and the diamond to its right marks a stationary observer. {comparison} {spacing_hint}"
    );

    // Reserve the space above the circles for the givens, symbol key and motion.
    d.text(180.0, 26.0, 16.0 * label, "middle", &format!("Sound speed {c} m/s"));
    d.text(540.0, 26.0, 16.0 * label, "middle", &format!("Emitted frequency {f} Hz"));
    d.circle(78.0, 57.0, 6.0, source, "#111", 1.2);
    d.text(94.0, 62.0, 15.0 * label, "start", "Source now");
    d.line(286.0, 57.0, 310.0, 57.0, wave, 2.4);
    d.text(320.0, 62.0, 15.0 * label, "start", "Wavefront");
    observer(&mut d, 490.0, 57.0);
    d.text(506.0, 62.0, 15.0 * label, "start", "Fixed observer");
    d.text(360.0, 455.0, 15.0 * label, "middle", spacing_hint);

    // The oldest displayed crest left x0 five periods ago and just reached the
    // observer. Use one isotropic scale for both panels, even when f changes.
    let period = 1.0 / f;
    let now = f64::from(FRONTS) * period;
    let scale = RADIUS / (c * now);
    for (panel, x0, u, heading) in [("left", 180.0, 0.0, "At rest"), ("right", 540.0, velocity, motion.as_str())] {
        d.text(x0, 102.0, 18.0 * label, "middle", heading);
        if u != 0.0 {
            let sign = u.signum();
            d.arrow(x0 + sign * 102.0, 95.0, x0 + sign * 148.0, 95.0, source, 3.0);
        }
        for i in 0..FRONTS {
            let emitted = f64::from(i) * period;
            let centre = x0 + u * emitted * scale;
            let radius = c * (now - emitted) * scale;
            d.circle(centre, MID, radius, "none", wave, 2.4);
        }
        d.circle(x0 + u * now * scale, MID, 6.0, source, "#111", 1.2);
        observer(&mut d, x0 + RADIUS, MID);

        // These are axial spacings. The observer is always on the right, so
        // use that spacing, before rounding, for the arrival rate.
        let right = (c - u) * period;
        let readout = |value, places| if answers { math::fmt(value, places) } else { "______".into() };
        let left_label = readout((c + u) * period, 4);
        let right_label = readout(right, 4);
        let heard = readout(c / right, 2);
        for (x, title, value) in [(x0 - 84.0, "Left spacing", &left_label), (x0 + 84.0, "Right spacing", &right_label)]
        {
            d.text(x, 486.0, 15.0 * label, "middle", title);
            d.text(x, 515.0, 17.0 * label, "middle", &format!("{value} m"));
        }
        d.line(x0 - RADIUS, 532.0, x0 + RADIUS, 532.0, "#777", 1.5);
        d.text(x0, 560.0, 17.0 * label, "middle", &format!("Observer hears {heard} Hz"));
        if answers {
            desc.push_str(&format!(" In the {panel} panel the spacing is {left_label} m on the left and {right_label} m on the right. The observer hears {heard} Hz."));
        }
    }
    d.describe(TITLE, &desc);
    d.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figures::{answer_pair, census, clip, params_from_json, registry};
    use roxmltree::Document;
    use serde_json::json;

    fn def() -> FigureDef {
        registry().into_iter().find(|d| d.id == ID).unwrap()
    }

    #[test]
    fn crest_centres_radii_and_axial_gaps_at_one_instant() {
        let d = def();
        for (c, f) in [(300, 100), (300, 1000), (343, 440), (400, 100), (400, 1000)] {
            for u in [-180_i32, -30, 0, 1, 68, 180] {
                let p = params_from_json(
                    &d,
                    &json!({
                        "source_speed": u.abs(), "direction": if u < 0 { "Left" } else { "Right" },
                        "sound_speed": c, "frequency": f,
                    }),
                );
                let svg = d.svg(&p);
                let doc = Document::parse(&svg).unwrap();
                let circles: Vec<_> = doc
                    .descendants()
                    .filter(|n| n.has_tag_name("circle"))
                    .map(|n| ["cx", "cy", "r"].map(|k| n.attribute(k).unwrap().parse::<f64>().unwrap()))
                    .filter(|[_, y, _]| *y == MID)
                    .collect();
                assert_eq!(circles.len(), 12); // five crests and the present source per panel
                // Read back both panels' labels independently of the drawing scale.
                let mut spacings = doc
                    .descendants()
                    .filter(|n| n.has_tag_name("text"))
                    .filter_map(|n| n.text()?.strip_suffix(" m")?.parse::<f64>().ok());
                let mut heard = doc.descendants().filter(|n| n.has_tag_name("text")).filter_map(|n| {
                    n.text()?.strip_prefix("Observer hears ")?.strip_suffix(" Hz")?.parse::<f64>().ok()
                });
                let metres_per_px = 5.0 * c as f64 / f as f64 / RADIUS;
                for (panel, x0, velocity) in [(&circles[..6], 180.0, 0.0), (&circles[6..], 540.0, u as f64)] {
                    let ratio = velocity / c as f64;
                    for expected in [c as f64 + velocity, c as f64 - velocity] {
                        assert!((spacings.next().unwrap() - expected / f as f64).abs() < 0.000051);
                    }
                    assert!((heard.next().unwrap() - f as f64 / (1.0 - ratio)).abs() < 0.0051);
                    for (i, &[x, _, r]) in panel.iter().enumerate() {
                        let age = 5 - i;
                        let travel = x0 + RADIUS * ratio - x;
                        assert!((travel - 30.0 * age as f64 * ratio).abs() < 0.006);
                        if age > 0 {
                            assert_eq!(r, 30.0 * age as f64);
                        }
                    }
                    for pair in panel[..5].windows(2) {
                        for sign in [-1.0, 1.0] {
                            let edge = |a: [f64; 3]| a[0] + sign * a[2];
                            let gap = (edge(pair[0]) - edge(pair[1])).abs();
                            assert!(gap >= 12.0);
                            let expected = (c as f64 - sign * velocity) / f as f64;
                            assert!((gap * metres_per_px - expected).abs() < 0.011 * metres_per_px);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn reversing_the_motion_swaps_spacings_but_keeps_the_listener_on_the_right() {
        let d = def();
        for (direction, left, right, heard) in
            [("Right", "0.8477 m", "0.7114 m", "482.17 Hz"), ("Left", "0.7114 m", "0.8477 m", "404.61 Hz")]
        {
            let p = params_from_json(
                &d,
                &json!({
                    "direction": direction, "source_speed": 30, "sound_speed": 343, "frequency": 440,
                }),
            );
            let (student, key) = answer_pair(&d, &p).unwrap();
            let doc = Document::parse(&key).unwrap();
            let labels: Vec<_> =
                doc.descendants().filter(|n| n.has_tag_name("text")).map(|n| n.text().unwrap()).collect();
            assert!(labels.ends_with(&[
                "Left spacing",
                left,
                "Right spacing",
                right,
                &format!("Observer hears {heard}")
            ]));
            assert_eq!(key.matches(">0.7795 m<").count(), 2);
            for svg in [&student, &key] {
                assert!(svg.contains("Sound speed 343 m/s") && svg.contains("Emitted frequency 440 Hz"));
                assert!(svg.contains("330.00,266.00") && svg.contains("690.00,266.00"));
                assert!(svg.contains(r#"role="img""#) && svg.contains("<title>Doppler effect</title>"));
                assert!(svg.contains("stationary observer"));
            }
            let geometry = |svg: &str| {
                let doc = Document::parse(svg).unwrap();
                doc.descendants()
                    .filter(|n| matches!(n.tag_name().name(), "circle" | "polygon" | "line"))
                    .map(|n| svg[n.range()].to_owned())
                    .collect::<Vec<_>>()
            };
            assert_eq!(geometry(&student), geometry(&key));
            assert_eq!(student.matches("______").count(), 6);
            for answer in [left, right, heard, "0.7795 m", "hears 440 Hz"] {
                assert!(!student.contains(answer), "{answer} leaked into the student SVG");
            }
        }
    }

    #[test]
    fn student_description_conveys_the_visible_pattern_without_the_readout() {
        let d = def();
        for (speed, direction, pattern) in [
            (0, "Left", "both sets of circles are evenly spaced"),
            (68, "Left", "closer together on the left and farther apart on the right"),
            (68, "Right", "closer together on the right and farther apart on the left"),
        ] {
            let p = params_from_json(&d, &json!({"source_speed": speed, "direction": direction, "show_answers": false}));
            let svg = d.svg(&p);
            let doc = Document::parse(&svg).unwrap();
            let desc = doc.descendants().find(|n| n.has_tag_name("desc")).unwrap().text().unwrap();
            assert!(desc.contains(pattern) && !desc.contains("observer hears"));
            let hint = "Spacing is measured horizontally through each source.";
            assert!(desc.contains(hint));
            assert!(doc.descendants().any(|n| n.has_tag_name("text") && n.text() == Some(hint)));
        }
    }

    #[test]
    fn extremes_keep_every_label_clear_of_ink_and_print_neutral() {
        let d = def();
        for size in ["Small", "Medium", "Large"] {
            for style in ["Colour", "Print"] {
                for (direction, speed, c, f) in
                    [("Left", 180, 301, 997), ("Right", 180, 300, 1000), ("Right", 0, 400, 100)]
                {
                    let p = params_from_json(
                        &d,
                        &json!({
                            "label_size": size, "style": style, "direction": direction,
                            "source_speed": speed, "sound_speed": c, "frequency": f,
                        }),
                    );
                    let (student, key) = answer_pair(&d, &p).unwrap();
                    for svg in [student, key] {
                        if style == "Print" {
                            assert!(census::non_grey_paints_within(&svg, 0).is_empty());
                        }
                        let ink = clip::ink(&svg).unwrap();
                        let mut labels = 0;
                        for (i, a) in ink.iter().enumerate().filter(|(_, a)| a.kind.starts_with("text ")) {
                            labels += 1;
                            let b = a.bbox;
                            assert!(b.l > 0.0 && b.r < 720.0 && b.t > 0.0 && b.b < 575.0, "{a:?}");
                            for (j, other) in ink.iter().enumerate() {
                                let o = other.bbox;
                                assert!(
                                    i == j || b.r + 2.0 < o.l || o.r + 2.0 < b.l || b.b + 2.0 < o.t || o.b + 2.0 < b.t,
                                    "{a:?} overlaps {other:?}"
                                );
                            }
                        }
                        assert_eq!(labels, 18);
                    }
                }
            }
        }
    }

    #[test]
    fn malformed_speeds_and_zero_frequency_cannot_create_a_sonic_source() {
        let mut p = Params::defaults(&params());
        p.set_i("source_speed", i64::MAX);
        p.set_f("sound_speed", f64::NAN);
        p.set_i("frequency", 0);
        let svg = render(&p);
        assert!(svg.contains("Sound speed 300 m/s"));
        assert!(svg.contains("Emitted frequency 100 Hz"));
        assert!(svg.contains("Observer hears 250 Hz"));
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
    }
}
