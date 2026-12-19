//! Saved-figure goldens for the Venn diagram (shared with the app's share-link test through the `test-support` feature).
/// Saved Venn figures from before batch 3 (only the keys that existed then), loaded through the real load path.
pub fn old_specs() -> Vec<(String, crate::model::FigureSpec)> {
    use serde_json::json;
    let shades = ["None", "A", "B", "C", "A and B", "A or B", "A only", "B only", "Not A", "Not B", "Outside"];
    let counts2 = ["12, 9, 5, 4", "4 6 8, 3 5 7, 2, 1 9", "x, 2x+1, 5, 4", "1.5, 2.25, 0, 10", "", "a very very long value indeed, b, c, d", "7, , , 3"];
    let counts3 = ["8, 6, 5, 4, 3, 2, 1, 7", "1, 2, 3, 4, 5, 6, 7, 8", "a, b, c, d, e, f, g, h", "", "10, 0, 0, 2.5, 0, 0, 1, 3", "word, 2 4, x+1, 9, 8, 7, 6, 5", "3"];
    let names = [("Music", "Sport", "Art"), ("Even", "Prime", "Odd"), ("Mathematician", "Basketballers", "Choir members")];
    let labels = ["Large", "Medium", "Small"];
    let mut out = vec![];
    let mut i = 0usize;
    for sets in ["2", "3"] {
        for c in 0..7 {
            for (ni, nm) in names.iter().enumerate() {
                for answers in [true, false] {
                    for totals in [true, false] {
                        for lab in labels {
                            i += 1;
                            let counts = if sets == "2" { counts2[c] } else { counts3[c] };
                            let params = json!({
                                "sets": sets, "a_name": nm.0, "b_name": nm.1, "c_name": nm.2, "counts": counts,
                                "shade": shades[i % shades.len()], "totals": totals, "title": if i % 3 == 0 { "Class survey" } else { "" },
                                "style": if i % 4 == 1 { "Print" } else { "Colour" }, "label_size": lab, "show_answers": answers,
                            });
                            out.push((format!("{sets}-{c}-{ni}-{answers}-{totals}-{lab}-{i}"), spec(params)));
                        }
                    }
                }
            }
        }
        for sh in shades {
            for style in ["Colour", "Print"] {
                out.push((format!("{sets}-{sh}-{style}").replace(' ', "_"), spec(json!({"sets": sets, "shade": sh, "style": style, "counts": if sets == "2" { "12, 9, 5, 4" } else { "8, 6, 5, 4, 3, 2, 1, 7" }}))));
            }
        }
    }
    out
}

fn spec(params: serde_json::Value) -> crate::model::FigureSpec {
    let m = params.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    crate::model::FigureSpec { id: "venn-diagram".into(), params: m }
}

pub fn fnv64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn fixture() -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/venn_old_specs.txt") }

/// Every saved spec above renders byte for byte as it did at main bd2ea88 (the hashes were written by that build).
#[test]
fn old_specs_render_as_before() {
    let def = super::def();
    let now: Vec<(String, String)> = old_specs().into_iter().map(|(n, s)| (n, format!("{:016x}", fnv64(&def.svg(&crate::figures::spec::params_from_spec(&def, &s)))))).collect();
    if let Ok(dir) = crate::env_var("VERSHION_VENN_DUMP") {
        std::fs::create_dir_all(&dir).unwrap();
        for (n, s) in old_specs() {
            std::fs::write(format!("{dir}/{n}.svg"), def.svg(&crate::figures::spec::params_from_spec(&def, &s))).unwrap();
        }
    }
    if crate::env_var("VERSHION_VENN_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(fixture(), now.iter().map(|(n, h)| format!("{n} {h}\n")).collect::<String>()).unwrap();
        return;
    }
    let text = std::fs::read_to_string(fixture()).unwrap();
    let old: std::collections::BTreeMap<&str, &str> = text.lines().filter_map(|l| l.split_once(' ')).collect();
    let changed: Vec<&String> = now.iter().filter(|(n, h)| old.get(n.as_str()) != Some(&h.as_str())).map(|x| &x.0).collect();
    let unexpected: Vec<&&String> = changed.iter().filter(|n| !mended(n)).collect();
    let kept: Vec<&String> = now.iter().map(|x| &x.0).filter(|n| mended(n) && !changed.contains(n)).collect();
    println!("changed: {changed:?}");
    assert!(unexpected.is_empty(), "{} of {} old Venn specs render differently: {unexpected:?}", unexpected.len(), now.len());
    assert!(kept.is_empty(), "these were drawn over a line before and still are: {kept:?}");
    println!("{} old specs byte-identical, {} changed where the old drawing was broken", now.len() - changed.len(), changed.len());
}

/// The old specs whose drawing was broken and is now mended (each checked by eye, old against new): a region value
/// of 14 characters ran across the circles at Medium and Large (case 5 of two sets, "a very very lo"); with the long
/// names, the third set's name ran past the box at Large, and n(Choir member) = ran into its total (or its blank) at Medium and Large
/// (cases 2 and 5 of three sets are text, so no total is drawn with the answers).
pub fn mended(name: &str) -> bool {
    let f: Vec<&str> = name.split('-').collect();
    let [sets, counts, names, answers, totals, label, ..] = f[..] else { return false };
    let big = label == "Large" || label == "Medium";
    (sets == "2" && counts == "5" && answers == "true" && big)
        || (sets == "3" && names == "2" && (label == "Large" || (label == "Medium" && totals == "true" && (answers == "false" || !matches!(counts, "2" | "5")))))
}
