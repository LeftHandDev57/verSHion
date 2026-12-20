use super::*;

pub(super) fn dna_params() -> Vec<P> {
    common(vec![
        P::choice("layout", "Map", &["Linear", "Circular"], "Linear"),
        P::int("length", "Sequence length (bp)", 1, 100000000, 1000),
        P::long(
            "features",
            "Start, end, strand, name",
            "50,240,+,Region A\n320,560,-,Region B\n625,940,+,Region C",
        )
        .hint("Zero-based, end exclusive. One interval per row."),
    ])
}
pub(super) fn dna(p: &Params) -> Drawing {
    let len = p.i("length");
    let mut features = vec![];
    for line in p.s("features").lines().filter(|s| !s.trim().is_empty()) {
        let mut parts = line.splitn(4, ',').map(str::trim);
        let mut coord = || {
            parts
                .next()
                .and_then(|s| s.parse::<i64>().ok())
                .ok_or("Check start and end coordinates.")
        };
        let (a, b) = (coord()?, coord()?);
        let dir = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("");
        if a < 0
            || a >= b
            || b > len
            || !matches!(dir, "+" | "-")
            || !short(name, 14)
            || features.len() >= 10
        {
            return Err("Check intervals, strand and names (≤ 10 rows).".into());
        }
        features.push((a, b, dir, name));
    }
    if features.is_empty() {
        return Err("Add a feature.".into());
    }
    let circular = p.s("layout") == "Circular";
    let h = if circular {
        (features.len() as f64 * 56. + 48.).max(380.)
    } else {
        102. + features.len() as f64 * 59.
    };
    let mut d = Doc::new(560., h);
    let cy = h / 2.;
    let coord = |i: i64| i as f64 / len as f64;
    if circular {
        d.circle(166., cy, 130., "none", INK, 1.6);
        label(&mut d, 166., cy + 6., &format!("{len} bp"), INK);
        label(&mut d, 166., cy - 152., "0", INK);
        d.line(166., cy - 145., 166., cy - 130., INK, 2.);
    } else {
        d.line(28., 48., 532., 48., INK, 2.);
        for i in 0..=10 {
            let x = 28. + 50.4 * i as f64;
            d.line(x, 48., x, if i % 5 == 0 { 60. } else { 54. }, INK, 1.5);
        }
        label(&mut d, 280., 32., "Coordinates (bp)", INK);
        super::super::chemistry::tx(&mut d, 28., 32., 17., "start", INK, false, "0");
        super::super::chemistry::tx(
            &mut d,
            532.,
            32.,
            17.,
            "end",
            INK,
            false,
            &format!("{len} bp"),
        );
    }
    let mut desc = format!(
        "{} map, {len} base pairs. Zero-based intervals, end excluded.",
        p.s("layout")
    );
    for (i, (a, b, dir, name)) in features.iter().copied().enumerate() {
        let color = [TEAL, BLUE, GOLD][i % 3];
        let (start, end) = if dir == "+" {
            (coord(a), coord(b))
        } else {
            (coord(b), coord(a))
        };
        desc.push_str(&format!(" {name} {a} to {b}, strand {dir}."));
        if circular {
            let r = 122. - i as f64 * 8.;
            let point = |f: f64| (166. + r * (TAU * f).sin(), cy - r * (TAU * f).cos());
            let pts: Vec<_> = (0..=180)
                .map(|k| point(start + (end - start) * k as f64 / 180.))
                .collect();
            d.polyline(&pts, color, 5.);
            let span = (end - start).abs() * TAU * r;
            if span > 36. {
                let (tx, ty) = point(end);
                let (ax, ay) = point(end - (end - start) * 16. / span);
                d.arrow_sized(ax, ay, tx, ty, color, 3., "", false, 14.);
            }
            let (x, y) = point((start + end) / 2.);
            d.circle(x, y, 10., "#fff", color, 1.5);
            super::super::chemistry::tx(
                &mut d,
                x,
                y + 4.,
                12.,
                "middle",
                INK,
                true,
                &(i + 1).to_string(),
            );
            let yy = cy - 5. + (i as f64 - (features.len() - 1) as f64 / 2.) * 56.;
            super::super::chemistry::tx(
                &mut d,
                315.,
                yy,
                16.,
                "start",
                color,
                true,
                &format!("{}. {name} ({dir})", i + 1),
            );
            super::super::chemistry::tx(
                &mut d,
                315.,
                yy + 22.,
                16.,
                "start",
                INK,
                false,
                &format!("{a}–{b} bp"),
            );
        } else {
            let y = 82. + 59. * i as f64;
            let (x1, x2) = (28. + 504. * start, 28. + 504. * end);
            d.line(28., y, 532., y, PALE, 2.);
            if (x1 - x2).abs() > 20. {
                d.arrow(x1, y, x2, y, color, 5.);
            } else {
                d.line(x1, y, x2, y, color, 4.);
            }
            label(
                &mut d,
                280.,
                y + 29.,
                &format!("{name}   {a}–{b}   ({dir})"),
                INK,
            );
        }
    }
    label(&mut d, 280., h - 14., "Zero-based · End excluded", INK);
    d.describe("DNA features", &desc);
    Ok(d)
}
pub(super) fn path_params() -> Vec<P> {
    common(vec![
        P::long(
            "entities",
            "Entities in process order",
            "Input\nIntermediate\nOutput",
        )
        .hint("One short name per line. Two to six entities."),
        P::choice(
            "glyph",
            "Entity glyph",
            &["Simple chemical", "Macromolecule"],
            "Simple chemical",
        ),
    ])
}
pub(super) fn pathway(p: &Params) -> Drawing {
    let entities: Vec<_> = p.s("entities").lines().map(str::trim).take(7).collect();
    if !(2..=6).contains(&entities.len()) || entities.iter().any(|s| !short(s, 15)) {
        return Err("Use 2–6 names of at most 15 characters.".into());
    }
    let mut d = Doc::new(400., 108. * entities.len() as f64 + 36.);
    for (i, s) in entities.iter().enumerate() {
        let y = 54. + 108. * i as f64;
        let r = if p.s("glyph") == "Macromolecule" {
            10
        } else {
            25
        };
        d.raw(&format!(r#"<rect x="77" y="{}" width="246" height="50" rx="{r}" fill="{PALE}" stroke="{BLUE}" stroke-width="2"/>"#,y-25.));
        label(&mut d, 200., y + 6., s, INK);
        if i + 1 < entities.len() {
            d.line(200., y + 25., 200., y + 46., INK, 2.)
                .rect(192., y + 46., 16., 16., "#fff", INK, 2.)
                .arrow(200., y + 62., 200., y + 83., INK, 2.);
        }
    }
    let key_y = 108. * entities.len() as f64 + 8.;
    d.rect(104., key_y - 8., 16., 16., "#fff", INK, 2.);
    label(&mut d, 218., key_y + 6., "Process step", INK);
    d.describe(
        "Process sequence",
        &format!("{}. Each square is a process.", entities.join(" produces ")),
    );
    Ok(d)
}
pub(super) fn particle_params() -> Vec<P> {
    common(vec![
        P::choice(
            "process",
            "Interaction",
            &["Electron–muon scattering", "Electron–positron annihilation"],
            "Electron–muon scattering",
        ),
        P::bool("labels", "Particle labels", true),
    ])
}
pub(super) fn particle(p: &Params) -> Drawing {
    let mut d = Doc::new(480., 304.);
    let ann = p.s("process") == "Electron–positron annihilation";
    let (a, b) = if ann {
        ((142., 134.), (338., 134.))
    } else {
        ((240., 73.), (240., 195.))
    };
    let wave: Vec<_> = (0..=160)
        .map(|i| {
            let t = i as f64 / 160.;
            let offset = 7. * (TAU * 8. * t).sin();
            (
                a.0 + (b.0 - a.0) * t + if ann { 0. } else { offset },
                a.1 + (b.1 - a.1) * t + if ann { offset } else { 0. },
            )
        })
        .collect();
    d.polyline(&wave, BLUE, 2.5);
    for (i, (x, y)) in [(62., 36.), (62., 232.), (418., 36.), (418., 232.)]
        .into_iter()
        .enumerate()
    {
        let (vx, vy) = if if ann { i < 2 } else { i % 2 == 0 } {
            a
        } else {
            b
        };
        d.line(x, y, vx, vy, INK, 2.5);
        let (mx, my) = ((x + vx) / 2., (y + vy) / 2.);
        let sign = if (i < 2) ^ (ann && i % 2 == 1) {
            1.
        } else {
            -1.
        };
        d.arrow_sized(
            mx,
            my,
            mx + sign * (vx - x) * 0.16,
            my + sign * (vy - y) * 0.16,
            INK,
            2.5,
            "",
            false,
            16.,
        );
        if p.b("labels") {
            label(
                &mut d,
                if i < 2 { 32. } else { 448. },
                y + 6.,
                if ann {
                    ["e⁻", "e⁺", "μ⁻", "μ⁺"][i]
                } else {
                    ["e⁻", "μ⁻", "e⁻", "μ⁻"][i]
                },
                INK,
            );
        }
    }
    for (x, y) in [a, b] {
        d.circle(x, y, 4., INK, INK, 1.);
    }
    if p.b("labels") {
        label(
            &mut d,
            if ann { 240. } else { 270. },
            if ann { 110. } else { 140. },
            "γ*",
            BLUE,
        );
    }
    d.arrow(110., 272., 370., 272., TEAL, 2.);
    label(&mut d, 72., 278., "Time", TEAL);
    d.describe(
        "Feynman diagram",
        if p.b("labels") {
            if ann {"An electron and positron annihilate via a virtual photon to produce a muon and antimuon. Antiparticle arrows point against time."} else {"An electron and muon exchange a virtual photon. Both fermion arrows follow time from left to right."}
        } else {
            "Two fermion vertices linked by a wavy line. Time runs to the right."
        },
    );
    Ok(d)
}
