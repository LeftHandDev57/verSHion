use super::*;
use crate::figures::{self, Kind, start_params};

fn assert_render(d: &FigureDef, p: &Params) {
    let s = d.svg(p);
    let tag = format!("{} {:?}", d.id, p.0);
    check(d.id, p)
        .unwrap()
        .unwrap_or_else(|e| panic!("{tag}: {e}"));
    assert!(s.contains("<desc>") && s.contains("role=\"img\""), "{tag}");
    roxmltree::Document::parse(&s).unwrap();
    figures::validate_svg(&s).unwrap();
    let edges = figures::clip::find(&s).unwrap();
    assert!(!edges.is_clipped(), "{tag}: {edges:?}");
    let overlaps = collisions(&s).unwrap();
    assert!(overlaps.is_empty(), "{tag}: {overlaps:?}");
}
#[test]
fn render_themes_and_choices() {
    for d in defs() {
        for theme in ["Light", "Dark", "Print"] {
            let mut p = start_params(&d);
            p.set_s("theme", theme);
            assert_render(&d, &p);
            for pd in (d.params)() {
                if pd.key == "theme" {
                    continue;
                }
                match pd.kind {
                    Kind::Choice(opts) => {
                        for o in opts {
                            let mut q = p.clone();
                            q.set_s(pd.key, o);
                            assert_render(&d, &q);
                        }
                    }
                    Kind::Bool => {
                        let mut q = p.clone();
                        q.set_b(pd.key, !p.b(pd.key));
                        assert_render(&d, &q);
                    }
                    _ => {}
                }
            }
        }
    }
}
#[test]
fn conservation_and_static_fallback() {
    let d = defs()
        .into_iter()
        .find(|d| d.id == "science-comparison")
        .unwrap();
    let mut p = start_params(&d);
    for mode in ["Reaction", "Evaporation", "Mixture"] {
        p.set_s("model", mode);
        p.set_i("count", 4);
        for step in 0..=24 {
            p.set_i("progress", step * 100 / 24);
            let svg = d.svg(&p);
            assert_eq!(svg.matches("<circle ").count(), 32);
            if mode != "Evaporation" {
                assert_eq!(svg.matches(">A</text>").count(), 16);
            }
            assert!(collisions(&svg).unwrap().is_empty(), "{mode} {step}");
        }
    }
    p.set_b("animate", true);
    assert!(d.svg(&p).contains("prefers-reduced-motion"));
    p.set_s("theme", "Print");
    assert!(!d.svg(&p).contains("@keyframes"));
}
#[test]
fn input_and_answer_boundaries() {
    for d in defs() {
        let mut p = start_params(&d);
        if let Some((student, key)) = figures::answer_pair(&d, &p) {
            assert_ne!(student, key);
            for answer in ["22.4 mL", "104.5", "bent"] {
                assert!(!student.contains(answer));
            }
        }
        p.set_s("description", "<script>alert(0)</script>");
        assert!(!d.svg(&p).contains("<script>"));
    }
    let mut p = Params::defaults(&chemistry::molecule_params());
    p.set_s("source", "O");
    assert!(chemistry::molecule(&p).is_err());
    p.set_s("source", "CC(C)O");
    p.set_s(
        "drawing",
        &include_str!("sample.json").replace("M 119", "M <script>119"),
    );
    assert!(chemistry::molecule(&p).is_err());
    let mut p = Params::defaults(&maps::dna_params());
    p.set_s("features", "50,5,+,reverse");
    assert!(maps::dna(&p).is_err());
}

#[test]
fn diagnostic_is_never_a_finished_figure() {
    let d = defs()
        .into_iter()
        .find(|d| d.id == "molecular-structure")
        .unwrap();
    let mut p = start_params(&d);
    p.set_s("source", "changed since preparation");
    assert!(validate_output(d.id, &p, &d.svg(&p)).is_err());
    let s = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="80"><text x="20" y="40">First</text><text x="22" y="40">Second</text></svg>"#;
    assert_eq!(collisions(s).unwrap().len(), 1);
}

#[test]
fn handles_respect_the_scale_direction() {
    let d = defs()
        .into_iter()
        .find(|d| d.id == "lab-apparatus")
        .unwrap();
    for (kind, value) in [("Cylinder", 40.), ("Burette", 10.)] {
        let mut p = start_params(&d);
        p.set_s("instrument", kind);
        let hs = handles(d.id, &p);
        hs[0].drag.as_ref().unwrap()(&mut p, (164., 102.));
        assert_eq!(p.f("volume"), value);
    }
}

#[test]
fn every_animation_has_the_same_print_frame() {
    let d = defs()
        .into_iter()
        .find(|d| d.id == "science-comparison")
        .unwrap();
    for model in [
        "Evaporation",
        "Reaction",
        "Mixture",
        "Heat transfer",
        "Liquid level",
    ] {
        let mut p = start_params(&d);
        p.set_s("model", model);
        let still = figures::to_png(&d.svg(&p), 1.).unwrap();
        p.set_b("animate", true);
        let animated = d.svg(&p);
        assert!(still == figures::to_png(&animated, 1.).unwrap(), "{model}");
        validate_output(d.id, &p, &animated).unwrap();
    }
}

#[test]
fn all_particle_frames_stay_separate_and_inside_the_box() {
    let d = defs()
        .into_iter()
        .find(|d| d.id == "science-comparison")
        .unwrap();
    let mut p = start_params(&d);
    p.set_b("animate", true);
    for mode in ["Evaporation", "Mixture", "Reaction"] {
        p.set_s("model", mode);
        for n in 1..=4 {
            p.set_i("count", n);
            let svg = d.svg(&p);
            let doc = roxmltree::Document::parse(&svg).unwrap();
            let frames: Vec<_> = doc.descendants().filter(|g| g.has_tag_name("g")).collect();
            assert_eq!(frames.len(), 49);
            for (f, frame) in frames.iter().enumerate() {
                let mut centers: Vec<(f64, f64)> = vec![];
                for circle in frame.children().filter(|c| c.has_tag_name("circle")) {
                    let coord = |k| circle.attribute(k).unwrap().parse::<f64>().unwrap();
                    let (x, y) = (coord("cx"), coord("cy"));
                    assert!(
                        (293.0..=487.).contains(&x) && (67.0..=262.).contains(&y),
                        "{mode}/{n}/{f}: outside at {x},{y}"
                    );
                    for (u, v) in &centers {
                        assert!(
                            (x - u).hypot(y - v) >= 28.,
                            "{mode}/{n}/{f}: {x},{y} near {u},{v}"
                        );
                    }
                    centers.push((x, y));
                }
                assert_eq!(centers.len(), 4 * n as usize);
            }
        }
    }
}

#[test]
fn enlarged_scales_show_the_estimated_digit_only_on_the_key() {
    let d = defs()
        .into_iter()
        .find(|d| d.id == "lab-apparatus")
        .unwrap();
    for (instrument, v, h) in [("Burette", 17.1, "168.00"), ("Cylinder", 22.4, "148.00")] {
        let mut p = start_params(&d);
        p.set_s("instrument", instrument);
        p.set_f("volume", v);
        let (student, key) = figures::answer_pair(&d, &p).unwrap();
        let answer = format!("{v:.1} mL");
        assert!(!student.contains(&answer) && key.contains(&answer));
        for svg in [student, key] {
            let doc = roxmltree::Document::parse(&svg).unwrap();
            assert!(
                doc.descendants().any(|n| n.has_tag_name("line")
                    && n.attribute("stroke-dasharray").is_some()
                    && n.attribute("y1") == Some(h)),
                "{instrument}"
            );
        }
    }
}
