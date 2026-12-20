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
    let heat = p.s("model") == "Heat transfer";
    let mut d = Doc::new(520., if heat { 336. } else { 302. });
    let progress = p.i("progress") as f64 / 100.;
    for x in [130., 390.] {
        d.rect(x - 112., 52., 224., 225., "#fff", INK, 2.);
    }
    label(&mut d, 130., 32., "Before", INK);
    if heat {
        label(
            &mut d,
            260.,
            311.,
            "Equal heat capacities · No heat loss",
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
        let n = 48;
        let mut css = String::from("@media screen and (prefers-reduced-motion: no-preference){");
        for i in 0..n {
            let a = i * 10000 / n;
            let b = (i + 1) * 10000 / n;
            css.push_str(&format!("@keyframes vs{duration}f{i}{{100%{{opacity:0}}{:.2}%{{opacity:1}}{:.2}%{{opacity:0}}}}.vs{duration}f{i}{{animation:vs{duration}f{i} {duration}s step-end 1}}",a as f64/100.,b as f64/100.));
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
        "Evaporation" => format!(
            "{} particles of one substance. Particles leave the liquid surface and spread through the space above it.",
            4 * p.i("count")
        ),
        "Mixture" => format!(
            "{} A and {} B particles start on opposite sides. They mix without bonding.",
            2 * p.i("count"),
            2 * p.i("count")
        ),
        _ => format!(
            "{} A–A and {} B–B pairs start together. The same atoms rearrange into A–B pairs.",
            p.i("count"),
            p.i("count")
        ),
    };
    d.describe("Change over time", &description);
    Ok(d)
}
fn level(p: &Params, t: f64) -> f64 {
    p.f("initial") + (p.f("final") - p.f("initial")) * t
}
fn frame(d: &mut Doc, p: &Params, x: f64, t: f64) {
    if x > 200. {
        label(
            d,
            x,
            32.,
            if t >= 1. {
                "After"
            } else if t == 0. {
                "Start"
            } else {
                "During"
            },
            INK,
        );
    }
    match p.s("model") {
        "Liquid level" => {
            let v = level(p, t);
            let h = 226. - 5. * v;
            d.path(
                &format!(
                    "M {} {} Q {x} {} {} {} V 231 H {} Z",
                    x - 32.,
                    h - 4.,
                    h + 4.,
                    x + 32.,
                    h - 4.,
                    x - 32.
                ),
                PALE,
                BLUE,
                2.,
            );
            d.line(x - 44., 231., x + 44., 231., INK, 3.);
            d.polyline(
                &[
                    (x - 32., 68.),
                    (x - 32., 231.),
                    (x + 32., 231.),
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
                label(d, x - 35., 76., "Heat", TEAL);
                d.arrow(x - 6., 70., x + 57., 70., TEAL, 2.5);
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
                        "Mixture" => mixing(x, i, j, n, t),
                        _ => evaporation(x, i, j, n, t),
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

// Exchange adjacent particles along opposite semicircles. Row spacing leaves clearance
// even when a moving particle passes between two stationary neighbors.
fn mixing(x: f64, row: usize, col: usize, n: usize, t: f64) -> (f64, f64) {
    let y = 164.5 + (row as f64 - (n - 1) as f64 / 2.) * 50.;
    let base = |c: usize| x + (c as f64 - 1.5) * 42.;
    let swap = |left: usize, c: usize, u: f64| {
        let sign = if c == left { -1. } else { 1. };
        let angle = std::f64::consts::PI * u;
        (
            base(left) + 21. + sign * 21. * angle.cos(),
            y + sign * 21. * angle.sin(),
        )
    };
    // Adjacent rows share the same passage. Alternate their turns so that
    // a pair never enters it while a neighboring pair is already crossing.
    let phase = if n == 1 { t } else { t * 3. - (row % 2) as f64 };
    if phase <= 1. && (col == 1 || col == 2) {
        return swap(1, col, phase.max(0.));
    }
    let c = if phase > 1. { [0, 2, 1, 3][col] } else { col };
    if phase > 1. && row % 2 == 1 {
        return swap(c / 2 * 2, c, phase - 1.);
    }
    (base(c), y)
}

// Only particles at the exposed surface escape. The lower layers stay close and
// staggered while vapor particles travel independently into the headspace.
fn evaporation(x: f64, row: usize, col: usize, n: usize, t: f64) -> (f64, f64) {
    let k = (row * 3 + col) % 4;
    let dx = [-3., 2., -2., 3.][k];
    let dy = [1., -2., 2., -1.][k];
    let bx = x + (col as f64 - 1.5) * 37. + if row % 2 == 0 { -6. } else { 6. } + dx;
    let by = 255. - row as f64 * 33. + dy;
    if row + 1 < n || (n == 1 && col % 2 == 1) {
        return (
            bx + 1.5 * (TAU * t + col as f64).sin(),
            by + 1.2 * (TAU * t + row as f64).sin(),
        );
    }
    let u = ((t - [0.15, 0., 0.33, 0.22][col]) / 0.66).clamp(0., 1.);
    let end_x = x + [-82., -29., 28., 79.][col];
    let end_y = [103., 76., 133., 88.][col];
    (
        bx + (end_x - bx) * u + 3. * (TAU * u).sin(),
        by + (end_y - by) * u,
    )
}
