//! Portable science drawings. External layout is prepared explicitly and saved as data.
//! Rendering a shared question never executes a process or loads a URL.
use super::{FigureDef, ParamDef as P, Params, Subject, faq::Faq, svg::Doc};
use std::f64::consts::TAU;
mod chemistry;
mod maps;
mod motion;
#[cfg(test)]
mod tests;
const INK: &str = "#182d43";
const BLUE: &str = "#006592";
const TEAL: &str = "#007364";
const GOLD: &str = "#a53d16";
const PALE: &str = "#d9edf9";
type Drawing = Result<Doc, String>;
struct Entry {
    id: &'static str,
    subject: Subject,
    title: &'static str,
    blurb: &'static str,
    params: fn() -> Vec<P>,
    draw: fn(&Params) -> Drawing,
    render: fn(&Params) -> String,
    tip: &'static str,
}
macro_rules! entry {
    ($id:literal,$subject:ident,$title:literal,$blurb:literal,$params:path,$draw:path,$tip:literal) => {
        Entry {
            id: $id,
            subject: Subject::$subject,
            title: $title,
            blurb: $blurb,
            params: $params,
            draw: $draw,
            render: |p| render($id, p),
            tip: $tip,
        }
    };
}
static TYPES: &[Entry] = &[
    entry!(
        "molecular-structure",
        Chemistry,
        "Molecular structure",
        "A chemical structure drawn from SMILES or a Molfile.",
        chemistry::molecule_params,
        chemistry::molecule,
        "Use the RDKit action after changing SMILES or Molfile text. Save the prepared drawing with the question."
    ),
    entry!(
        "lewis-vsepr",
        Chemistry,
        "Lewis and VSEPR comparison",
        "Compare a Lewis structure with a three-dimensional model of the same molecule.",
        chemistry::pair_params,
        chemistry::pair,
        "The left model counts electrons. The right model projects the arrangement in space. Use Show answers for the geometry and angle."
    ),
    entry!(
        "lab-apparatus",
        Chemistry,
        "Laboratory apparatus",
        "A labeled experimental setup with adjustable instrument readings.",
        chemistry::lab_params,
        chemistry::lab,
        "Choose the instrument first. Read the bottom of a concave meniscus. Burette graduations increase downward."
    ),
    entry!(
        "science-comparison",
        Chemistry,
        "Change over time",
        "Compare particles, heat transfer or a liquid level at two times.",
        motion::params,
        motion::draw,
        "Scrub the progress slider to inspect a stage. Motion is optional. Print and reduced motion keep the selected stage."
    ),
    entry!(
        "science-callouts",
        Chemistry,
        "Scientific annotations",
        "A dimensioned specimen with automatically spaced callouts.",
        callout_params,
        callouts,
        "Enter one horizontal position, vertical position and short label per line. Positions are percentages from the upper left."
    ),
    entry!(
        "dna-feature-map",
        Biology,
        "DNA feature map",
        "Linear or circular map of annotated sequence intervals.",
        maps::dna_params,
        maps::dna,
        "Feature coordinates start at zero. The end is excluded. A minus sign indicates the reverse strand."
    ),
    entry!(
        "pathway-process",
        Biology,
        "Biological pathway",
        "A process diagram with directed production and consumption arcs.",
        maps::path_params,
        maps::pathway,
        "Use a linear sequence of entities separated by processes. Each square represents a process."
    ),
    entry!(
        "feynman-diagram",
        Physics,
        "Feynman diagram",
        "Two vertices connected by a virtual photon, with time running to the right.",
        maps::particle_params,
        maps::particle,
        "Arrows show fermion flow. An antiparticle arrow points against the direction of time. The wavy line represents a photon."
    ),
];
fn entry(id: &str) -> Option<&'static Entry> {
    TYPES.iter().find(|d| d.id == id)
}
pub fn known(id: &str) -> bool {
    entry(id).is_some()
}
pub fn defs() -> Vec<FigureDef> {
    TYPES
        .iter()
        .map(|d| FigureDef {
            id: d.id,
            subject: d.subject,
            title: d.title,
            blurb: d.blurb,
            params: d.params,
            render: d.render,
        })
        .collect()
}
pub fn faq(id: &str) -> &'static [Faq] {
    // Each topic has its own first answer. Remaining items describe the shared export controls.
    static FAQ: std::sync::LazyLock<Vec<[Faq; 4]>> = std::sync::LazyLock::new(|| {
        TYPES.iter().map(|e|[
        Faq{q:"How do I read this figure?",a:e.tip},
        Faq{q:"How do I make a handout?",a:"Choose Print for black ink on white. Check the student copy before sharing."},
        Faq{q:"What belongs in the description?",a:"Describe the visible relationships and given values. Leave conclusions for the solution."},
        Faq{q:"Can I edit it later?",a:"Keep the figure parameters with your question. An exported picture alone does not store the controls."}
    ]).collect()
    });
    TYPES
        .iter()
        .position(|e| e.id == id)
        .map_or(&[], |i| &FAQ[i])
}
pub fn relevant(id: &str, k: &str, p: &Params) -> Option<bool> {
    Some(match (id, k) {
        ("molecular-structure", "drawing") => cfg!(target_arch = "wasm32"),
        ("science-comparison", "count") => {
            matches!(p.s("model"), "Reaction" | "Evaporation" | "Mixture")
        }
        ("science-comparison", "initial" | "final") => p.s("model") == "Liquid level",
        ("science-comparison", "seconds") => p.b("animate"),
        ("lab-apparatus", "mass") => p.s("instrument") == "Balance",
        ("lab-apparatus", "temperature") => p.s("instrument") == "Thermometer",
        ("lab-apparatus", "volume") => !matches!(p.s("instrument"), "Balance" | "Thermometer"),
        _ => return None,
    })
}
fn common(mut params: Vec<P>) -> Vec<P> {
    params.push(P::choice(
        "theme",
        "Appearance",
        &["Light", "Dark", "Print"],
        "Light",
    ));
    params.push(
        P::text("description", "Accessible description", "")
            .hint("Describe the givens without revealing the solution."),
    );
    params
}
fn render(id: &str, p: &Params) -> String {
    let e = entry(id).unwrap();
    let mut d = match (e.draw)(p) {
        Ok(d) => d,
        Err(msg) => {
            let mut d = Doc::new(560., 120.);
            label(&mut d, 280., 48., "Check the figure settings", INK);
            label(&mut d, 280., 84., &msg, GOLD);
            return d.describe(e.title, &msg).finish();
        }
    };
    if !p.s("description").trim().is_empty() {
        d.describe(e.title, p.s("description"));
    }
    let s = super::svg::annotate(&d.finish(), e.title, e.blurb);
    // Change paint attributes only, never user text.
    let colors = match p.s("theme") {
        "Dark" => [
            "#132134", "#f2f6ff", "#8cd6ff", "#82e4ce", "#ffb697", "#26445f",
        ],
        "Print" => [
            "#ffffff", "#111111", "#111111", "#111111", "#111111", "#eeeeee",
        ],
        _ => return s,
    };
    let mut out = s;
    for (src, to) in ["#fff", INK, BLUE, TEAL, GOLD, PALE].iter().zip(colors) {
        for a in ["fill", "stroke"] {
            out = out.replace(&format!("{a}=\"{src}\""), &format!("{a}=\"{to}\""));
        }
    }
    out
}
pub fn check(id: &str, p: &Params) -> Option<Result<(), String>> {
    entry(id).map(|e| (e.draw)(p).map(|_| ()))
}
fn label(d: &mut Doc, x: f64, y: f64, s: &str, color: &str) {
    super::chemistry::tx(d, x, y, 18., "middle", color, true, s)
}
fn short(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= n && !s.chars().any(char::is_control)
}
fn callout_params() -> Vec<P> {
    common(vec![
        P::long(
            "labels",
            "x %, y %, label",
            "40,0,Surface\n54,40,Inclusion\n100,81,Boundary",
        ),
        P::text("dimension", "Dimension", "12 mm"),
    ])
}
fn callouts(p: &Params) -> Drawing {
    let mut d = Doc::new(500., 320.);
    let mut rows = Vec::new();
    for row in p.s("labels").lines().filter(|r| !r.trim().is_empty()) {
        let mut f = row.splitn(3, ',').map(str::trim);
        let mut pos = || {
            f.next()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|x| (0.0..=100.).contains(x))
                .ok_or("Use positions from 0 to 100.")
        };
        let (x, y) = (pos()?, pos()?);
        let s = f.next().unwrap_or("");
        if !short(s, 12) || rows.len() >= 7 {
            return Err("Use 1–7 labels of at most 12 characters.".into());
        }
        rows.push((36. + x * 2., 30. + y * 2., s));
    }
    if rows.is_empty() || !short(p.s("dimension"), 14) {
        return Err("Provide labels and a short dimension.".into());
    }
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    d.rect(36., 30., 200., 200., PALE, INK, 2.);
    d.describe(
        "Dimensioned specimen",
        &format!(
            "Width {}. Labels from top to bottom: {}.",
            p.s("dimension"),
            rows.iter().map(|r| r.2).collect::<Vec<_>>().join(", ")
        ),
    );
    let mut last = 0.;
    for (i, &(x, y, s)) in rows.iter().enumerate() {
        let line = y
            .max(last + 32.)
            .min(248. - 32. * (rows.len() - 1 - i) as f64);
        if s.eq_ignore_ascii_case("inclusion") {
            d.circle(x, y, 16., "#fff", TEAL, 2.);
        }
        d.circle(x, y, 4., GOLD, GOLD, 1.).polyline(
            &[(x, y), (250., y), (280., line), (296., line)],
            INK,
            1.6,
        );
        super::chemistry::tx(&mut d, 304., line + 6., 17., "start", INK, false, s);
        last = line;
    }
    for x in [36., 236.] {
        d.line(x, 240., x, 278., INK, 1.5);
    }
    d.arrow_with(36., 266., 236., 266., INK, 1.8, "", true);
    label(&mut d, 136., 298., p.s("dimension"), INK);
    Ok(d)
}

/// Export and fit paths must never save the editor's diagnostic in place of a drawing.
pub fn validate_output(id: &str, p: &Params, svg: &str) -> Result<(), String> {
    let Some(valid) = check(id, p) else {
        return Ok(());
    };
    valid?;
    let edges = super::clip::find(svg).ok_or("Could not lay out the science figure.")?;
    if edges.is_clipped() {
        return Err(super::clip::describe(&edges));
    }
    let overlaps = collisions(svg)?;
    if !overlaps.is_empty() {
        return Err(overlaps.join(", "));
    }
    Ok(())
}

/// Only called from an explicit desktop action or the local authoring CLI.
#[cfg(not(target_arch = "wasm32"))]
pub fn prepare_molecule(source: &str) -> Result<String, String> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    if source.len() > 65536 {
        return Err("Use one molecule below 64 KiB.".into());
    }
    let python = std::env::var_os("VERSHION_SCIENCE_PYTHON").unwrap_or_else(|| "python3".into());
    let mut child = Command::new(python)
        .args([
            "-I",
            "-c",
            include_str!("../../../tools/science/molecule.py"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Set VERSHION_SCIENCE_PYTHON to a Python with RDKit.")?;
    let sent = child.stdin.take().unwrap().write_all(source.as_bytes());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let msg = String::from_utf8_lossy(&output.stderr);
        return Err(if msg.contains("ModuleNotFoundError") {
            "Install RDKit and set VERSHION_SCIENCE_PYTHON.".into()
        } else {
            "RDKit could not read this molecule. Check the structure and valences.".into()
        });
    }
    sent.map_err(|e| e.to_string())?;
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

/// Check actual laid-out text (including transforms), separately from canvas clipping.
pub fn collisions(svg: &str) -> Result<Vec<String>, String> {
    let ink = super::clip::ink(svg).ok_or("Could not lay out SVG")?;
    let labels: Vec<_> = ink
        .iter()
        .filter(|i| i.kind.starts_with("text '"))
        .collect();
    let mut result = vec![];
    for (i, a) in labels.iter().enumerate() {
        for b in &labels[..i] {
            let (u, v) = (a.bbox, b.bbox);
            if u.r.min(v.r) - u.l.max(v.l) > 1. && u.b.min(v.b) - u.t.max(v.t) > 1. {
                result.push(format!("{} overlaps {}", a.kind, b.kind));
                if result.len() >= 10 {
                    return Ok(result);
                }
            }
        }
    }
    Ok(result)
}

pub(super) fn handles(id: &str, p: &Params) -> Vec<super::interact::Handle> {
    use super::interact::Handle;
    match id {
        "lab-apparatus" if p.s("instrument") != "Balance" => {
            let temp = p.s("instrument") == "Thermometer";
            let inverted = p.s("instrument") == "Burette";
            let level = if temp {
                p.i("temperature") as f64 / 100.
            } else if inverted {
                1. - p.f("volume") / 50.
            } else {
                p.f("volume") / 50.
            };
            vec![Handle::knob(
                (164., 294. - 240. * level),
                "Drag to adjust the reading",
                move |p, (_, y)| {
                    if !y.is_finite() {
                        return;
                    }
                    let t = ((294. - y) / 240.).clamp(0., 1.);
                    if temp {
                        p.set_i("temperature", (100. * t).round() as i64);
                    } else {
                        p.set_f(
                            "volume",
                            ((if inverted { 1. - t } else { t }) * 500.).round() / 10.,
                        );
                    }
                },
            )]
        }
        "science-comparison" => vec![Handle::zone(
            (390., 164.),
            (224., 225.),
            "Click to step through the change",
            |p| {
                p.set_i(
                    "progress",
                    if p.i("progress") >= 100 {
                        0
                    } else {
                        (p.i("progress") + 10).min(100)
                    },
                );
            },
        )],
        "science-callouts" => p
            .s("labels")
            .lines()
            .take(7)
            .enumerate()
            .filter_map(|(i, row)| {
                let mut fields = row.splitn(3, ',').map(str::trim);
                let (x, y) = (
                    fields.next()?.parse::<f64>().ok()?,
                    fields.next()?.parse::<f64>().ok()?,
                );
                if !(0.0..=100.).contains(&x) || !(0.0..=100.).contains(&y) {
                    return None;
                }
                let text = fields.next()?.to_owned();
                Some(Handle::knob(
                    (36. + 2. * x, 30. + 2. * y),
                    "Move callout",
                    move |p, (xx, yy)| {
                        if !xx.is_finite() || !yy.is_finite() {
                            return;
                        }
                        let mut lines: Vec<_> = p.s("labels").lines().map(str::to_owned).collect();
                        if let Some(line) = lines.get_mut(i) {
                            *line = format!(
                                "{:.1},{:.1},{}",
                                ((xx - 36.) / 2.).clamp(0., 100.),
                                ((yy - 30.) / 2.).clamp(0., 100.),
                                text
                            );
                            p.set_s("labels", &lines.join("\n"));
                        }
                    },
                ))
            })
            .collect(),
        _ => vec![],
    }
}
