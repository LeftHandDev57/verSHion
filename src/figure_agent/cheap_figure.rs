//! The two cheap-import figure flags. Both read the separate source observation (model
//! evidence made before any candidate exists); with both flags off, or without an observation,
//! [`CheapContext::default`] leaves the figure agent and the judge exactly as they were.
//!
//! `CHEAPIMPORT_TYPE_IN_CODE=1`: the observation's `structure` (its literal description of what
//! the source is, e.g. "A Cartesian position-time graph ...") is matched against
//! [`KIND_GENERATORS`]. The first matching row names one to three generators, whose `get_figure`
//! schemas ride along in the agent's first turn so it can render at once. No match leaves the
//! agent to discover a generator as before; list_figures, get_figure and cannot stay available.
//!
//! `CHEAPIMPORT_LABEL_CHECK=1`: the observation's printed `labels` are compared in code with the
//! text the candidate SVG actually draws (see [`label_found`] for the normalization). A final
//! that lacks some gets one repair turn naming them instead of a judge call, and the judge is
//! told the text was checked so it can concentrate on geometry and data. It also settles the
//! caption rule, see [`CAPTION_RULE`].

use serde_json::Value as Json;

/// Extra source context for the cheap-import flags. The default is today's behaviour.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CheapContext {
    /// Generators whose schemas are handed over in the first turn (`CHEAPIMPORT_TYPE_IN_CODE`).
    pub preload: Vec<&'static str>,
    /// Printed labels to find in the candidate's text (`CHEAPIMPORT_LABEL_CHECK`); `None` = no check.
    pub labels: Option<Vec<String>>,
}

impl CheapContext {
    /// The context the flags select for one observation. `question_lines` are the question's own
    /// lines in [`crate::ai::plain`] form (see [`crate::ai::question_lines`]).
    pub fn new(facts: Option<&Json>, question_lines: &[String], type_in_code: bool, label_check: bool) -> Self {
        let Some(facts) = facts else { return Self::default() };
        Self {
            preload: if type_in_code { generators_for(facts) } else { Vec::new() },
            labels: label_check.then(|| checkable_labels(facts, question_lines)),
        }
    }
}

// ---------- CHEAPIMPORT_TYPE_IN_CODE ----------

/// What the observation calls the source, mapped to the generators made for it. Rows are tried in
/// order and the first row with a matching pattern wins, so a specific kind sits above a general
/// one (a mass spectrum is drawn as a bar chart; a motion graph sits on a grid). A pattern is
/// whole words; `a+b` needs every part somewhere in the description; a final plural `s` is allowed.
/// Geometry is left out on purpose: its own prompt rules and the geometry-diagram recovery
/// already steer that choice.
pub(crate) const KIND_GENERATORS: &[(&[&str], &[&str])] = &[
    // Motion graphs before anything that merely mentions a graph or a grid.
    (&["motion graph", "position+time+graph", "position+time+plot", "distance+time+graph", "displacement+time+graph", "velocity+time+graph", "velocity+time+plot", "speed+time+graph", "acceleration+time+graph"], &["motion-graphs"]),
    (&["motion map", "motion diagram", "dots+number line"], &["motion-map", "number-line"]),
    // Measuring instruments before the chemistry curves they are used for.
    (&["graduated cylinder", "buret", "burette", "meniscus"], &["volume-reading"]),
    (&["micropipette"], &["micropipette-reading"]),
    (&["syringe"], &["gas-syringe"]),
    (&["thermometer"], &["temperature-reading"]),
    (&["triple beam", "beam balance", "digital balance", "electronic balance"], &["mass-reading"]),
    (&["spring scale"], &["spring-scale"]),
    (&["caliper", "calliper", "micrometer"], &["length-reading"]),
    (&["ruler"], &["ruler-reading", "length-reading"]),
    (&["ph meter", "ph scale", "ph paper"], &["ph-reading"]),
    // Physics.
    (&["projectile", "trajectory"], &["projectile-motion"]),
    (&["free body", "force diagram"], &["free-body-diagram", "free-body"]),
    (&["inclined plane", "incline", "ramp"], &["inclined-plane", "free-body-diagram"]),
    (&["pulley"], &["pulley"]),
    (&["vector diagram", "vector arrow", "resultant"], &["vector-diagram"]),
    (&["energy bar"], &["energy-bar-chart"]),
    (&["logic gate", "logic circuit"], &["logic-circuit"]),
    (&["circuit"], &["circuit-diagram", "kirchhoff-loops"]),
    (&["standing wave"], &["standing-wave"]),
    (&["wave"], &["waves"]),
    (&["ray diagram", "lens", "refraction"], &["ray-diagram", "refraction"]),
    (&["electric field"], &["electric-field"]),
    (&["magnetic field"], &["magnetic-field"]),
    // Chemistry.
    (&["mass spectrum", "mass to charge", "m z"], &["mass-spectrum", "bar-chart"]),
    (&["bohr", "electron shell"], &["bohr-model"]),
    (&["lewis", "dot and cross"], &["lewis-structures", "dot-and-cross"]),
    (&["nuclide", "mass number+atomic number"], &["nuclide-notation"]),
    (&["orbital diagram"], &["orbital-diagram"]),
    (&["periodic table"], &["periodic-table"]),
    (&["particle diagram"], &["particle-diagram"]),
    (&["heating curve", "cooling curve"], &["heating-cooling-curve"]),
    (&["titration"], &["titration-curve", "buffer-curves"]),
    (&["reaction coordinate", "energy diagram", "energy profile"], &["reaction-energy-diagram"]),
    (&["phase diagram"], &["phase-diagram"]),
    (&["solubility curve"], &["solubility-curves"]),
    (&["half life", "decay curve"], &["half-life-graph"]),
    // Biology.
    (&["punnett"], &["punnett-square"]),
    (&["pedigree"], &["pedigree"]),
    (&["cladogram", "phylogenetic"], &["cladogram"]),
    (&["food web", "food chain"], &["food-web"]),
    (&["energy pyramid", "pyramid of"], &["energy-pyramid"]),
    (&["dna", "mrna", "trna", "codon"], &["dna-protein-synthesis"]),
    (&["cell cycle", "mitosis"], &["cell-cycle"]),
    (&["gel electrophoresis"], &["gel-electrophoresis"]),
    (&["predator"], &["predator-prey"]),
    (&["population growth", "growth curve"], &["population-growth"]),
    // Earth and space.
    (&["rock cycle", "water cycle"], &["earth-cycles", "flowchart"]),
    (&["rock layer", "strata", "road cut", "fault+layer", "cross section+rock"], &["strata"]),
    (&["soil texture", "ternary"], &["soil-texture"]),
    (&["topographic", "contour map"], &["topo-contours"]),
    (&["hertzsprung", "hr diagram"], &["hr-diagram"]),
    (&["climate graph", "climatogram", "climograph"], &["climate-graph"]),
    (&["moon phase"], &["moon-seasons"]),
    (&["plate boundary", "plate boundaries"], &["plate-boundaries"]),
    // Data displays.
    (&["box plot", "box and whisker"], &["box-plot"]),
    (&["histogram"], &["histogram"]),
    (&["bar chart", "bar graph"], &["bar-chart", "histogram"]),
    (&["pie chart", "circle graph"], &["pie-chart"]),
    (&["scatter plot", "scatterplot"], &["scatterplot"]),
    (&["dot plot"], &["dot-plot"]),
    (&["stem and leaf"], &["stem-and-leaf"]),
    (&["venn"], &["venn-diagram"]),
    (&["two way table"], &["two-way-table"]),
    (&["flowchart", "flow chart", "flow diagram"], &["flowchart"]),
    (&["number line"], &["number-line"]),
];

/// Lower-case words separated by single spaces, padded with a space at each end.
fn words(text: &str) -> String {
    let joined = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    format!(" {joined} ")
}

/// Whether the padded word string contains `pattern` (see [`KIND_GENERATORS`]).
fn pattern_matches(text: &str, pattern: &str) -> bool {
    pattern.split('+').all(|part| {
        let part = words(part);
        let part = part.trim();
        text.contains(&format!(" {part} ")) || text.contains(&format!(" {part}s "))
    })
}

/// The generators for the observation's description: the first matching row of
/// [`KIND_GENERATORS`], else none (the agent then chooses as it does today).
pub(crate) fn generators_for(facts: &Json) -> Vec<&'static str> {
    let Some(structure) = facts.get("structure").and_then(Json::as_str) else { return Vec::new() };
    let text = words(structure);
    KIND_GENERATORS.iter()
        .find(|(patterns, _)| patterns.iter().any(|p| pattern_matches(&text, p)))
        .map(|(_, ids)| ids.iter().copied().filter(|id| super::find(id).is_some()).take(3).collect())
        .unwrap_or_default()
}

/// The first-turn addition that hands over the chosen generators' schemas, each exactly as
/// `get_figure` would return it in this context.
pub(crate) fn preload_text(ids: &[&str], has_reference: bool) -> String {
    let schemas = ids.iter().filter_map(|id| super::tool_get_context(&serde_json::json!({"id": id}), has_reference).ok()).collect::<Vec<_>>().join("\n");
    format!("\n\nGenerators chosen in code from the separate source reading's description of what this figure is: {}. Their get_figure schemas follow exactly as get_figure returns them, so they count as inspected: render one directly, without calling list_figures or get_figure for it. Use one of these, the first one that can faithfully reproduce the source, unless none can. Only then call list_figures or get_figure for another generator, or decline as the protocol describes.\n\n{schemas}", ids.join(", "))
}

// ---------- CHEAPIMPORT_LABEL_CHECK ----------

/// The caption rule, applied only with `CHEAPIMPORT_LABEL_CHECK=1`. A caption or instruction line
/// printed in the crop that is also a line of the question stem is question text: it stays with
/// the question and is left out of the figure. So the maker is told to omit it, the code text
/// check does not require it, the judge does not count its absence as a mismatch, and
/// `crate::ai::copied_question_text` keeps rejecting a figure title that repeats a question line.
/// Before, the maker was told to keep task captions inside the crop and the judge required every
/// printed label, while the copy check rejected such a title: a figure could not pass all three.
/// Omitting is the side the application can verify without trusting a model reading of the crop.
pub(crate) const CAPTION_RULE: &str = "A caption or instruction line inside the crop that repeats a line of the question context is question text: it stays with the question, so leave it out of the figure. Draw every other printed label as usual.";
const JUDGE_CAPTION_RULE: &str = "A caption or instruction line printed in Image 2 that repeats a line of the question context in this request is question text, kept with the question rather than the figure: its absence from Image 1 is not a mismatch.";

/// Most words a recorded label may have and still be taken as literal printed text rather than a
/// description of it ("y tick labels 0, 10, 20, ...", "circled A in the upper-left corner").
const LABEL_MAX_TOKENS: usize = 6;

/// The label with one trailing parenthetical removed ("78.99% (above bar at 24)" -> "78.99%"),
/// when there is one; observers sometimes annotate a literal label that way.
fn without_trailing_note(label: &str) -> Option<&str> {
    let t = label.trim_end();
    if !t.ends_with(')') { return None; }
    let open = t.rfind('(')?;
    let core = t[..open].trim_end();
    (!core.is_empty()).then_some(core)
}

/// The recorded labels that read as literal printed text: not an uncertain reading (`?`), not a
/// described list (`:` or more than [`LABEL_MAX_TOKENS`] words), and not a line of the question
/// (see [`CAPTION_RULE`]). Duplicates are dropped.
pub(crate) fn checkable_labels(facts: &Json, question_lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for label in facts.get("labels").and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_str) {
        let label = label.trim();
        if label.is_empty() || label.contains('?') || label.contains(':') { continue; }
        let shortest = without_trailing_note(label).unwrap_or(label);
        let n = tokens(shortest).len();
        if n == 0 || n > LABEL_MAX_TOKENS { continue; }
        if question_lines.contains(&crate::ai::plain(label)) { continue; }
        if !out.iter().any(|l| l == label) { out.push(label.to_string()); }
    }
    out
}

/// Plain characters for the look-alikes a printed label and a rendered one may differ by:
/// superscript and subscript digits and signs, and the Unicode minus and dashes.
fn fold(c: char) -> char {
    const SUP: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    if let Some(d) = SUP.iter().position(|&s| s == c) { return char::from(b'0' + d as u8); }
    if ('₀'..='₉').contains(&c) { return char::from(b'0' + (c as u32 - '₀' as u32) as u8); }
    match c {
        '⁺' | '₊' => '+',
        '⁻' | '₋' | '\u{2212}' | '\u{2013}' | '\u{2014}' | '\u{2010}' | '\u{2011}' => '-',
        _ => c,
    }
}

/// A decimal literal in canonical form: no leading zeros before the integer digit, no trailing
/// zeros after the point. Two literals are then equal exactly when their values are equal
/// ("10.00" = "10", "0.50" = ".5"). Anything else is returned unchanged.
fn canonical_number(token: &str) -> String {
    let (sign, digits) = token.strip_prefix('-').map_or(("", token), |rest| ("-", rest));
    let valid = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit() || c == '.') && digits.matches('.').count() <= 1 && digits != ".";
    if !valid { return token.to_string(); }
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    let int = int.trim_start_matches('0');
    let frac = frac.trim_end_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    if frac.is_empty() { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") }
}

/// Comparable tokens of printed text, in order. Case, spacing, brackets, slashes and other
/// punctuation are ignored; letters and digits form words; `%`, `°` and `+` stay as tokens; a
/// minus sign stays only directly before a digit (where it changes a value); a decimal point
/// stays inside a number; a thousands comma ("1,000") is dropped; numbers are compared by value
/// ([`canonical_number`]).
pub(crate) fn tokens(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().map(fold).flat_map(char::to_lowercase).collect();
    let digit = |i: usize| chars.get(i).is_some_and(|c| c.is_ascii_digit());
    let mut out = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut Vec<String>| if !word.is_empty() { out.push(canonical_number(word)); word.clear(); };
    for i in 0..chars.len() {
        let c = chars[i];
        let thousands = c == ',' && i > 0 && digit(i - 1) && (1..=3).all(|k| digit(i + k)) && !digit(i + 4);
        if thousands { continue; }
        if c.is_alphanumeric() || (c == '.' && digit(i + 1) && (word.is_empty() || word.chars().all(|w| w.is_ascii_digit() || w == '-'))) {
            word.push(c);
        } else if c == '-' && digit(i + 1) && word.is_empty() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            if matches!(c, '%' | '°' | '+') { out.push(c.to_string()); }
        }
    }
    flush(&mut word, &mut out);
    out
}

/// The text of every `<text>` element of an SVG, in document order, with nested `<tspan>` text
/// joined and XML entities decoded. `<title>`, `<desc>` and attributes are not drawn text.
pub(crate) fn svg_texts(svg: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(i) = rest.find("<text") {
        let after = &rest[i + 5..];
        // `<textPath` and the like are other elements.
        if !after.starts_with(|c: char| c == '>' || c.is_whitespace()) { rest = after; continue; }
        let Some(open_end) = after.find('>') else { break };
        let body = &after[open_end + 1..];
        let Some(close) = body.find("</text>") else { break };
        let mut text = String::new();
        let mut in_tag = false;
        for c in body[..close].chars() {
            match c { '<' => in_tag = true, '>' => in_tag = false, _ if !in_tag => text.push(c), _ => {} }
        }
        out.push(text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&"));
        rest = &body[close + 7..];
    }
    out
}

/// Whether `needle` occurs as a contiguous run of tokens in `hay`.
fn contains_run(hay: &[String], needle: &[String]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// Whether a recorded label is drawn: its tokens ([`tokens`]), or those of the label without a
/// trailing note in brackets, appear as one contiguous run in the figure's text. The figure's
/// text elements are read in order as one stream, so a label set on two lines still counts.
pub(crate) fn label_found(label: &str, figure_text: &[String]) -> bool {
    let hay: Vec<String> = figure_text.iter().flat_map(|t| tokens(t)).collect();
    contains_run(&hay, &tokens(label)) || without_trailing_note(label).is_some_and(|core| contains_run(&hay, &tokens(core)))
}

/// The labels in `required` that the figure's text does not show.
pub(crate) fn missing_labels(required: &[String], figure_text: &[String]) -> Vec<String> {
    required.iter().filter(|l| !label_found(l, figure_text)).cloned().collect()
}

/// The repair turn for a final whose text lacks recorded labels.
pub(crate) fn label_feedback(missing: &[String], turns_left: usize) -> String {
    let list = missing.iter().map(|l| format!("{l:?}")).collect::<Vec<_>>().join(", ");
    format!("Code check of printed text, before review: the separate source reading recorded these printed labels and your figure's own text does not contain them: {list}. Spacing, letter case and trailing zeros were already ignored. Add each one where the source prints it, exactly as printed, render to check it, then finish; switch to a generator that can print it if this one cannot. If the source does not actually print one of them in the figure, send the same final again. ({turns_left} turns left)")
}

/// The judge-request addition with the flag on: the caption rule, and, when the code check ran
/// on at least one label, that the printed text was checked and what it could not find.
pub(crate) fn judge_note(required: &[String], missing: &[String]) -> String {
    let mut note = format!("\n{JUDGE_CAPTION_RULE}");
    if required.is_empty() { return note; }
    note.push_str(&format!(" Printed text was already checked in code: the {} printed labels a separate source reading recorded were compared with Image 1's own text, ignoring spacing, letter case and trailing zeros (10% equals 10.00%).", required.len()));
    if missing.is_empty() {
        note.push_str(" All were found.");
    } else {
        note.push_str(&format!(" Not found: {}. Treat those as missing unless Image 1 visibly shows them.", missing.iter().map(|l| format!("{l:?}")).collect::<Vec<_>>().join(", ")));
    }
    note.push_str(" Do not reject for the spelling, case, spacing or number formatting of printed text. Focus on geometry and shape, positions, plotted data and scales, arrows and connections, and on a label placed on the wrong part.");
    note
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facts(structure: &str) -> Json { json!({"structure": structure, "labels": []}) }

    #[test]
    fn every_mapped_generator_is_registered_and_rows_stay_short() {
        for (patterns, ids) in KIND_GENERATORS {
            assert!(!patterns.is_empty() && (1..=3).contains(&ids.len()), "{patterns:?}");
            for id in *ids { assert!(super::super::find(id).is_some(), "{id} is not a registered generator"); }
        }
    }

    #[test]
    fn the_observation_description_picks_its_generators_by_the_first_matching_row() {
        let cases: &[(&str, &[&str])] = &[
            ("Cartesian position-versus-time graph with a light-gray grid and dark axes.", &["motion-graphs"]),
            ("A Cartesian position-time graph on a coordinate grid.", &["motion-graphs"]),
            ("Cartesian line graph with light gray gridlines at each labeled integer on the time axis and at the labeled position values.", &["motion-graphs"]),
            ("A horizontal number-line style diagram with six solid dots above the axis.", &["motion-map", "number-line"]),
            ("A Bohr-style atom diagram with a light-gray filled nucleus.", &["bohr-model"]),
            ("Cartesian bar chart titled 'Magnesium'; x-axis Mass-to-charge ratio (m/z).", &["mass-spectrum", "bar-chart"]),
            ("A flow diagram titled 'The Rock Cycle' with six grey boxes.", &["earth-cycles", "flowchart"]),
            ("A titled cross-section diagram: four curved Rock Layers arch upward.", &["strata"]),
            ("Two straight dark navy vector arrows drawn over a light gray grid.", &["vector-diagram"]),
            ("A text-only chemical symbol notation: superscript mass number, subscript atomic number.", &["nuclide-notation"]),
            ("A graduated cylinder with the meniscus between two lines.", &["volume-reading"]),
            ("A histogram of heights.", &["histogram"]),
        ];
        for (structure, want) in cases { assert_eq!(generators_for(&facts(structure)), *want, "{structure}"); }
        // No confident match, or no description, keeps today's discovery.
        for structure in ["A triangle with vertices A, B and C.", "Faint structural strokes.", "Default layout of a microwave oven."] {
            assert!(generators_for(&facts(structure)).is_empty(), "{structure}");
        }
        assert!(generators_for(&json!({"labels": []})).is_empty());
        // Whole words only: "default" is not "fault", "waveform" is not "wave".
        assert!(!pattern_matches(&words("default layer"), "fault+layer"));
        assert!(pattern_matches(&words("a fault cuts the layers"), "fault+layer"));
    }

    #[test]
    fn the_context_is_empty_unless_a_flag_is_on_and_an_observation_exists() {
        let f = json!({"structure": "A position-time graph.", "labels": ["Position (m)"]});
        assert_eq!(CheapContext::new(Some(&f), &[], false, false), CheapContext::default());
        assert_eq!(CheapContext::new(None, &[], true, true), CheapContext::default());
        assert_eq!(CheapContext::new(Some(&f), &[], true, false), CheapContext { preload: vec!["motion-graphs"], labels: None });
        assert_eq!(CheapContext::new(Some(&f), &[], false, true), CheapContext { preload: vec![], labels: Some(vec!["Position (m)".into()]) });
    }

    #[test]
    fn the_preload_carries_each_schema_exactly_as_get_figure_returns_it() {
        let text = preload_text(&["motion-graphs", "coordinate-grid"], true);
        for id in ["motion-graphs", "coordinate-grid"] {
            assert!(text.contains(&super::super::tool_get_context(&json!({"id": id}), true).unwrap()), "{id}");
        }
        assert!(text.contains("motion-graphs, coordinate-grid") && text.contains("list_figures"));
    }

    #[test]
    fn printed_text_compares_by_value_and_words_not_by_formatting() {
        let svg = r#"<svg><title>Bar Chart</title><desc>Magnesium isotopes</desc><text x="1">Magnesium</text><text>10%</text><text>Metamorphic</text><text>rock</text><text font-size="9">8 p<tspan dy="-4">+</tspan></text><text>A &amp; B</text><textPath>hidden</textPath><text>Abundance (%)</text><text>−5</text><text>1000</text></svg>"#;
        let texts = svg_texts(svg);
        assert_eq!(texts, ["Magnesium", "10%", "Metamorphic", "rock", "8 p+", "A & B", "Abundance (%)", "−5", "1000"]);
        for found in ["10.00%", "magnesium", "Metamorphic rock", "8 p⁺", "10% (above bar at 25)", "Abundance (%)", "-5", "1,000", "A"] {
            assert!(label_found(found, &texts), "{found}");
        }
        for missing in ["11.01%", "Igneous rock", "5", "Rock cycle", "B Shale", "10.01%"] {
            assert!(!label_found(missing, &texts), "{missing}");
        }
        // A one-letter label is a whole token, never part of a word; title and desc are not drawn text.
        assert!(!label_found("M", &texts) && !label_found("Bar Chart", &texts) && !label_found("isotopes", &texts));
        assert_eq!(tokens("x (m) = 0.50 m/s"), ["x", "m", "0.5", "m", "s"]);
        assert_eq!(tokens("Mass-to-charge ratio"), ["mass", "to", "charge", "ratio"]);
        assert_eq!(canonical_number("007.100"), "7.1");
        assert_eq!(canonical_number(".5"), "0.5");
        assert_eq!(canonical_number("-0.0"), "-0");
    }

    #[test]
    fn only_literal_labels_are_checked_and_question_lines_are_never_required() {
        let f = json!({"labels": ["Magnesium", "y tick labels 0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100", "Row 1: H, He", "10.?0% (partly obscured)", "78.99% (above bar at 24)", "circled A in block upper-left corner", "(a) Label each box.", "Magnesium", "", "Dyke (igneous intrusion)"]});
        let question = vec![crate::ai::plain("(a) Label each box.")];
        assert_eq!(checkable_labels(&f, &question), ["Magnesium", "78.99% (above bar at 24)", "Dyke (igneous intrusion)"]);
        assert!(checkable_labels(&f, &[]).iter().any(|l| l.starts_with("(a) Label")), "without the question line it is an ordinary label");
        let texts = vec!["78.99%".to_string(), "Dyke (igneous intrusion)".into()];
        assert_eq!(missing_labels(&checkable_labels(&f, &question), &texts), ["Magnesium"]);
    }

    #[test]
    fn the_feedback_and_judge_note_name_what_is_missing() {
        let feedback = label_feedback(&["Magnesium".into()], 3);
        assert!(feedback.contains("\"Magnesium\"") && feedback.contains("(3 turns left)") && feedback.contains("same final again"));
        let none = judge_note(&[], &[]);
        assert!(none.contains("question text") && !none.contains("checked in code"), "with nothing checked the judge still reads text");
        let all = judge_note(&["A".into(), "B".into()], &[]);
        assert!(all.contains("the 2 printed labels") && all.contains("All were found") && all.contains("Focus on geometry"));
        assert!(judge_note(&["A".into()], &["A".into()]).contains("Not found: \"A\""));
    }
}
