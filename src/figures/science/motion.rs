use super::*;
pub(super) fn params() -> Vec<P> {
    common(vec![
        P::choice(
            "model",
            "Change",
            &[
                "Reaction",
                "Evaporation",
                "Mixture",
                "Heat transfer",
                "Liquid level",
            ],
            "Reaction",
        ),
        P::int("count", "Groups of four particles", 1, 4, 2),
        P::float("initial", "Initial volume (mL)", 0., 30., 0.1, 13.5),
        P::float("final", "Final volume (mL)", 0., 30., 0.1, 22.4),
        P::int("progress", "Progress (%)", 0, 100, 100),
        P::bool("animate", "Animate SVG on screen", false),
        P::int("seconds", "Duration (s)", 2, 15, 6),
    ])
}

pub(super) fn draw(p: &Params) -> Drawing {
    let mut d = Doc::new(520., 302.);
    let progress = p.i("progress") as f64 / 100.;
    for x in [130., 390.] {
        d.rect(x - 112., 52., 224., 225., "#fff", INK, 2.);
        label(
            &mut d,
            x,
            32.,
            if x < 200. {
                "Before"
            } else if progress < 1. {
                "During"
            } else {
                "After"
            },
            INK,
        );
    }
    frame(&mut d, p, 130., 0.);
    // No script or external player. A single pass ends at the same frame as the static fallback.
    let start = d.len();
    frame(&mut d, p, 390., progress);
    if p.b("animate") && progress > 0. && p.s("theme") != "Print" {
        let last = d.cut(start);
        let duration = p.i("seconds");
        let n = 24;
        let mut css = String::from("@media screen and (prefers-reduced-motion: no-preference){");
        for i in 0..n {
            let a = i * 10000 / n;
            let b = (i + 1) * 10000 / n;
            css.push_str(&format!("@keyframes vs{duration}f{i}{{0%,100%{{opacity:0}}{:.2}%{{opacity:1}}{:.2}%{{opacity:0}}}}.vs{duration}f{i}{{animation:vs{duration}f{i} {duration}s step-end 1}}",a as f64/100.,b as f64/100.));
            d.raw(&format!("<g class=\"vs{duration}f{i}\" opacity=\"0\">"));
            frame(&mut d, p, 390., progress * i as f64 / n as f64);
            d.raw("</g>");
        }
        css.push_str(&format!("@keyframes vs{duration}End{{0%{{opacity:0}}100%{{opacity:1}}}}.vs{duration}End{{animation:vs{duration}End {duration}s step-end 1}}}}"));
        d.raw(&format!(
            "<style>{css}</style><g class=\"vs{duration}End\">{last}</g>"
        ));
    }
    let description = match p.s("model") {
        "Liquid level" => format!(
            "Two cylinders on a common scale. The readings are {:.1} and {:.1} mL.",
            p.f("initial"),
            level(p, progress)
        ),
        "Heat transfer" => format!(
            "Equal heat capacities. The two bodies start at 80 and 20 °C and reach {:.0} and {:.0} °C.",
            80. - 30. * progress,
            20. + 30. * progress
        ),
        _ => format!(
            "{} shown in equal boxes. Each box contains {} particles.",
            p.s("model"),
            4 * p.i("count")
        ),
    };
    d.describe("Change over time", &description);
    Ok(d)
}
fn level(p: &Params, t: f64) -> f64 {
    p.f("initial") + (p.f("final") - p.f("initial")) * t
}
fn frame(d: &mut Doc, p: &Params, x: f64, t: f64) {
    match p.s("model") {
        "Liquid level" => {
            let v = level(p, t);
            d.rect(x - 32., 226. - 5. * v, 64., 5. * v, PALE, BLUE, 2.);
            d.polyline(
                &[
                    (x - 32., 68.),
                    (x - 32., 226.),
                    (x + 32., 226.),
                    (x + 32., 68.),
                ],
                INK,
                2.,
            );
            for i in 0..=30 {
                let y = 226. - i as f64 * 5.;
                d.line(
                    x - 32.,
                    y,
                    x - if i % 10 == 0 { 48. } else { 40. },
                    y,
                    INK,
                    1.4,
                );
                if i % 10 == 0 {
                    label(d, x - 67., y + 6., &i.to_string(), INK);
                }
            }
            label(d, x, 259., &format!("{v:.1} mL"), INK);
        }
        "Heat transfer" => {
            for (offset, temp, color) in [(-48., 80. - 30. * t, GOLD), (48., 20. + 30. * t, BLUE)] {
                let y = 208. - temp * 1.5;
                d.rect(x + offset - 36., y, 72., 208. - y, PALE, color, 2.);
                label(d, x + offset, 239., &format!("{temp:.0} °C"), INK);
            }
            if t < 1. {
                d.arrow(x - 30., 72., x + 30., 72., INK, 2.5);
            }
        }
        mode => {
            let n = p.i("count").clamp(1, 4) as usize;
            for i in 0..n {
                let cx = x + if n == 1 {
                    0.
                } else if i % 2 == 0 {
                    -52.
                } else {
                    52.
                };
                let cy = if n <= 2 {
                    164.
                } else if i < 2 {
                    113.
                } else {
                    216.
                };
                let mut atoms = Vec::new();
                for j in 0..4 {
                    let a = if j % 2 == 0 { -1. } else { 1. };
                    let b = if j < 2 { -1. } else { 1. };
                    let (xx, yy) = match mode {
                        "Reaction" => (cx + a * (20. + 15. * t), cy + b * (35. - 15. * t)),
                        "Mixture" => {
                            let angle = t * TAU / 8.;
                            (
                                cx + 25. * (a * angle.cos() - b * angle.sin()),
                                cy + 25. * (a * angle.sin() + b * angle.cos()),
                            )
                        }
                        _ => {
                            let k = 4 * i + j;
                            let start =
                                (x - 51. + (k % 4) as f64 * 34., 255. - (k / 4) as f64 * 32.);
                            let end = (
                                x - 81. + (k % 4) as f64 * 53. + (k / 4 % 2) as f64 * 10.,
                                245. - (k / 4) as f64 * 54.
                                    - (k % 2) as f64 * 14.
                                    - (4 - n) as f64 * 36.,
                            );
                            (
                                start.0 * (1. - t) + end.0 * t,
                                start.1 * (1. - t) + end.1 * t,
                            )
                        }
                    };
                    atoms.push((xx, yy));
                }
                if mode == "Reaction" && !(0.38..0.62).contains(&t) {
                    for (a, b) in if t < 0.5 {
                        [(0, 1), (2, 3)]
                    } else {
                        [(0, 2), (1, 3)]
                    } {
                        d.line(atoms[a].0, atoms[a].1, atoms[b].0, atoms[b].1, INK, 4.);
                    }
                }
                for (j, (xx, yy)) in atoms.into_iter().enumerate() {
                    let first = mode == "Evaporation" || j < 2;
                    let color = if first { BLUE } else { GOLD };
                    d.circle(xx, yy, 13., if first { PALE } else { "#fff" }, color, 2.);
                    label(d, xx, yy + 6., if first { "A" } else { "B" }, color);
                }
            }
        }
    }
}
