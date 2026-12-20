use super::*;
use crate::figures::{SHOW_ANSWERS, chemistry::vsepr};
use sha2::{Digest, Sha256};

pub(super) fn molecule_params() -> Vec<P> {
    common(vec![
        P::long("source", "SMILES or Molfile", "CC(C)O")
            .hint("One structure. Prepare it again after editing."),
        P::long("drawing", "Prepared RDKit paths", "")
            .hint("Paste the JSON from tools/science/molecule.py for custom molecules."),
    ])
}
#[derive(serde::Deserialize)]
struct Layout {
    sha256: String,
    paths: Vec<(String, bool, f64)>,
}
pub(super) fn molecule(p: &Params) -> Drawing {
    let source = p.s("source");
    let mut raw = p.s("drawing");
    if raw.is_empty() && source == "CC(C)O" {
        raw = include_str!("sample.json");
    }
    if raw.len() > 500_000 || source.len() > 65536 {
        return Err("The molecule exceeds the drawing limit.".into());
    }
    let layout: Layout =
        serde_json::from_str(raw).map_err(|_| "Prepare the molecule with RDKit.")?;
    if layout.sha256 != format!("{:x}", Sha256::digest(source.as_bytes())) {
        return Err("The source changed. Prepare again.".into());
    }
    let mut d = Doc::new(480., 280.);
    if layout.paths.is_empty() || layout.paths.len() > 6000 {
        return Err("Invalid path count.".into());
    }
    for (path, fill, width) in layout.paths {
        if !path.starts_with('M')
            || !path.bytes().all(|b| b"MLCQZz0123456789.,- ".contains(&b))
            || !(0.0..=12.).contains(&width)
            || (!fill && width == 0.)
        {
            return Err("Unsupported molecular path.".into());
        }
        d.path(
            &path,
            if fill { INK } else { "none" },
            if width > 0. { INK } else { "none" },
            width,
        );
    }
    d.describe("Molecular structure","Skeletal drawing. Vertices and unlabeled endpoints represent carbon. Hydrogen on carbon is implicit.");
    Ok(d)
}

pub(super) fn pair_params() -> Vec<P> {
    common(vec![
        P::choice("molecule", "Molecule", &["H2O", "NH3", "CH4"], "H2O"),
        P::bool(SHOW_ANSWERS, "Show answers", false),
    ])
}
pub(super) fn pair(p: &Params) -> Drawing {
    let m = vsepr::molecules()
        .iter()
        .find(|m| m.name == p.s("molecule") && matches!(m.name, "H2O" | "CH4" | "NH3"))
        .ok_or("Select water, ammonia or methane.")?;
    let mut d = Doc::new(540., if p.b(SHOW_ANSWERS) { 332. } else { 282. });
    label(&mut d, 134., 32., "Lewis", INK);
    label(&mut d, 404., 32., "Spatial model", INK);
    d.line(270., 22., 270., 261., PALE, 2.);
    // Center the asymmetric Lewis diagram by its visible extents.
    let (cx, cy) = match m.name {
        "H2O" => (102., 126.),
        "NH3" => (134., 126.),
        _ => (134., 156.),
    };
    label(&mut d, cx, cy + 6., m.central().sym, INK);
    // Four valence domains in each of these hydrides, single bonds only.
    for (i, (dx, dy)) in [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)]
        .into_iter()
        .enumerate()
    {
        if i < m.atoms.len() - 1 {
            d.line(
                cx + 17. * dx,
                cy + 17. * dy,
                cx + 67. * dx,
                cy + 67. * dy,
                INK,
                3.,
            );
            label(&mut d, cx + 83. * dx, cy + 83. * dy + 6., "H", BLUE);
        } else {
            for t in [-5., 5.] {
                d.circle(
                    cx + 23. * dx + t * dy,
                    cy + 23. * dy + t * dx,
                    3.,
                    GOLD,
                    GOLD,
                    1.,
                );
            }
        }
    }
    // Put the plane of water parallel to the page. For methane, keep all four
    // projected bonds long enough to distinguish the wedges and dashed bonds.
    let view = match m.name {
        "H2O" => vsepr::View::new(0., 90.),
        "CH4" => vsepr::View::new(0., 0.),
        _ => vsepr::View::new(m.open.0, m.open.1),
    };
    let points: Vec<_> = m
        .atoms
        .iter()
        .map(|a| view.screen(a.pos, (404., 154.), 92.))
        .collect();
    for &((x, y), z) in &points[1..] {
        if z < -0.1 {
            crate::figures::chemistry::dashed(&mut d, 404., 154., x, y, INK, 3.);
        } else if z > 0.1 {
            let angle = (y - 154.).atan2(x - 404.);
            let (s, c) = angle.sin_cos();
            d.poly(
                &[
                    (404., 154.),
                    (x - 7. * s, y + 7. * c),
                    (x + 7. * s, y - 7. * c),
                ],
                INK,
                INK,
                1.,
            );
        } else {
            d.line(404., 154., x, y, INK, 3.);
        }
    }
    for (a, &((x, y), _)) in m.atoms.iter().zip(&points) {
        d.circle(
            x,
            y,
            if a.central { 20. } else { 15. },
            if a.central { PALE } else { "#fff" },
            INK,
            2.,
        );
        label(&mut d, x, y + 6., a.sym, if a.central { INK } else { BLUE });
    }
    if p.b(SHOW_ANSWERS) {
        if m.name == "H2O" {
            // The water model is viewed in plane. Trace the actual H–O–H angle.
            let arc: Vec<_> = (0..=48)
                .map(|i| {
                    let a = (i as f64 / 48. - 0.5) * m.pairs[0].angle.to_radians();
                    (404. + 48. * a.sin(), 154. - 48. * a.cos())
                })
                .collect();
            d.polyline(&arc, TEAL, 2.5);
        }
        label(
            &mut d,
            270.,
            305.,
            &format!("{}   ·   {}", m.shape, m.angle_text()),
            TEAL,
        );
    }
    d.describe(
        "Lewis and spatial models",
        &format!(
            "{} shown as bonds and electron pairs beside a projection of its atoms.",
            m.name
        ),
    );
    if p.b(SHOW_ANSWERS) {
        d.describe(
            "Lewis and spatial models",
            &format!(
                "{} has {} geometry and a bond angle of {}.",
                m.name,
                m.shape,
                m.angle_text()
            ),
        );
    }
    Ok(d)
}

pub(super) fn lab_params() -> Vec<P> {
    common(vec![
        P::choice(
            "instrument",
            "Setup",
            &["Cylinder", "Beaker", "Burette", "Balance", "Thermometer"],
            "Cylinder",
        ),
        P::float("volume", "Volume reading (mL)", 0., 50., 0.1, 22.4),
        P::float("mass", "Mass (g)", 0., 999., 0.001, 69.658),
        P::int("temperature", "Temperature (°C)", 0, 100, 24),
        P::bool("labels", "Label apparatus", true),
        P::bool(SHOW_ANSWERS, "Show answers", false),
    ])
}
pub(super) fn lab(p: &Params) -> Drawing {
    let mut d = Doc::new(420., 380.);
    let kind = p.s("instrument");
    let mut value = if kind == "Beaker" {
        format!("≈ {:.0} mL", p.f("volume"))
    } else {
        format!("{:.1} mL", p.f("volume"))
    };
    let point;
    if kind == "Balance" {
        d.rect(60., 158., 300., 118., PALE, INK, 2.)
            .rect(94., 142., 232., 16., "#fff", INK, 2.);
        d.poly(
            &[(148., 141.), (165., 98.), (228., 87.), (266., 141.)],
            PALE,
            INK,
            2.,
        );
        d.rect(104., 192., 212., 54., "#fff", INK, 2.);
        value = format!("{:.3} g", p.f("mass"));
        label(&mut d, 210., 225., &value, INK);
        point = (248., 120.);
    } else {
        let burette = kind == "Burette";
        let temp = kind == "Thermometer";
        let half = match kind {
            "Beaker" => 80.,
            "Cylinder" => 37.,
            "Thermometer" => 9.,
            _ => 13.,
        };
        let (l, r) = (164. - half, 164. + half);
        let amount = if temp {
            p.i("temperature") as f64 / 100.
        } else if burette {
            1. - p.f("volume") / 50.
        } else {
            p.f("volume") / 50.
        };
        let y = 294. - 240. * amount;
        if temp {
            value = format!("{} °C", p.i("temperature"));
        }
        let bottom = if burette { 310. } else { 314. };
        if burette {
            d.line(58., 32., 58., 354., INK, 5.)
                .line(22., 355., 122., 355., INK, 6.)
                .line(58., 38., l, 38., INK, 5.);
            d.rect(159., 310., 10., 32., "#fff", INK, 2.)
                .line(146., 320., 182., 320., INK, 5.);
        }
        if temp {
            d.rect(l, 33., 18., 280., "#fff", INK, 2.)
                .rect(160., y, 8., 317. - y, GOLD, GOLD, 1.)
                .circle(164., 320., 17., GOLD, INK, 2.);
        } else {
            d.path(
                &format!(
                    "M {l} {} Q 164 {} {r} {} V {bottom} H {l} Z",
                    y - 6.,
                    y + 6.,
                    y - 6.
                ),
                PALE,
                BLUE,
                2.,
            );
            d.polyline(
                &[(l, 30.), (l, bottom), (r, bottom), (r, 30.), (r + 10., 25.)],
                INK,
                2.5,
            );
            if kind == "Cylinder" {
                d.rect(l - 14., 314., 102., 10., PALE, INK, 2.);
            }
        }
        let ticks = if kind == "Beaker" { 10 } else { 50 };
        for i in 0..=ticks {
            let h = 54. + 240. * i as f64 / ticks as f64;
            let major = i % (ticks / 5) == 0;
            d.line(l, h, l - if major { 16. } else { 8. }, h, INK, 1.5);
            if major {
                let n =
                    (if burette { i } else { ticks - i }) * (if temp { 100 } else { 50 }) / ticks;
                super::super::chemistry::tx(
                    &mut d,
                    l - 23.,
                    h + 5.,
                    15.,
                    "end",
                    INK,
                    false,
                    &n.to_string(),
                );
            }
        }
        label(&mut d, l - 22., 27., if temp { "°C" } else { "mL" }, INK);
        point = (if temp { 168. } else { 164. }, y);
    }
    let detailed = matches!(kind, "Cylinder" | "Burette");
    if detailed {
        // Same divisions and direction as the main instrument. Leave the estimated
        // digit to the student and show it numerically only on the answer key.
        let v = p.f("volume");
        let low = (v.round() - 2.).clamp(0., 46.);
        let up = kind == "Cylinder";
        let screen = |amount: f64| {
            if up {
                244. - (amount - low) * 40.
            } else {
                84. + (amount - low) * 40.
            }
        };
        let h = screen(v);
        d.line(164., point.1, 220., point.1, TEAL, 1.8)
            .line(220., point.1, 241., h, TEAL, 1.8);
        d.rect(241., 59., 164., 211., "#fff", INK, 1.5);
        d.path(
            &format!(
                "M 312 {} Q 349 {} 386 {} V 259 H 312 Z",
                h - 8.,
                h + 8.,
                h - 8.
            ),
            PALE,
            BLUE,
            2.,
        );
        for x in [312., 386.] {
            d.line(x, 70., x, 259., INK, 2.);
        }
        for i in 0..=4 {
            let mark = low + i as f64;
            let y = screen(mark);
            d.line(291., y, 323., y, INK, 2.);
            label(&mut d, 269., y + 6., &format!("{mark:.0}"), INK);
        }
        super::super::chemistry::dashed(&mut d, 292., h, 349., h, TEAL, 1.7);
        if p.b("labels") {
            label(&mut d, 323., 40., "Meniscus (mL)", INK);
        }
    }
    if p.b("labels") && !detailed {
        let (x, y) = point;
        let end = y.clamp(70., 255.);
        d.polyline(&[(x + 2., y), (275., end), (286., end)], TEAL, 1.8);
        label(
            &mut d,
            346.,
            end + 6.,
            if kind == "Balance" {
                "Sample"
            } else if kind == "Thermometer" {
                "Column"
            } else {
                "Meniscus"
            },
            TEAL,
        );
    }
    if p.b("labels") {
        label(
            &mut d,
            if kind == "Burette" { 305. } else { 210. },
            364.,
            kind,
            INK,
        );
    }
    if p.b(SHOW_ANSWERS) && kind != "Balance" {
        label(&mut d, 335., 311., &value, GOLD);
    }
    d.describe(
        "Laboratory instrument",
        &if kind == "Balance" {
            format!("Digital balance displaying {value}.")
        } else if p.b(SHOW_ANSWERS) {
            format!("{kind} reading {value}.")
        } else if detailed {
            let direction=if kind=="Burette" {"downward"}else{"upward"};
            format!("{kind} with a magnified meniscus. The scale increases {direction} by 1 mL per division.")
        } else {
            format!("{kind} with a graduated scale and a marked liquid level.")
        },
    );
    Ok(d)
}
