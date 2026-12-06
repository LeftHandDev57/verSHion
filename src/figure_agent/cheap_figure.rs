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
//! `CHEAPIMPORT_LABEL_CHECK=1`: the observation's printed `labels` are looked up in code, literally,
//! in the text the candidate SVG actually draws (see [`label_found`] for the only normalization).
//! A final that lacks some gets one repair turn naming them before a judge call, and the judge is
//! told what the lookup found and did not find; it still compares printed text itself. It also
//! settles the caption rule, see [`CAPTION_RULE`].

use serde_json::Value as Json;

/// Extra source context for the cheap-import flags. The default is today's behaviour.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CheapContext {
    /// Generators whose schemas are handed over in the first turn (`CHEAPIMPORT_TYPE_IN_CODE`).
    pub preload: Vec<&'static str>,
    /// Printed labels to find in the candidate's text (`CHEAPIMPORT_LABEL_CHECK`); `None` = no check.
    pub labels: Option<Vec<String>>,
    /// `CHEAPIMPORT_STRICT_TOOLS`: refuse out-of-range, unknown or already-rejected specs and
    /// describe each render (see `super::strict_tools`).
    pub strict_tools: bool,
    /// `CHEAPIMPORT_FIELD_DOCS`: parameter rules and an example in every schema the agent sees
    /// (see `super::field_docs`).
    pub field_docs: bool,
    /// Specs the reviewer rejected in earlier attempts at this figure, with its problems. The
    /// retry loop fills it, and only with `strict_tools` on.
    pub rejected: Vec<(crate::model::FigureSpec, Vec<String>)>,
    /// `CHEAPIMPORT_PREFILL`: the observation's structured reading, mapped to starting specs
    /// (see `super::prefill`); `None` = off or nothing usable was read.
    pub prefill: Option<super::prefill::SourcePrefill>,
    /// `CHEAPIMPORT_GEO_FRIENDLY`: forgiving geometry-diagram input and all-at-once errors (see
    /// `crate::figures::geometry_diagram::friendly`).
    pub geo_friendly: bool,
    /// `CHEAPIMPORT_CLIP_CHECK`: check every render for ink cut off at the canvas edge, refit or
    /// repair it, and never accept a cut final (see `super::clip_check`).
    pub clip_check: bool,
    /// "Make editable with AI" (`AiCfg::catalog_only`): a catalog generator or nothing; the
    /// freeform geometry-diagram is offered as a fallback only for a real geometry figure.
    pub catalog_only: bool,
}

impl CheapContext {
    /// The context the flags select for one observation. `question_lines` are the question's own
    /// lines in [`crate::ai::plain`] form (see [`crate::ai::question_lines`]).
    pub fn new(facts: Option<&Json>, question_lines: &[String], type_in_code: bool, label_check: bool) -> Self {
        let Some(facts) = facts else { return Self::default() };
        Self {
            preload: if type_in_code { generators_for(facts) } else { Vec::new() },
            labels: label_check.then(|| checkable_labels(facts, question_lines)),
            ..Self::default()
        }
    }

    /// The same context with the two tool flags set (they do not need a source observation).
    pub fn with_tool_flags(self, strict_tools: bool, field_docs: bool) -> Self {
        Self { strict_tools, field_docs, ..self }
    }

    /// The same context with `CHEAPIMPORT_PREFILL` (`prefill`: the observation's structured
    /// block, read only when the flag is on) and `CHEAPIMPORT_GEO_FRIENDLY` set.
    pub fn with_input_flags(self, facts: Option<&Json>, prefill: bool, geo_friendly: bool) -> Self {
        let prefill = if prefill { facts.and_then(|f| f.get("prefill")).and_then(super::prefill::SourcePrefill::read) } else { None };
        Self { prefill, geo_friendly, ..self }
    }

    /// The same context with `CHEAPIMPORT_CLIP_CHECK` set.
    pub fn with_clip_check(self, clip_check: bool) -> Self {
        Self { clip_check, ..self }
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
    (&["mass spectrum"], &["mass-spectrum", "bar-chart"]),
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
    (&["strata", "stratigraphy", "fault+layer", "cross section+rock"], &["strata"]),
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
pub(crate) fn preload_text(ids: &[&str], has_reference: bool, field_docs: bool) -> String {
    let schemas = ids.iter().filter_map(|id| super::tool_get_docs(&serde_json::json!({"id": id}), has_reference, field_docs).ok()).collect::<Vec<_>>().join("\n");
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
const LABEL_MAX_WORDS: usize = 6;

/// The recorded labels that read as literal printed text: not an uncertain reading (`?`), not a
/// described list (`:` or more than [`LABEL_MAX_WORDS`] words), and not a line of the question
/// (see [`CAPTION_RULE`]). Duplicates are dropped.
pub(crate) fn checkable_labels(facts: &Json, question_lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for label in facts.get("labels").and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_str) {
        let label = label.trim();
        if label.is_empty() || label.contains('?') || label.contains(':') { continue; }
        if label.split_whitespace().count() > LABEL_MAX_WORDS { continue; }
        if question_lines.contains(&crate::ai::plain(label)) { continue; }
        if !out.iter().any(|l| l == label) { out.push(label.to_string()); }
    }
    out
}

/// The only normalization of printed text: each whitespace run becomes one space, the ends are
/// trimmed, and the Unicode minus sign (U+2212) is read as the hyphen-minus. Letter case,
/// superscripts and subscripts, and the printed form of a number ("10.00%" is not "10%") are kept.
pub(crate) fn normalize(text: &str) -> String {
    text.replace('\u{2212}', "-").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text of every `<text>` element of an SVG, in document order, with nested `<tspan>` text
/// joined and XML entities decoded. `<title>`, `<desc>` and attributes are not drawn text. A
/// raised or lowered `<tspan>` reads as its plain characters (a drawn superscript `+` is `+`).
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

/// Whether the match of `needle` at byte `at` of `hay` stands alone: no letter or digit touches
/// either end; a number is not the start or end of a longer one ("10" is not in "10.00" or
/// "1,000"); and a leading digit has no minus sign before it ("5" is not in "-5").
fn stands_alone(hay: &str, at: usize, needle: &str) -> bool {
    let before: Vec<char> = hay[..at].chars().rev().take(2).collect();
    let after: Vec<char> = hay[at + needle.len()..].chars().take(2).collect();
    let alnum = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let digit = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_digit());
    let sep = |c: Option<&char>| c.is_some_and(|c| *c == '.' || *c == ',');
    let first_digit = needle.chars().next().is_some_and(|c| c.is_ascii_digit());
    let last_digit = needle.chars().last().is_some_and(|c| c.is_ascii_digit());
    if alnum(before.first()) || alnum(after.first()) { return false; }
    if first_digit && ((sep(before.first()) && digit(before.get(1))) || before.first() == Some(&'-')) { return false; }
    if last_digit && sep(after.first()) && digit(after.get(1)) { return false; }
    true
}

/// Whether a recorded label is drawn: after [`normalize`] it occurs, exactly and standing alone
/// ([`stands_alone`]), in the figure's text elements read in order and joined by one space, so a
/// label set on two lines still counts. A label of one or two characters without a space must be
/// a whole text element on its own, so a variable "s" is not found inside a unit "(s)".
pub(crate) fn label_found(label: &str, figure_text: &[String]) -> bool {
    let needle = normalize(label);
    if needle.is_empty() { return true; }
    let texts: Vec<String> = figure_text.iter().map(|t| normalize(t)).filter(|t| !t.is_empty()).collect();
    if needle.chars().count() <= 2 && !needle.contains(' ') { return texts.contains(&needle); }
    let hay = texts.join(" ");
    hay.match_indices(needle.as_str()).any(|(at, _)| stands_alone(&hay, at, &needle))
}

/// The labels in `required` that the figure's text does not show.
pub(crate) fn missing_labels(required: &[String], figure_text: &[String]) -> Vec<String> {
    required.iter().filter(|l| !label_found(l, figure_text)).cloned().collect()
}

/// What the code lookup compares, as stated to the maker and the judge.
const LOOKUP_RULE: &str = "case-sensitive and literal: each run of whitespace is read as one space, the ends are trimmed and the Unicode minus sign is read as a hyphen-minus; letter case, superscripts and subscripts (a raised tspan is read as its plain characters), and the printed form of every number count. A label is found when it occurs in Image 1's text elements read in order and joined by one space, not as part of a longer word or number and not after a minus sign; a label of one or two characters must be a whole text element";

fn quoted(labels: &[String]) -> String {
    labels.iter().map(|l| format!("{l:?}")).collect::<Vec<_>>().join(", ")
}

/// The repair turn for a final whose text lacks recorded labels.
pub(crate) fn label_feedback(missing: &[String], turns_left: usize) -> String {
    format!("Code check of printed text, before review: the separate source reading recorded these printed labels and your figure's own text does not contain them: {}. The lookup is {LOOKUP_RULE}. Add each one where the source prints it, exactly as printed, render to check it, then finish; switch to a generator that can print it if this one cannot. If the source does not actually print one of them in the figure, send the same final again. ({turns_left} turns left)", quoted(missing))
}

/// The judge-request addition with the flag on: the caption rule, and, when the code lookup ran on
/// at least one label, exactly what it compared and what it found and did not find.
pub(crate) fn judge_note(required: &[String], missing: &[String]) -> String {
    let mut note = format!("\n{JUDGE_CAPTION_RULE}");
    if required.is_empty() { return note; }
    let found: Vec<String> = required.iter().filter(|l| !missing.contains(l)).cloned().collect();
    note.push_str(&format!(" A code lookup compared the {} printed labels a separate source reading recorded with the text elements of Image 1; the lookup is {LOOKUP_RULE}.", required.len()));
    if !found.is_empty() { note.push_str(&format!(" Found: {}.", quoted(&found))); }
    if !missing.is_empty() { note.push_str(&format!(" Not found: {}.", quoted(missing))); }
    note.push_str(" This lookup does not replace your own comparison of the printed text in Image 2 with Image 1: any printed-text difference you see is still a mismatch.");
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
        // Generic descriptions of each kind, not copied from any worksheet.
        let cases: &[(&str, &[&str])] = &[
            ("A velocity-time graph with three straight segments.", &["motion-graphs"]),
            ("Position versus time graph of a cart drawn on a square grid.", &["motion-graphs"]),
            ("Five dots along a number line, one per second.", &["motion-map", "number-line"]),
            ("A Bohr model of an atom with two electron shells.", &["bohr-model"]),
            ("The mass spectrum of an element with four peaks.", &["mass-spectrum", "bar-chart"]),
            ("A water cycle diagram with labelled arrows.", &["earth-cycles", "flowchart"]),
            ("A cross section of tilted rock with an intrusion.", &["strata"]),
            ("A fault offsets three horizontal layers.", &["strata"]),
            ("Two vector arrows drawn head to tail with their resultant.", &["vector-diagram"]),
            ("A buret with the meniscus between two graduations.", &["volume-reading"]),
            ("A bar graph of four categories.", &["bar-chart", "histogram"]),
            ("A histogram of class marks.", &["histogram"]),
        ];
        for (structure, want) in cases { assert_eq!(generators_for(&facts(structure)), *want, "{structure}"); }
        // No confident match, or no description, keeps today's discovery.
        for structure in ["A triangle with vertices P, Q and R.", "Faint structural strokes.", "Default layout of a kitchen."] {
            assert!(generators_for(&facts(structure)).is_empty(), "{structure}");
        }
        assert!(generators_for(&json!({"labels": []})).is_empty());
        // Whole words only: "default" is not "fault", "waveform" is not "wave".
        assert!(!pattern_matches(&words("default layer"), "fault+layer"));
        assert!(!pattern_matches(&words("a waveform"), "wave"));
        assert!(pattern_matches(&words("a fault cuts the layers"), "fault+layer"));
    }

    #[test]
    fn the_context_is_empty_unless_a_flag_is_on_and_an_observation_exists() {
        let f = json!({"structure": "A velocity-time graph.", "labels": ["Velocity (m/s)"]});
        assert_eq!(CheapContext::new(Some(&f), &[], false, false), CheapContext::default());
        assert_eq!(CheapContext::new(None, &[], true, true), CheapContext::default());
        assert_eq!(CheapContext::new(Some(&f), &[], true, false), CheapContext { preload: vec!["motion-graphs"], labels: None, ..CheapContext::default() });
        assert_eq!(CheapContext::new(Some(&f), &[], false, true), CheapContext { preload: vec![], labels: Some(vec!["Velocity (m/s)".into()]), ..CheapContext::default() });
    }

    #[test]
    fn the_preload_carries_each_schema_exactly_as_get_figure_returns_it() {
        let text = preload_text(&["motion-graphs", "coordinate-grid"], true, false);
        for id in ["motion-graphs", "coordinate-grid"] {
            assert!(text.contains(&super::super::tool_get_context(&json!({"id": id}), true).unwrap()), "{id}");
        }
        assert!(text.contains("motion-graphs, coordinate-grid") && text.contains("list_figures"));
    }

    #[test]
    fn printed_text_is_compared_literally_except_for_whitespace_and_the_minus_sign() {
        let svg = r#"<svg><title>Bar Chart</title><desc>Lake samples</desc><text x="1">Sample   Mass</text><text>10%</text><text>Upper</text><text>layer</text><text font-size="9">2 e<tspan dy="-4">-</tspan></text><text>P &amp; Q</text><textPath>hidden</textPath><text>Depth (km)</text><text>−5</text><text>1,000</text><text>Y</text><text>2.50 m</text></svg>"#;
        let texts = svg_texts(svg);
        assert_eq!(texts, ["Sample   Mass", "10%", "Upper", "layer", "2 e-", "P & Q", "Depth (km)", "−5", "1,000", "Y", "2.50 m"]);
        // Whitespace runs collapse, a label may span two text elements, U+2212 is a hyphen-minus.
        for found in ["Sample Mass", "10%", "Upper layer", "2 e-", "P & Q", "Depth (km)", "-5", "−5", "1,000", "Y", "2.50 m"] {
            assert!(label_found(found, &texts), "{found}");
        }
        // Case, number format, superscripts and every other character count.
        for missing in ["sample mass", "10.00%", "10", "2 e⁻", "2.5 m", "1000", "5", "y", "upper layer", "Depth(km)", "Bar Chart", "Lake samples", "k", "km", "0%"] {
            assert!(!label_found(missing, &texts), "{missing}");
        }
        assert_eq!(normalize("  a\t\n b  −1 "), "a b -1");
        assert!(!label_found("10", &["10.00".to_string()]) && !label_found("1", &["1,000".to_string()]) && !label_found("5", &["-5".to_string()]));
        assert!(!label_found("100", &["100.5".to_string()]) && !label_found("100", &["-100".to_string()]));
        assert!(label_found("100", &["100 kg".to_string()]) && label_found("2.0", &["x = 2.0.".to_string()]));
        // A label of one or two characters must be a whole text element.
        assert!(label_found("10", &["10".to_string()]) && !label_found("10", &["10 kg".to_string()]));
    }

    #[test]
    fn only_literal_labels_are_checked_and_question_lines_are_never_required() {
        let f = json!({"labels": ["Gravel", "x tick labels 0, 2, 4, 6, 8, 10, 12, 14", "Row 2: P, Q", "3.?5 kg (smudged)", "Sand (coarse)", "circled B beside the second step of the stair", "(b) Name each stage.", "Gravel", "", "Clay"]});
        let question = vec![crate::ai::plain("(b) Name each stage.")];
        assert_eq!(checkable_labels(&f, &question), ["Gravel", "Sand (coarse)", "Clay"]);
        assert!(checkable_labels(&f, &[]).iter().any(|l| l.starts_with("(b) Name")), "without the question line it is an ordinary label");
        // A bracketed note is part of the label: "Sand" alone does not satisfy "Sand (coarse)".
        let texts = vec!["Sand".to_string(), "Clay".into()];
        assert_eq!(missing_labels(&checkable_labels(&f, &question), &texts), ["Gravel", "Sand (coarse)"]);
    }

    #[test]
    fn the_feedback_and_judge_note_state_the_lookup_and_its_result_only() {
        let feedback = label_feedback(&["Gravel".into()], 3);
        assert!(feedback.contains("\"Gravel\"") && feedback.contains("(3 turns left)") && feedback.contains("same final again") && feedback.contains(LOOKUP_RULE));
        assert!(!feedback.contains("ignored"));
        let none = judge_note(&[], &[]);
        assert_eq!(none, format!("\n{JUDGE_CAPTION_RULE}"), "with nothing looked up the judge hears only the caption rule");
        let all = judge_note(&["A".into(), "B".into()], &[]);
        assert!(all.contains("the 2 printed labels") && all.contains("Found: \"A\", \"B\".") && !all.contains("Not found") && all.contains("still a mismatch") && all.contains(LOOKUP_RULE));
        let some = judge_note(&["A".into(), "B".into()], &["B".into()]);
        assert!(some.contains("Found: \"A\".") && some.contains("Not found: \"B\"."));
        for lenient in ["equals", "Do not reject", "Focus on", "Treat those", "ignoring"] { assert!(!some.contains(lenient), "{lenient}"); }
    }
}
