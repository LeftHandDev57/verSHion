//! A cladogram from a typed tree: Newick-shaped text such as `(((Human, Chimp), Gorilla), Orangutan)`, drawn as a
//! rectangular, slanted or diagonal tree with the leaves in the order they were typed. Drawn with `svg::Doc` only.
use super::*;

pub const ID: &str = "cladogram";

const INK: &str = "#111111";
const BRANCH: &str = "#333333";
const LEAF: &str = "#1f5fbf";
const ERR: &str = "#c0392b";
const LEAF_GAP: f64 = 26.0;
const STEP_X: f64 = 92.0;
/// What the page says under a tree it could not read.
const NO_TREE: &str = "Nothing is drawn until the brackets balance.";
/// The shared text cap (`Params::normalize` cuts a `Kind::Text` value to 500 characters). A tree longer than this is
/// cut mid-name before it reaches the parser, so the figure cannot blame the brackets — it has to say the tree is too
/// long. (round 6 minor)
const MAX_TREE_CHARS: usize = 500;
// A flat tree of single-character names uses one more character than twice its taxon count.
const MAX_TAXA: i64 = ((MAX_TREE_CHARS - 2) / 2) as i64;
const TOO_LONG: &str = "The box holds at most 500 characters. Shorten the tree, or split it into smaller ones.";

pub fn defs() -> Vec<FigureDef> {
    vec![FigureDef {
        id: ID,
        subject: Subject::Biology,
        title: "Cladogram",
        blurb: "A tree from typed text: type ((A, B), C) and get the cladogram, rectangular or slanted, with the leaves in the order you typed them.",
        params,
        render,
    }]
}

fn params() -> Vec<ParamDef> {
    vec![
        ParamDef::text("tree", "Tree", "(((Human, Chimp), Gorilla), Orangutan)")
            .hint("Nested brackets, comma separated: ((A, B), C). A name after a bracket labels that ancestor."),
        ParamDef::text("root_trait", "Root trait", "")
            .hint("Label the stem before the first split."),
        ParamDef::bool("clade_traits", "Mark clade traits on branches", false)
            .hint("Write a trait after the closing bracket of the clade that shares it."),
        ParamDef::choice("taxon_labels", "Taxon names", &["Names", "Blank lines"], "Names"),
        ParamDef::int("blank_taxon", "Leave one name blank", 0, MAX_TAXA, 0),
        ParamDef::choice("trait_marks", "Trait marks", &["Names", "Blank lines", "Ticks only", "Off"], "Names"),
        ParamDef::choice("shape", "Shape", &["rectangular", "slanted", "diagonal"], "rectangular"),
        ParamDef::bool("number_nodes", "Number branching points", false),
        ParamDef::text("chart_title", "Title text", ""),
        ParamDef::bool("answer_key", "Print answer key", false)
            .hint("List the answers for the writing lines below the diagram."),
        svg::style_param(),
        svg::label_size_param(),
    ]
}

fn render(p: &Params) -> String { build(p) }

/// A node of the tree: a name (possibly empty) and its children. A leaf has no children.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub label: String,
    pub children: Vec<Node>,
}

impl Node {
    pub fn leaf(name: &str) -> Node { Node { label: name.to_string(), children: Vec::new() } }
    pub fn is_leaf(&self) -> bool { self.children.is_empty() }
}

/// Parses Newick-shaped text: `(A, B)`, `((A, B)C, D)`, with an optional trailing `;`. Whitespace around brackets and
/// commas is skipped; a name may contain spaces (`Homo sapiens`, `Great apes`), but not a bracket, comma or semicolon.
pub fn parse(s: &str) -> Result<Node, String> {
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    skip_ws(&chars, &mut i);
    let node = subtree(&chars, &mut i)?;
    skip_ws(&chars, &mut i);
    if i < chars.len() && chars[i] == ';' { i += 1; }
    skip_ws(&chars, &mut i);
    if i < chars.len() { return Err(format!("Unexpected '{}' after the end of the tree.", chars[i])); }
    Ok(node)
}

fn skip_ws(chars: &[char], i: &mut usize) {
    while *i < chars.len() && chars[*i].is_whitespace() { *i += 1; }
}

fn name(chars: &[char], i: &mut usize) -> String {
    let start = *i;
    while *i < chars.len() && !matches!(chars[*i], '(' | ')' | ',' | ';') { *i += 1; }
    chars[start..*i].iter().collect::<String>().trim().to_string()
}

fn subtree(chars: &[char], i: &mut usize) -> Result<Node, String> {
    skip_ws(chars, i);
    if *i >= chars.len() { return Err("The tree ends where a name was expected.".to_string()); }
    if chars[*i] != '(' {
        let label = name(chars, i);
        if label.is_empty() { return Err("A bracket, comma or semicolon appeared where a name was expected.".to_string()); }
        return Ok(Node::leaf(&label));
    }
    *i += 1; // '('
    skip_ws(chars, i);
    if *i < chars.len() && chars[*i] == ')' {
        return Err("A pair of brackets with nothing inside them is not a group.".to_string());
    }
    let mut children = vec![subtree(chars, i)?];
    loop {
        skip_ws(chars, i);
        if *i >= chars.len() { return Err("A bracket is never closed.".to_string()); }
        match chars[*i] {
            ',' => { *i += 1; children.push(subtree(chars, i)?); }
            ')' => {
                *i += 1;
                let label = name(chars, i);
                return Ok(Node { label, children });
            }
            c => return Err(format!("Expected ',' or ')' but found '{c}'.")),
        }
    }
}

/// The leaves in the order they appear, left to right.
pub fn leaves(n: &Node) -> Vec<String> {
    let mut out = Vec::new();
    collect(n, &mut out);
    out
}

pub(crate) fn taxon_names(p: &Params) -> Vec<String> {
    let tree = p.s("tree");
    if tree.chars().count() >= MAX_TREE_CHARS {
        return Vec::new();
    }
    parse(tree).map(|root| leaves(&root)).unwrap_or_default()
}

fn collect(n: &Node, out: &mut Vec<String>) {
    if n.is_leaf() { out.push(n.label.clone()); } else { for c in &n.children { collect(c, out); } }
}

/// The names typed after a bracket: every non-empty label on a branching point (a leaf's label is its own name).
pub fn ancestor_labels(n: &Node) -> Vec<String> {
    let mut out = Vec::new();
    fn go(n: &Node, out: &mut Vec<String>) {
        if n.is_leaf() { return; }
        if !n.label.is_empty() { out.push(n.label.clone()); }
        for c in &n.children { go(c, out); }
    }
    go(n, &mut out);
    out
}

/// The height of a node: 0 for a leaf, otherwise one more than its tallest child.
pub fn height(n: &Node) -> usize {
    if n.is_leaf() { 0 } else { 1 + n.children.iter().map(height).max().unwrap_or(0) }
}

/// (round 2) The branching points a reader can see: a group of two or more names. A one-child group branches nothing,
/// though the parser accepts it (`(A)` is a name in brackets, not a fork), so counting every inner node said
/// "1 branching point" for a single stub.
pub fn branch_points(n: &Node) -> usize {
    if n.is_leaf() { 0 } else { usize::from(n.children.len() >= 2) + n.children.iter().map(branch_points).sum::<usize>() }
}

/// Every inner node, for the tests that count the bars drawn (a one-child node's bar is zero-length and not drawn).
#[cfg(test)]
fn count_inner(n: &Node) -> usize {
    if n.is_leaf() { 0 } else { 1 + n.children.iter().map(count_inner).sum::<usize>() }
}

/// Everything needed to draw: the leaves with their (depth, row), the branches as (parent depth, child row,
/// child depth), the vertical bar of each branching point as (depth, first row, last row), and the ancestors that were
/// labelled in the text as (label, depth, row).
pub struct Placed {
    pub leaves: Vec<(String, usize, f64)>,
    pub edges: Vec<(usize, f64, usize, f64)>,
    pub bars: Vec<(usize, f64, f64)>,
    pub nodes: Vec<(String, usize, f64)>,
    fork_spans: Vec<(usize, f64, f64, f64)>,
    unary: Vec<(usize, f64)>,
}

pub fn place(root: &Node) -> Placed {
    let maxd = height(root);
    let mut p = Placed { leaves: Vec::new(), edges: Vec::new(), bars: Vec::new(), nodes: Vec::new(), fork_spans: Vec::new(), unary: Vec::new() };
    let mut row = 0usize;
    walk(root, maxd, &mut row, &mut p);
    p
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TraitMarks {
    Names,
    Blanks,
    Ticks,
    Off,
}

fn trait_order(placed: &Placed) -> Vec<usize> {
    let mut order: Vec<_> = placed.nodes.iter().enumerate()
        .filter(|(_, (_, depth, _))| *depth > 0)
        .map(|(i, _)| i)
        .collect();
    // A clade comes before its descendants and before the next clade in tip order.
    order.sort_by_key(|&i| {
        let (_, depth, row) = placed.nodes[i];
        let first = placed.fork_spans.iter()
            .find(|&&(x, y, _, _)| x == depth && y == row)
            .map_or(0, |&(_, _, first, _)| first as usize);
        (first, depth)
    });
    order
}

fn trait_blank(number: usize) -> String { format!("{number}. __________") }

fn numbered_forks(placed: &Placed) -> Vec<(usize, f64)> {
    let mut forks: Vec<_> = placed.bars.iter().zip(&placed.fork_spans)
        .filter(|((_, first, last), _)| first < last)
        .map(|(&(depth, first, last), &(_, _, first_tip, _))| (depth, (first + last) / 2.0, first_tip))
        .collect();
    forks.sort_by_key(|&(depth, _, first_tip)| (first_tip as usize, depth));
    forks.into_iter().map(|(depth, row, _)| (depth, row)).collect()
}

fn walk(n: &Node, maxd: usize, row: &mut usize, p: &mut Placed) -> (usize, f64) {
    let x = maxd - height(n);
    if n.is_leaf() {
        let y = *row as f64;
        *row += 1;
        p.leaves.push((n.label.clone(), x, y));
        return (x, y);
    }
    // the branch starts at THIS node's height, which is only known once every child has been walked — so the
    // children come back first and the edges are recorded afterwards. Recording them with the child's height at both
    // ends drew every diagonal flat.
    let first_leaf = *row as f64;
    let mut kids = Vec::new();
    for c in &n.children {
        let (cx, cy) = walk(c, maxd, row, p);
        kids.push((cx, cy));
    }
    let (first, last) = (kids.first().map(|k| k.1).unwrap_or(0.0), kids.last().map(|k| k.1).unwrap_or(0.0));
    let y = (first + last) / 2.0;
    for (cx, cy) in kids { p.edges.push((x, y, cx, cy)); }
    p.bars.push((x, first, last));
    p.fork_spans.push((x, y, first_leaf, (*row - 1) as f64));
    if n.children.len() == 1 { p.unary.push((x, y)); }
    // (round 2) a name typed after a bracket names that ancestor: it is drawn at its branching point, or the text and
    // its own hint would promise a label the picture never shows
    if !n.label.is_empty() { p.nodes.push((n.label.clone(), x, y)); }
    (x, y)
}

/// A string's width at `size` px, summed per glyph: a run of wide capitals is nearly twice the width of the same count
/// of lower-case letters, and measuring by character count clipped `(WWWW…)` off the canvas (round 5).
pub fn text_w(s: &str, size: f64) -> f64 {
    s.chars().map(|c| size * glyph_em(c)).sum()
}

/// (round 6) The width of one glyph in em. The Latin table is unchanged; CJK ideographs, kana, Hangul and full-width
/// forms draw at about one em, and emoji wider still, so measuring a Japanese name at the 0.56 em of an unknown Latin
/// glyph made the canvas ~45 % too narrow and clipped both the leaf and the "Left to right:" line.
fn glyph_em(c: char) -> f64 {
    match c {
        'W' | 'M' | 'm' | 'w' => 0.95,
        'A'..='Z' => 0.72,
        '0'..='9' => 0.58,
        ' ' => 0.28,
        'i' | 'j' | 'l' | 't' | 'f' | 'r' | '.' | ',' | ';' | ':' | '\'' | '!' | '|' => 0.32,
        '\u{1100}'..='\u{11ff}'          // Hangul Jamo
        | '\u{2e80}'..='\u{2fdf}'        // CJK radicals, Kangxi radicals
        | '\u{3000}'..='\u{303f}'        // CJK punctuation
        | '\u{3040}'..='\u{30ff}'        // Hiragana and Katakana
        | '\u{3400}'..='\u{4dbf}'        // CJK Extension A
        | '\u{4e00}'..='\u{9fff}'        // CJK Unified Ideographs
        | '\u{a960}'..='\u{a97f}'        // Hangul Jamo Extended-A
        | '\u{ac00}'..='\u{d7ff}'        // Hangul syllables
        | '\u{f900}'..='\u{faff}'        // CJK compatibility ideographs
        | '\u{fe30}'..='\u{fe4f}'        // CJK compatibility forms
        | '\u{ff00}'..='\u{ffef}' => 1.0, // full-width forms
        _ if c as u32 >= 0x1f000 => 1.15, // emoji and pictographs
        _ => 0.56,
    }
}

/// (round 7 major) The script a glyph belongs to, for splitting a line into `<text>` runs. The PNG rasteriser draws
/// each `<text>` with one font run and falls back to `.notdef` (tofu) when a run mixes scripts it cannot resolve
/// together — a "Left to right:" line holding both a Han and a Hangul name printed "□□□□□□, □□□□□". Latin, Han/kana,
/// Hangul and emoji get their own classes so a mixed line is drawn as one element per class.
fn script_class(c: char) -> u8 {
    let u = c as u32;
    if (0x1100..=0x11ff).contains(&u)      // Hangul Jamo
        || (0xa960..=0xa97f).contains(&u)  // Hangul Jamo Extended-A
        || (0xac00..=0xd7ff).contains(&u)  // Hangul syllables
    {
        1
    } else if (0x2e80..=0x2fdf).contains(&u)   // CJK radicals
        || (0x3000..=0x30ff).contains(&u)      // CJK punctuation, Hiragana, Katakana
        || (0x3400..=0x4dbf).contains(&u)      // CJK Extension A
        || (0x4e00..=0x9fff).contains(&u)      // CJK Unified Ideographs
        || (0xf900..=0xfaff).contains(&u)      // CJK compatibility ideographs
        || (0xfe30..=0xfe4f).contains(&u)      // CJK compatibility forms
        || (0xff00..=0xffef).contains(&u)      // full-width forms
    {
        2
    } else if u >= 0x1f000 {
        3 // emoji and pictographs
    } else if (0x0590..=0x08ff).contains(&u) || (0xfb1d..=0xfdff).contains(&u) || (0xfe70..=0xfeff).contains(&u) {
        4 // (round 8) Hebrew, Arabic, Syriac, Thaana: right to left
    } else if u >= 0x0900 && !latin_class(c) {
        5 // (round 8) every other alphabet the Latin face does not carry: Indic, Thai, Ethiopic, ...
    } else {
        0 // Latin, Greek, Cyrillic, digits, punctuation, spaces, symbols
    }
}

/// (round 8) A character the order line can draw in one `<text>` with the Latin prefix: Latin, Greek, Cyrillic,
/// punctuation and symbols. Arabic, Hebrew, Thai, Devanagari, CJK, Hangul and emoji are not: in the same element as
/// "Left to right:" the rasteriser printed an Arabic name as tofu, unjoined its letters, and reordered RTL names.
/// (round 9 minor) A NARROW allow-list: the blocks the Latin face (Noto Sans) actually carries. The round-8 ranges
/// admitted Armenian and whole symbol blocks (arrows, dingbats, Braille, box drawing, ⭐) that it does not: their names
/// did not tofu, but the rasteriser set the whole "Left to right" line in a bold monospace or serif fallback face.
/// Everything else gets the numbered rows, one name per row.
/// (round 10 minor) Within those blocks, only the codepoints the face really has: the block ranges let through the Coptic
/// letters inside the Greek block (U+03E2-03EF) and the newest Latin Extended-D letters (U+A7CB-A7CD, U+A7DA-A7DC), which
/// Noto Sans lacks, and the order line again fell to a fallback face. `noto_adv::COVERED` is generated from the face's
/// own cmap: Basic Latin to Latin Extended-B, IPA and modifiers, combining marks, Greek, Cyrillic, Latin Extended
/// Additional, Greek Extended, general punctuation, super/subscripts, currency, letterlike symbols, Latin Extended-C and
/// -D, and the Latin ligatures.
fn latin_class(c: char) -> bool {
    let u = c as u32;
    if matches!(u, 0x200b..=0x200f | 0x202a..=0x202e | 0x2066..=0x2069) { return false; } // joiners and bidi controls
    super::noto_adv::covered(c)
}

/// (round 10 major) A run's REAL width, for placing the runs of a mixed name: Noto Sans's own advance for what the Latin
/// face carries, the honest one em for Han, kana and Hangul, and for anything else (no table: Arabic, Indic, emoji, a
/// letter the face lacks) the larger of the estimate and 0.66 em, so an unknown run errs towards a small gap, never an
/// overlap.
fn real_w(s: &str, size: f64) -> f64 {
    s.chars()
        .map(|c| {
            size * match script_class(c) {
                1 | 2 => 1.0,
                0 => super::noto_adv::advance_em(c).unwrap_or_else(|| if joins_previous(c) { 0.0 } else { glyph_em(c).max(0.66) }),
                _ if joins_previous(c) => 0.0,
                _ => glyph_em(c).max(0.66),
            }
        })
        .sum()
}

/// The room a name takes in the layout (columns, canvas, the boxes other labels clear): for a name drawn as runs (see
/// `label_el`) the larger of the estimate and its real width, so the room only ever grows past what round 9 gave it.
/// The same for any other name with a letter outside ASCII: the estimate counts an unknown letter at 0.56 em, and
/// Noto Sans draws "Ἄλφα" at 2.74 em, not 2.24, so an end-anchored ancestor reached 5 px further left than the box its
/// place was tested with, onto a branch. An ASCII name keeps the estimate, so an ASCII tree measures as it always has.
fn name_w(s: &str, size: f64) -> f64 {
    if needs_runs(s) {
        script_runs(s).iter().map(|r| real_w(&nbsp_edges(r), size)).sum::<f64>().max(text_w(s, size))
    } else if !s.is_ascii() {
        real_w(s, size).max(text_w(s, size))
    } else {
        text_w(s, size)
    }
}

/// A run's edge spaces as no-break spaces, which the renderer keeps (a plain trailing space in a `<text>` is dropped).
fn nbsp_edges(r: &str) -> String {
    let lead = r.len() - r.trim_start_matches(' ').len();
    let trail = r.len() - r.trim_end_matches(' ').len();
    if lead + trail == 0 || lead == r.len() { return r.to_string(); }
    format!("{}{}{}", "\u{a0}".repeat(lead), r.trim_matches(' '), "\u{a0}".repeat(trail))
}

/// (round 8 minor) A character that belongs to the glyph before it: a zero-width joiner, a variation selector, a
/// combining mark, a keycap or a tag. Splitting at one broke a joined emoji (👨‍👩‍👧) into three faces.
fn joins_previous(c: char) -> bool {
    matches!(c as u32,
        0x200c | 0x200d | 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f
        | 0x1f3fb..=0x1f3ff | 0xe0020..=0xe007f | 0xe0100..=0xe01ef)
}

/// (round 8 major) Whether a name mixes two scripts the rasteriser cannot share one element between (Han with Hangul,
/// say): drawn as one `<text>`, "日本한국" printed as "日本ㅎㅏㄴㄱㅜㄱ". Latin beside one other script is fine.
fn needs_runs(s: &str) -> bool {
    let classes: std::collections::BTreeSet<u8> = s.chars().filter(|c| !joins_previous(*c)).map(script_class).filter(|k| *k != 0).collect();
    classes.len() >= 2
}

/// Split a string into maximal runs of one script class, so each becomes its own `<text>` and no element mixes a Han
/// and a Hangul name (which the rasteriser prints as tofu).
fn script_runs(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cls: Option<u8> = None;
    for c in s.chars() {
        // a joiner, selector or modifier stays with the glyph it modifies
        if cls.is_some() && joins_previous(c) { cur.push(c); continue; }
        let k = script_class(c);
        if cls.is_some() && cls != Some(k) {
            out.push(std::mem::take(&mut cur));
        }
        cls = Some(k);
        cur.push(c);
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

/// Greedy word wrap to a width in px; a word wider than the line takes a line of its own.
fn wrap_w(s: &str, max: f64, size: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        if !cur.is_empty() && text_w(&cur, size) + text_w(" ", size) + text_w(word, size) > max {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() { cur.push(' '); }
        cur.push_str(word);
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

fn caption_lines(text: &str, max: f64, size: f64) -> Vec<String> {
    let width = |s: &str| safe_w(s, size).max(real_w(s, size)).max(name_w(s, size));
    let mut lines = Vec::new();
    let mut row = String::new();
    for word in text.split_whitespace() {
        let word_width = width(word);
        if !row.is_empty() && width(&row) + width(" ") + word_width > max {
            lines.push(std::mem::take(&mut row));
        }
        let mut start = 0;
        if word_width > max {
            // An unbroken word can exceed the canvas. Keep combining marks
            // and joined characters with the glyph they belong to.
            let mut previous = None;
            for (i, c) in word.char_indices() {
                if i > start && !joins_previous(c) && previous != Some('\u{200d}')
                    && width(&word[start..i + c.len_utf8()]) > max
                {
                    lines.push(word[start..i].to_string());
                    start = i;
                }
                previous = Some(c);
            }
        }
        if !row.is_empty() { row.push(' '); }
        row.push_str(&word[start..]);
    }
    if !row.is_empty() { lines.push(row); }
    lines
}

fn append_key_answers<'a>(
    rows: &mut Vec<(String, String)>,
    heading: &str,
    entries: impl IntoIterator<Item = (Option<usize>, &'a str)>,
) {
    let entries: Vec<_> = entries.into_iter().collect();
    if entries.is_empty() { return; }
    if entries.iter().all(|&(_, name)| name.chars().all(latin_class)) {
        let values: Vec<_> = entries.into_iter().map(|(number, name)| {
            number.map_or_else(|| name.to_string(), |n| format!("{n}. {name}"))
        }).collect();
        rows.push((String::new(), format!("{heading} · {}", values.join(", "))));
    } else {
        // Draw each answer on its own numbered row so bidi layout cannot
        // reorder adjacent right-to-left names inside the key.
        rows.push((String::new(), heading.to_string()));
        for (index, (number, name)) in entries.into_iter().enumerate() {
            rows.push((format!("{}.", number.unwrap_or(index + 1)), name.to_string()));
        }
    }
}

/// The leaf order as printed under the picture, wrapped to `max` px: the first line carries "Left to right: " and the
/// later ones are aligned under it, so their widths are counted in.
fn leaf_order(names: &[String], max: f64, size: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for part in names {
        if !cur.is_empty() && text_w(&cur, size) + text_w(", ", size) + text_w(part, size) > max {
            // (round 8 minor) the separator stays at the end of the line it breaks: with multi-word names a reader
            // could not tell one long name from two
            cur.push(',');
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() { cur.push_str(", "); }
        cur.push_str(part);
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

/// (round 8 minor) A conservative width for the canvas guard: Noto Sans draws o, p, b, d, g, h, n and u at about 0.6 em
/// where `text_w` counts 0.56, so a line of them clipped at the right edge. Never less than `text_w`.
fn safe_w(s: &str, size: f64) -> f64 {
    s.chars()
        .map(|c| {
            let real = match c {
                'b' | 'd' | 'g' | 'h' | 'n' | 'o' | 'p' | 'q' | 'u' => 0.63,
                'a' | 'e' => 0.58,
                'r' => 0.42,
                'f' | 't' => 0.37,
                'D' | 'G' | 'H' | 'N' | 'O' | 'Q' | 'U' => 0.8,
                _ if !c.is_ascii() && glyph_em(c) < 0.9 => glyph_em(c).max(0.66),
                _ => glyph_em(c),
            };
            size * real.max(glyph_em(c))
        })
        .sum()
}

/// The names of a tree that the order line must not set in the Latin prefix's element (see `latin_class`).
fn all_latin(names: &[String]) -> bool { names.iter().all(|n| n.chars().all(latin_class)) }

/// (round 8) The most names the order line lists one to a row; a longer list ends with a line saying how many more.
const MAX_ORDER_ROWS: usize = 40;

/// The order line's rows when a name is not Latin: one name per row, so no run is placed by an estimated width.
fn order_rows(names: &[String]) -> Vec<(String, String)> {
    let shown = if names.len() > MAX_ORDER_ROWS { MAX_ORDER_ROWS - 1 } else { names.len() };
    let mut out: Vec<(String, String)> = names.iter().take(shown).enumerate().map(|(i, n)| (format!("{}.", i + 1), n.clone())).collect();
    if names.len() > shown {
        out.push((String::new(), format!("\u{2026} and {} more, in order on the tree above", names.len() - shown)));
    }
    out
}

pub fn warnings(p: &Params) -> Vec<String> {
    // (round 6 minor) a tree at the shared cap was cut before the parser saw it: the figure said "A bracket is never
    // closed" about a tree the student typed balanced. Say what actually happened.
    if p.s("tree").chars().count() >= MAX_TREE_CHARS {
        return vec![format!("The tree is too long: the box holds at most {MAX_TREE_CHARS} characters, so it was cut and cannot be drawn. Shorten it, or split it into smaller trees.")];
    }
    match parse(p.s("tree")) {
        Ok(n) => {
            if n.is_leaf() { vec!["The tree is a single name: put two or more inside brackets to make a group.".to_string()] } else { Vec::new() }
        }
        Err(e) => vec![format!("The tree could not be read: {e}")],
    }
}

fn text_el(x: f64, y: f64, size: f64, anchor: &str, fill: &str, s: &str) -> String {
    format!(
        r##"<text x="{x:.2}" y="{y:.2}" font-size="{size}" text-anchor="{anchor}" font-family="Noto Sans, Liberation Sans, DejaVu Sans, Arial, sans-serif" fill="{fill}">{}</text>"##,
        svg::esc(s)
    )
}

/// (round 8 major) A label over a branch carries a thin white halo, like the enzyme labels: the outline is drawn as its
/// own text first and the fill on top, because the PNG renderer ignores `paint-order`.
fn text_el_halo(x: f64, y: f64, size: f64, anchor: &str, fill: &str, s: &str) -> String {
    let common = format!(r##"x="{x:.2}" y="{y:.2}" font-size="{size}" text-anchor="{anchor}" font-family="Noto Sans, Liberation Sans, DejaVu Sans, Arial, sans-serif""##);
    let t = svg::esc(s);
    format!(r##"<text {common} fill="none" stroke="#fff" stroke-width="2.4" stroke-linejoin="round">{t}</text><text {common} fill="{fill}">{t}</text>"##)
}

/// A name as it is drawn everywhere (leaf, ancestor, order line): one `<text>`, or, when it mixes two scripts the
/// rasteriser cannot share (see `needs_runs`), one `<text>` per script run laid out from the estimated widths. A single
/// short name drifts little, and the runs together keep the anchor the single element had.
fn label_el(x: f64, y: f64, size: f64, anchor: &str, fill: &str, s: &str, halo: bool) -> String {
    let one = |x: f64, anchor: &str, t: &str| if halo { text_el_halo(x, y, size, anchor, fill, t) } else { text_el(x, y, size, anchor, fill, t) };
    if !needs_runs(s) { return one(x, anchor, s); }
    // (round 9 minor) A Latin run was placed against its neighbour by its ESTIMATED width ("end"-anchored at the next
    // run's start). (round 10 major) That put the whole estimation error on the Latin run's left end: lowercase is
    // counted at 0.56 em where Noto Sans draws b/o/u at about 0.61, so "Bubo bubo … 日本한국" ran back over its branch tip
    // and over the list's row number, and wide glyphs (@ — %) clipped at the canvas edge. Every run is now measured by
    // the face's real advances (`real_w`), and each starts exactly where the previous one ends; the name is placed by its
    // real total from its anchor, so with "start" it begins at the anchor and nothing lands left of it. Edge spaces are
    // no-break spaces, which the renderer keeps.
    let runs: Vec<String> = script_runs(s).iter().map(|r| nbsp_edges(r)).collect();
    let widths: Vec<f64> = runs.iter().map(|r| real_w(r, size)).collect();
    let total: f64 = widths.iter().sum();
    let x0 = match anchor { "end" => x - total, "middle" => x - total / 2.0, _ => x };
    let mut out = String::new();
    let mut at = x0;
    for (r, w) in runs.iter().zip(&widths) {
        out.push_str(&one(at, "start", r));
        at += w;
    }
    out
}

/// The length of the part of segment (x0, y0)-(x1, y1) inside the box (left, right, top, bottom) (Liang-Barsky).
fn seg_in_box(s: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> f64 {
    let (x0, y0, x1, y1) = s;
    let (dx, dy) = (x1 - x0, y1 - y0);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, x0 - b.0), (dx, b.1 - x0), (-dy, y0 - b.2), (dy, b.3 - y0)] {
        if p == 0.0 {
            if q < 0.0 { return 0.0; }
        } else {
            let r = q / p;
            if p < 0.0 { t0 = t0.max(r); } else { t1 = t1.min(r); }
        }
    }
    if t1 > t0 { (t1 - t0) * (dx * dx + dy * dy).sqrt() } else { 0.0 }
}

type Point = (f64, f64);
type Segment = (f64, f64, f64, f64);
type TraitPlacement = (Point, Point);

fn midpoint((x0, y0, x1, y1): Segment) -> Point {
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
}

fn distance_to_segment((x, y): Point, (x0, y0, x1, y1): Segment) -> f64 {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let t = (((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - (x0 + t * dx)).hypot(y - (y0 + t * dy))
}

fn branches_cross((ax, ay, bx, by): Segment, (cx, cy, dx, dy): Segment) -> bool {
    let side = |(ax, ay): Point, (bx, by): Point, (x, y): Point| {
        (bx - ax) * (y - ay) - (by - ay) * (x - ax)
    };
    let (a, b, c, d) = ((ax, ay), (bx, by), (cx, cy), (dx, dy));
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

fn branches_conflict(a: Segment, b: Segment) -> bool {
    let interior = |(x, y): Point, s: Segment| {
        let (x0, y0, x1, y1) = s;
        (x - x0).hypot(y - y0) > 1e-6
            && (x - x1).hypot(y - y1) > 1e-6
            && distance_to_segment((x, y), s) < 1e-6
    };
    branches_cross(a, b)
        || interior((a.0, a.1), b)
        || interior((a.2, a.3), b)
        || interior((b.0, b.1), a)
        || interior((b.2, b.3), a)
}

fn position_segment(
    (x0, y0, x1, y1): (usize, f64, usize, f64),
    position: impl Fn(usize, f64) -> Point,
) -> Segment {
    let (x0, y0) = position(x0, y0);
    let (x1, y1) = position(x1, y1);
    (x0, y0, x1, y1)
}

fn trait_tick((x, y): Point, (dx, dy): Point, radius: f64) -> Segment {
    let (tx, ty) = (-dy * radius, dx * radius);
    (x - tx, y - ty, x + tx, y + ty)
}

fn segment_bounds((x0, y0, x1, y1): Segment, pad: f64) -> Segment {
    (x0.min(x1) - pad, x0.max(x1) + pad, y0.min(y1) - pad, y0.max(y1) + pad)
}

fn boxes_overlap(a: Segment, b: Segment) -> bool {
    a.0 < b.1 && b.0 < a.1 && a.2 < b.3 && b.2 < a.3
}

fn fit_slanted_traits(
    branches: &[Segment],
    labels: &[Option<f64>],
    size: f64,
    radius: f64,
    scale: f64,
    bounds: Segment,
    protected: &[Segment],
) -> Option<Vec<Option<TraitPlacement>>> {
    let branches: Vec<_> = branches.iter().map(|&(a, b, c, d)| {
        (a * scale, b * scale, c * scale, d * scale)
    }).collect();
    let mut placed = vec![None; branches.len()];
    let mut occupied = protected.to_vec();
    let mut order: Vec<_> = labels.iter().enumerate().filter_map(|(i, &width)| width.map(|w| (i, w))).collect();
    // Place the labels that need the most room across the branch first.
    let normal_width = |(i, width): (usize, f64)| {
        let (x0, y0, x1, y1) = branches[i];
        width * (y1 - y0).abs() / (x1 - x0).hypot(y1 - y0)
    };
    order.sort_by(|&a, &b| normal_width(b).total_cmp(&normal_width(a)));
    for (i, width) in order {
        let (x0, y0, x1, y1) = branches[i];
        let (ex, ey) = (x1 - x0, y1 - y0);
        let len = ex.hypot(ey);
        let (dx, dy) = (ex / len, ey / len);
        let (hx, hy) = (width / 2.0 + 1.5, size * 0.525 + 1.5);
        let extent = dy.abs() * hx + dx.abs() * hy;
        let mut fit = None;
        'branch: for t in [0.5, 0.62, 0.72, 0.8, 0.88, 0.92, 0.96, 0.99, 0.44, 0.38] {
            let mark = (x0 + t * ex, y0 + t * ey);
            let tick_box = segment_bounds(trait_tick(mark, (dx, dy), radius), 2.1);
            if branches.iter().enumerate().any(|(j, &edge)| j != i && seg_in_box(edge, tick_box) > 0.0)
                || occupied.iter().any(|&b| boxes_overlap(b, tick_box))
            {
                continue;
            }
            if width == 0.0 {
                occupied.push(tick_box);
                fit = Some((mark, mark));
                break;
            }
            for forward in [
                0.0, size, -size, 2.0 * size, -2.0 * size, 3.0 * size, -3.0 * size,
                4.0 * size, -4.0 * size, hx, -hx,
            ] {
                for offset in [
                    extent + 1.0, -extent - 1.0,
                    extent + radius + 3.25, -extent - radius - 3.25,
                ] {
                    let lx = mark.0 + forward * dx - offset * dy;
                    let ly = mark.1 + forward * dy + offset * dx;
                    let label_box = (lx - hx, lx + hx, ly - hy, ly + hy);
                    if label_box.0 < bounds.0 || label_box.1 > bounds.1
                        || label_box.2 < bounds.2 || label_box.3 > bounds.3
                        || boxes_overlap(label_box, tick_box)
                        || occupied.iter().any(|&b| boxes_overlap(b, label_box))
                        || branches.iter().enumerate().any(|(j, &edge)| {
                            seg_in_box(edge, label_box) > 0.0
                                || (j != i && branches_cross((mark.0, mark.1, lx, ly), edge))
                        })
                    {
                        continue;
                    }
                    occupied.extend([tick_box, label_box]);
                    fit = Some((mark, (lx, ly + size * 0.275)));
                    break 'branch;
                }
            }
        }
        placed[i] = Some(fit?);
    }
    Some(placed)
}

/// With the leaves on a common line, each fork occupies the apex of a triangle
/// based on its descendant leaf rows. From its parent, the entire triangle lies
/// in that child's own angular sector. The fractional padding distinguishes
/// unary forks while keeping each sector inside its leaf range plus half a row.
fn separated_forks(placed: &Placed, depth: usize, rows: &[f64], step_x: f64) -> Vec<(usize, f64, Point)> {
    let padding = |height: usize| 0.5 * height as f64 / depth as f64;
    let root_span = rows.last().copied().unwrap_or(0.0) + padding(depth);
    let width = depth as f64 * step_x;
    let mut forks: Vec<_> = placed.fork_spans.iter().map(|&(x, y, first, last)| {
        let (first, last) = (rows[first as usize], rows[last as usize]);
        let span = last - first + padding(depth - x);
        (x, y, (width * (1.0 - span / root_span), (first + last) / 2.0))
    }).collect();
    forks.extend(placed.leaves.iter().map(|&(_, x, y)| (x, y, (width, rows[y as usize]))));
    for &(x, y) in placed.unary.iter().filter(|&&(x, _)| x > 0) {
        let mut parent = (x, y);
        while parent.0 > 0 && placed.unary.contains(&parent) {
            let &(px, py, _, _) = placed.edges.iter().find(|&&(_, _, cx, cy)| (cx, cy) == parent)
                .expect("a non-root node has a parent");
            parent = (px, py);
        }
        let mut child = (x, y);
        while placed.unary.contains(&child) {
            let &(_, _, cx, cy) = placed.edges.iter().find(|&&(px, py, _, _)| (px, py) == child)
                .expect("a unary node has a child");
            child = (cx, cy);
        }
        // One-child nodes can carry traits but do not branch. Keep them on the
        // straight segment between the real forks (or the terminal leaf).
        let a = fork_position(&forks, parent.0, parent.1, step_x);
        let b = fork_position(&forks, child.0, child.1, step_x);
        let (_, _, point) = forks.iter_mut().find(|(fx, fy, _)| (*fx, *fy) == (x, y))
            .expect("every internal node has a position");
        let t = (point.0 - a.0) / (b.0 - a.0);
        point.1 = a.1 + t * (b.1 - a.1);
    }
    forks
}

fn trait_rows(placed: &Placed, extra: f64, parity: Option<usize>) -> Vec<f64> {
    let n = placed.leaves.len();
    let mut gap = vec![1.0; n];
    gap[0] = 0.0;
    for &(_, x, y) in placed.nodes.iter().filter(|(_, x, _)| *x > 0) {
        let &(_, _, first, last) = placed.fork_spans.iter().find(|&&(fx, fy, _, _)| fx == x && fy == y)
            .expect("a named internal node has a leaf span");
        let (first, after) = (first as usize, last as usize + 1);
        if first > 0 && parity.is_none_or(|p| first % 2 == p) { gap[first] = 1.0 + extra; }
        if after < n && parity.is_none_or(|p| after % 2 == p) { gap[after] = 1.0 + extra; }
    }
    gap.into_iter().scan(0.0, |row, gap| {
        *row += gap;
        Some(*row)
    }).collect()
}

/// Reserve a clear circle around each mark that fits its full label beside
/// the tick. Where circles could meet, reserve room for both labels.
fn trait_clearance_scale(branches: &[Segment], labels: &[Option<f64>], size: f64, radius: f64) -> f64 {
    let radii: Vec<_> = branches.iter().zip(labels).map(|(&(x0, y0, x1, y1), width)| {
        width.map(|width| {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let len = dx.hypot(dy);
            let (nx, ny) = (dy.abs() / len, dx.abs() / len);
            let hx = width / 2.0 + 1.0;
            let hy = size * 0.525;
            let offset = nx * hx + ny * hy + radius + 2.0;
            (hx + nx * offset).hypot(hy + ny * offset) + 1.0
        })
    }).collect();
    let mut scale = 1.0_f64;
    for (i, &edge) in branches.iter().enumerate() {
        let Some(clearance) = radii[i] else { continue };
        let center = midpoint(edge);
        for (j, &other) in branches.iter().enumerate().filter(|(j, _)| *j != i) {
            let clearance = clearance + radii[j].unwrap_or(1.0);
            scale = scale.max(clearance / distance_to_segment(center, other));
        }
    }
    scale
}

fn node_clearance_scale(
    branches: &[Segment],
    edges: &[(usize, f64, usize, f64)],
    node_edges: &[usize],
    radius: f64,
) -> f64 {
    let mut scale = 1.0_f64;
    for (i, &node_edge) in node_edges.iter().enumerate() {
        let (depth, row, _, _) = edges[node_edge];
        let (x, y, _, _) = branches[node_edge];
        for (&(x0, y0, x1, y1), &branch) in edges.iter().zip(branches) {
            if (x0, y0) != (depth, row) && (x1, y1) != (depth, row) {
                scale = scale.max((radius + 1.75) / distance_to_segment((x, y), branch));
            }
        }
        for &other in &node_edges[..i] {
            let (ox, oy, _, _) = branches[other];
            scale = scale.max((2.0 * radius + 1.25) / (x - ox).hypot(y - oy));
        }
    }
    scale
}

fn fork_position(forks: &[(usize, f64, Point)], x: usize, y: f64, step_x: f64) -> Point {
    forks.iter().find(|&&(fx, fy, _)| fx == x && fy == y)
        .map_or((x as f64 * step_x, y), |&(_, _, point)| point)
}

pub fn build(p: &Params) -> String {
    let print = p.s("style") == "Print";
    let lab = svg::label_factor(p.s("label_size"));
    let diagonal = p.s("shape") == "diagonal";
    let slanted = diagonal || p.s("shape") == "slanted";
    let clade_traits = p.b("clade_traits");
    let trait_marks = match p.s("trait_marks") {
        "Blank lines" => TraitMarks::Blanks,
        "Ticks only" => TraitMarks::Ticks,
        "Off" => TraitMarks::Off,
        _ => TraitMarks::Names,
    };
    let stem_trait = p.s("root_trait").trim();
    let root_blank = trait_blank(1);
    let root_trait = match trait_marks {
        TraitMarks::Names => stem_trait,
        TraitMarks::Blanks if !stem_trait.is_empty() => &root_blank,
        _ => "",
    };
    let root_tick = !stem_trait.is_empty() && trait_marks != TraitMarks::Off;
    let blank_taxa = p.s("taxon_labels") == "Blank lines";
    let taxon_line = 64.0 * lab;
    let ink = if print { "#555555" } else { INK };
    let branch = if print { "#333333" } else { BRANCH };
    let leaf_col = if print { "#111111" } else { LEAF };

    let too_long = p.s("tree").chars().count() >= MAX_TREE_CHARS;
    let node = if too_long { Err(TOO_LONG.to_string()) } else { parse(p.s("tree")) };
    let maxd = node.as_ref().map(height).unwrap_or(0);
    let mut placed = node.as_ref().ok().map(place);
    let node_numbers = p.b("number_nodes");
    let chart_title = p.s("chart_title").trim();
    let node_forks = placed.as_ref().filter(|_| node_numbers).map(numbered_forks).unwrap_or_default();
    let node_radius = if node_forks.len() > 99 { 10.0 * lab } else { 8.0 * lab };
    let node_box = |(x, y): Point| segment_bounds((x, y, x, y), node_radius + 1.0);
    let trait_indices = if clade_traits && trait_marks == TraitMarks::Blanks {
        placed.as_ref().map(trait_order).unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut names = node.as_ref().map(|n| leaves(n)).unwrap_or_default();
    let n_leaves = names.len().max(1);
    let blank_index = usize::try_from(p.i("blank_taxon")).ok()
        .and_then(|position| position.checked_sub(1))
        .filter(|&index| index < names.len());
    let mut answers = Vec::new();
    if p.b("answer_key") {
        if blank_taxa {
            append_key_answers(&mut answers, "Taxon answers", names.iter().map(|name| (None, name.as_str())));
        } else if let Some(index) = blank_index {
            append_key_answers(&mut answers, "Taxon answer", [(Some(index + 1), names[index].as_str())]);
        }
        if trait_marks == TraitMarks::Blanks && let Some(placed) = placed.as_ref() {
            let trait_answers = std::iter::once(stem_trait).filter(|name| !name.is_empty())
                .chain(trait_indices.iter().map(|&i| placed.nodes[i].0.as_str()))
                .enumerate()
                .map(|(i, name)| (Some(i + 1), name));
            append_key_answers(&mut answers, "Trait answers", trait_answers);
        }
    }
    if clade_traits && let Some(placed) = placed.as_mut() {
        match trait_marks {
            TraitMarks::Names => (),
            TraitMarks::Blanks => {
                let first = 1 + usize::from(!stem_trait.is_empty());
                for (number, index) in trait_indices.into_iter().enumerate() {
                    placed.nodes[index].0 = trait_blank(first + number);
                }
            }
            TraitMarks::Ticks => {
                for (label, depth, _) in &mut placed.nodes {
                    if *depth > 0 { label.clear(); }
                }
            }
            TraitMarks::Off => placed.nodes.retain(|&(_, depth, _)| depth == 0),
        }
    }
    if blank_taxa {
        names.clear();
    } else if let Some(index) = blank_index {
        names[index] = "(blank)".to_string();
    }
    let blank_at = |index| blank_taxa || blank_index == Some(index);
    let writing_width = if blank_taxa || blank_index.is_some() { taxon_line } else { 0.0 };
    // (round 5) measured by width, not by characters (see `text_w`)
    let widest = names.iter()
        .max_by(|a, b| text_w(a, 12.0 * lab).total_cmp(&text_w(b, 12.0 * lab)))
        .map_or("", String::as_str);

    // (round 2) an ancestor's label sits above and to the left of its branching point: the column must be wide enough for
    // the widest of them (or it would run back over the previous branch), and the left margin for the root's.
    // (round 10) a name drawn as runs is measured by its real width (`name_w`); any other exactly as before
    let ancestor_width = |label: &str| {
        let size = 11.0 * lab;
        let width = name_w(label, size);
        if diagonal { width.max(real_w(label, size)) } else { width }
    };
    let widest_anc = placed.as_ref().map_or(0.0, |p| {
        p.nodes.iter().map(|(label, _, _)| ancestor_width(label)).fold(0.0, f64::max)
    });
    let root_w = node.as_ref().map(|n| if n.is_leaf() { 0.0 } else { name_w(&n.label, 11.0 * lab) }).unwrap_or(0.0);
    let root_trait_size = 11.0 * lab;
    let root_trait_w = name_w(root_trait, root_trait_size).max(real_w(root_trait, root_trait_size));
    let stem_width = if stem_trait.is_empty() { 0.0 } else if diagonal { 42.0 * lab } else { (root_trait_w + 24.0 * lab).max(54.0 * lab) };
    let tip_width = if diagonal {
        names.iter().map(|name| name_w(name, 12.0 * lab).max(real_w(name, 12.0 * lab))).fold(writing_width, f64::max)
    } else { 0.0 };
    let left = if diagonal { 18.0 + tip_width.max(widest_anc) / 2.0 } else { 30.0 + root_w + stem_width };
    let right = if diagonal { left.max(root_trait_w + 16.0 * lab) } else { 0.0 };
    let step_x = (STEP_X * lab).max(widest_anc + 30.0);
    let base_width = maxd as f64 * step_x;
    let mut width = base_width;
    let row_gap = if diagonal { (tip_width + 14.0 * lab).max(LEAF_GAP * lab) } else { LEAF_GAP * lab };
    let rows_span = ((n_leaves - 1) as f64).max(1.0);
    let mut tree_height = if diagonal { rows_span * row_gap } else { rows_span * LEAF_GAP * lab };
    let top = if diagonal { 22.0 + 16.0 * lab } else { 34.0 };
    // Keep leaf order left to right. Reversing depth puts the root below them.
    let orient = |(depth, row), span| if diagonal { (row, span - depth) } else { (depth, row) };
    let tick_radius = 5.0 * lab;
    let mut forks = Vec::new();
    let mut geometry_scale = 1.0;
    let mut slanted_traits = None;
    if let Some(placed) = placed.as_ref().filter(|_| diagonal || (slanted && (clade_traits || node_numbers))) {
        let size = 11.0 * lab;
        let labels: Vec<_> = placed.edges.iter().map(|&(_, _, x, y)| {
            placed.nodes.iter().find(|&&(_, nx, ny)| nx == x && ny == y)
                .filter(|_| clade_traits)
                .map(|(label, _, _)| ancestor_width(label))
        }).collect();
        let branches: Vec<_> = placed.edges.iter().map(|&edge| {
            position_segment(edge, |x, y| orient((x as f64 * step_x, y * row_gap), base_width))
        }).collect();
        let has_traits = labels.iter().any(Option::is_some);
        let check_geometry = diagonal || has_traits || trait_marks == TraitMarks::Off || node_numbers;
        let has_crossing = check_geometry && branches.iter().enumerate().any(|(i, &edge)| {
            branches[..i].iter().any(|&other| branches_conflict(edge, other))
        });
        let has_unary_turn = check_geometry && placed.unary.iter().any(|&(x, y)| {
            let incoming = placed.edges.iter().position(|&(_, _, cx, cy)| (cx, cy) == (x, y));
            let outgoing = placed.edges.iter().position(|&(px, py, _, _)| (px, py) == (x, y));
            incoming.zip(outgoing).is_some_and(|(i, j)| {
                let (ax, ay, bx, by) = branches[i];
                let (_, _, cx, cy) = branches[j];
                (bx - ax) * (cy - by) != (by - ay) * (cx - bx)
            })
        });
        let fork_edges: Vec<_> = node_forks.iter().filter_map(|&(x, y)| {
            placed.edges.iter().position(|&(px, py, _, _)| (px, py) == (x, y))
        }).collect();
        let node_clearance = |branches: &[Segment]| {
            node_clearance_scale(branches, &placed.edges, &fork_edges, node_radius)
        };
        let fit = |branches: &[Segment], span, height, scale| {
            if scale < node_clearance(branches) { return None; }
            let bounds = if diagonal {
                (2.0 - left, height * scale + right - 2.0, 0.0, span * scale + 24.0)
            } else {
                (2.0 - left, span * scale + 6.0, 2.0 - top, height * scale + 24.0)
            };
            let protected: Vec<_> = fork_edges.iter().map(|&i| {
                let (x, y, _, _) = branches[i];
                node_box((x * scale, y * scale))
            }).collect();
            fit_slanted_traits(branches, &labels, size, tick_radius, scale, bounds, &protected)
        };
        if !has_crossing && !has_unary_turn {
            slanted_traits = fit(&branches, width, tree_height, 1.0);
        }
        if check_geometry && slanted_traits.is_none() {
            let positioned = |forks: &[(usize, f64, Point)], span| placed.edges.iter().map(|&edge| {
                position_segment(edge, |x, y| {
                    let (x, y) = fork_position(forks, x, y, step_x);
                    orient((x, y * row_gap), span)
                })
            }).collect::<Vec<_>>();
            // Try local row gaps and shallower diagonals before scaling both
            // axes. A wider plot can accommodate longer horizontal labels
            // while preserving the text size of a tall tree's preview.
            let max_width = base_width.max(2.2 * n_leaves as f64 * row_gap);
            let mut best_footprint = f64::INFINITY;
            for gap in [0.0, 0.12, 0.2, 0.3, 0.4, 0.5, 0.65, 0.8, 0.9, 1.25, 1.75, 2.5, 3.5, 5.0] {
                // Neighboring traits can share a widened gap at different
                // points along their branches, keeping other gaps compact.
                for parity in [None, Some(0), Some(1)] {
                    if gap == 0.0 && parity.is_some() { continue; }
                    let rows = trait_rows(placed, gap, parity);
                    let height = rows[n_leaves - 1].max(1.0) * row_gap;
                    for fraction in [0.0, 0.2, 0.4, 0.6, 0.8, 1.0] {
                        let span = base_width + fraction * (max_width - base_width);
                        let footprint = if diagonal {
                            ((height + left + right) / 731.0).max((span + top + stem_width + 102.0) / 553.0)
                        } else {
                            ((span + left + 50.0) / 731.0).max((height + top + 102.0) / 553.0)
                        };
                        if footprint >= best_footprint { break; }
                        let candidate = separated_forks(placed, maxd, &rows, span / maxd as f64);
                        if let Some(labels) = fit(&positioned(&candidate, span), span, height, 1.0) {
                            slanted_traits = Some(labels);
                            forks = candidate;
                            width = span;
                            tree_height = height;
                            best_footprint = footprint;
                            break;
                        }
                    }
                }
            }
            if slanted_traits.is_none() {
                forks = separated_forks(placed, maxd, &trait_rows(placed, 0.0, None), step_x);
                let branches = positioned(&forks, base_width);
                let clearance = if node_numbers { tick_radius + node_radius } else { tick_radius };
                let limit = trait_clearance_scale(&branches, &labels, size, clearance).max(node_clearance(&branches));
                loop {
                    slanted_traits = fit(&branches, width, tree_height, geometry_scale);
                    if slanted_traits.is_some() || geometry_scale >= limit { break; }
                    geometry_scale = (geometry_scale * 1.15).min(limit);
                }
            }
        }
    }
    let tree_w = left + width * geometry_scale;
    let label_w = text_w(widest, 12.0 * lab).max(writing_width) + 18.0;
    let prefix_w = text_w("Left to right: ", 12.0 * lab);
    // (round 4) the line under the picture ("4 leaves, 1 branching point, 1 level") grew with the labels and ran past
    // the canvas at Large: the canvas takes its width into account
    let count_text = node.as_ref().ok().map(|root| {
        let plural = |n: usize, one: &str, many: &str| if n == 1 { one.to_string() } else { many.to_string() };
        let (ls, br, lv) = (leaves(root).len(), branch_points(root), height(root));
        format!("{ls} {}, {br} {}, {lv} {}", plural(ls, "leaf", "leaves"), plural(br, "branching point", "branching points"), plural(lv, "level", "levels"))
    });
    let mut w = if diagonal { (left + tree_height * geometry_scale + right).max(360.0) } else { (tree_w + label_w + 28.0).max(360.0) };
    if let Some(t) = &count_text {
        w = w.max(24.0 + text_w(t, 12.0 * lab) + 12.0);
    }
    // (round 6) the leaf-order line: a name too long to break takes a line of its own, so the canvas must fit the
    // prefix plus the widest name as well as the leaf label at the end of the tree (with a little headroom for a font
    // wider than the estimate)
    w = w.max(24.0 + prefix_w + text_w(widest, 12.0 * lab) * 1.06 + 14.0);
    // (round 8) every leaf label fits by the conservative width too (o/p/b/d-heavy names drew wider than estimated)
    if !diagonal {
        for l in &names { w = w.max(tree_w + 8.0 + safe_w(l, 12.0 * lab).max(name_w(l, 12.0 * lab)) + 6.0); }
    }
    // (round 8 major) the order line is one Latin `<text>` only when every name is Latin; otherwise one name per row
    let latin_line = all_latin(&names);
    let rows = if latin_line { Vec::new() } else { order_rows(&names) };
    let num_w = rows.iter().map(|r| text_w(&r.0, 12.0 * lab)).fold(0.0f64, f64::max);
    let row_x = 24.0 + 12.0 * lab + num_w + 6.0 * lab;
    for (_, name) in &rows { w = w.max(row_x + safe_w(name, 12.0 * lab).max(text_w(name, 12.0 * lab) * 1.06).max(name_w(name, 12.0 * lab)) + 14.0); }
    let h = if diagonal { top + width * geometry_scale + stem_width + 40.0 * lab }
        else { top + tree_height * geometry_scale + 40.0 * lab };
    // (round 2) the text under the picture wraps to the CANVAS, not to a fixed character count; (round 5) to its width.
    let leaf_max = (w - 24.0 - prefix_w - 12.0).max(40.0);
    let err_max = (w - 48.0).max(60.0);
    // (round 8 minor) a Latin line that the estimate under-measures still fits: the canvas grows to its safe width
    let order_lines = if latin_line { leaf_order(&names, leaf_max, 12.0 * lab) } else { Vec::new() };
    for (i, line) in order_lines.iter().enumerate() {
        let x = if i == 0 { 24.0 + safe_w("Left to right: ", 12.0 * lab) } else { 24.0 + prefix_w };
        w = w.max(x + safe_w(line, 12.0 * lab) + 6.0);
    }
    let below = match &node {
        Ok(_) if !latin_line => 1 + rows.len(),
        Ok(_) => order_lines.len().max(1),
        Err(e) => wrap_w(e, err_max, 13.0 * lab).len() + if too_long { 0 } else { wrap_w(NO_TREE, err_max, 12.0 * lab).len() },
    };
    let title_size = 17.0 * lab;
    let title_lines = caption_lines(chart_title, w - 48.0, title_size);
    let title_height = if title_lines.is_empty() { 0.0 } else { (22.0 * title_lines.len() as f64 + 8.0) * lab };
    let key_size = 11.0 * lab;
    let key_start = h + if latin_line && order_lines.is_empty() { 28.0 * lab }
        else { (24.0 + 17.0 * below as f64) * lab };
    let mut key_svg = String::new();
    let mut key_rows = 0;
    for (number, text) in answers {
        let indent = if number.is_empty() { 0.0 } else { 28.0 * lab };
        for (i, line) in caption_lines(&text, w - 48.0 - indent, key_size).iter().enumerate() {
            let y = key_start + 16.0 * key_rows as f64 * lab;
            if number.is_empty() {
                key_svg.push_str(&label_el(w / 2.0, y, key_size, "middle", ink, line, false));
            } else {
                if i == 0 {
                    key_svg.push_str(&text_el(24.0 + indent - 6.0 * lab, y, key_size, "end", ink, &number));
                }
                key_svg.push_str(&label_el(24.0 + indent, y, key_size, "start", ink, line, false));
            }
            key_rows += 1;
        }
    }
    let footer_height = h + (14.0 + below as f64 * 18.0).max(62.0) * lab;
    let chart_height = if key_rows == 0 { footer_height }
        else { footer_height.max(key_start + (16.0 * key_rows as f64 + 8.0) * lab) };
    let mut d = Doc::new(w, chart_height + title_height);
    let accessible_title = if chart_title.is_empty() { "Cladogram" } else { chart_title };
    let description = if blank_taxa {
        "A branching tree with a writing line for each taxon"
    } else if blank_index.is_some() {
        "A branching tree with one blank taxon name"
    } else {
        "A branching tree of the names typed, with the leaves in the order they were written"
    };
    if node_forks.is_empty() {
        d.describe(accessible_title, description);
    } else {
        d.describe(accessible_title, &format!("{description}. Branching points numbered from the root."));
    }
    if title_height > 0.0 {
        for (i, line) in title_lines.iter().enumerate() {
            d.raw(&label_el(w / 2.0, (22.0 + 22.0 * i as f64) * lab, title_size, "middle", ink, line, false));
        }
        d.raw(&format!(r#"<g transform="translate(0 {title_height:.2})">"#));
    }

    match &node {
        Ok(_) => {
            let placed = placed.as_ref().expect("a parsed tree has a placement");
            let px = |x: usize| left + x as f64 * step_x * geometry_scale;
            let py = |y: f64| top + y * LEAF_GAP * lab * geometry_scale;
            let position = |x, y| {
                let (x, y) = fork_position(&forks, x, y, step_x);
                if diagonal {
                    let (x, y) = orient((x, y * row_gap), width);
                    (left + x * geometry_scale, top + y * geometry_scale)
                } else {
                    (left + x * geometry_scale, py(y))
                }
            };
            let tip_label = |x, y| {
                let (lx, ly) = position(x, y);
                if diagonal { (lx, ly - 8.0 * lab, "middle") }
                else { (lx + 8.0, ly + 4.5 * lab, "start") }
            };
            let edge_segment = |(x0, y0, x1, y1)| {
                position_segment((x0, if slanted { y0 } else { y1 }, x1, y1), position)
            };
            // The rectangular branch runs along the child's row from the parent's bar.
            let mut segs = Vec::new();
            for &edge in &placed.edges {
                let segment = edge_segment(edge);
                d.line(segment.0, segment.1, segment.2, segment.3, branch, 2.0);
                segs.push(segment);
            }
            // the vertical bar at each branching point, joining its first and last child
            if !slanted {
                for (x, first, last) in &placed.bars {
                    if last > first { d.line(px(*x), py(*first), px(*x), py(*last), branch, 2.0); }
                }
            }
            // a labelled ancestor, just above its branching point and clear of the bar
            if clade_traits && !slanted {
                segs.extend(placed.bars.iter().map(|&(x, first, last)| (px(x), py(first), px(x), py(last))));
            }
            let mut root_trait_box = None;
            if stem_width > 0.0 {
                let root_y = placed.bars.last().map_or(0.0, |&(_, a, b)| (a + b) / 2.0);
                let (rx, ry) = position(0, root_y);
                let stem = if diagonal { (rx, ry + stem_width, rx, ry) } else { (rx - stem_width, ry, rx, ry) };
                let center = midpoint(stem);
                d.line(stem.0, stem.1, stem.2, stem.3, branch, 2.0);
                segs.push(stem);
                if root_tick {
                    let tick = trait_tick(center, if diagonal { (0.0, 1.0) } else { (1.0, 0.0) }, tick_radius);
                    d.line(tick.0, tick.1, tick.2, tick.3, ink, 2.0);
                    segs.push(tick);
                }
                if !root_trait.is_empty() {
                    let size = root_trait_size;
                    let (lx, baseline, anchor) = if diagonal {
                        (center.0 + tick_radius + 4.0 * lab, center.1 + size * 0.3, "start")
                    } else {
                        (center.0, ry + tick_radius + size, "middle")
                    };
                    d.raw(&label_el(lx, baseline, size, anchor, ink, root_trait, false));
                    let start = if diagonal { lx } else { lx - root_trait_w / 2.0 };
                    root_trait_box = Some((start, start + root_trait_w, baseline - size * 0.8, baseline + size * 0.25));
                }
            }
            let mut trait_anchors = Vec::new();
            if clade_traits {
                for (_, x, y) in &placed.nodes {
                    let Some((i, &edge)) = placed.edges.iter().enumerate().find(|&(_, &(_, _, cx, cy))| cx == *x && cy == *y) else {
                        continue;
                    };
                    let segment = edge_segment(edge);
                    let planned = slanted_traits.as_ref().and_then(|labels| labels[i]);
                    let (mx, my) = planned.map_or_else(|| midpoint(segment), |((x, y), _)| (left + x, top + y));
                    let (x0, y0, x1, y1) = segment;
                    let (dx, dy) = (x1 - x0, y1 - y0);
                    let length = dx.hypot(dy);
                    let tick = trait_tick((mx, my), (dx / length, dy / length), tick_radius);
                    d.line(tick.0, tick.1, tick.2, tick.3, ink, 2.0);
                    segs.push(tick);
                    trait_anchors.push((*x, *y, mx, my, (dx / length, dy / length), planned.map(|(_, (x, y))| (left + x, top + y))));
                }
            }
            // the boxes an ancestor label must not overprint: every leaf label, then each ancestor label as it is placed
            let mut taken: Vec<(f64, f64, f64, f64)> = placed
                .leaves
                .iter()
                .enumerate()
                .map(|(index, (label, x, y))| {
                    let (lx, ly, _) = tip_label(*x, *y);
                    let width = if blank_at(index) { taxon_line } else if diagonal {
                        name_w(label, 12.0 * lab).max(real_w(label, 12.0 * lab))
                    } else { name_w(label, 12.0 * lab) };
                    let start = if diagonal { lx - width / 2.0 } else { lx };
                    (start, start + width, ly - 12.0 * lab * 0.8, ly + 12.0 * lab * 0.25)
                })
                .collect();
            taken.extend(root_trait_box);
            taken.extend(node_forks.iter().map(|&(x, y)| node_box(position(x, y))));
            for (label, x, y) in &placed.nodes {
                if label.is_empty() { continue; }
                let trait_anchor = trait_anchors.iter().find(|(cx, cy, _, _, _, _)| cx == x && cy == y);
                if let Some(&(_, _, _, _, _, Some((lx, ly)))) = trait_anchor {
                    let size = 11.0 * lab;
                    let half_width = ancestor_width(label) / 2.0;
                    taken.push((lx - half_width, lx + half_width, ly - 0.8 * size, ly + 0.25 * size));
                    d.raw(&label_el(lx, ly, size, "middle", ink, label, true));
                    continue;
                }
                if !slanted && trait_anchor.is_none() {
                    let mut clearance = if *x == 0 && root_tick {
                        tick_radius + root_trait_size * 0.25 + 2.0
                    } else {
                        5.0
                    };
                    if node_forks.contains(&(*x, *y)) {
                        clearance = clearance.max(node_radius + 0.25 * root_trait_size + 2.0);
                    }
                    d.raw(&label_el(px(*x) - 5.0, py(*y) - clearance, 11.0 * lab, "end", ink, label, false));
                    continue;
                }
                // (round 8 major) In the slanted shape the parent's diagonal reaches a lower child's fork through the
                // spot above-left of it, and struck the label through ("Others"). The label goes on the side the
                // diagonal does not come from (above-left, or below-left), the one its branches cross least, and it is
                // haloed so a line that still grazes it does not strike it through.
                // (round 9 major) Only its own incoming diagonal was considered, and the least-bad spot was taken
                // even when it was struck: a SIBLING's diagonal ran through "Hominini" and "Primates and others". The
                // label is now tested against every branch of the placed tree, and against the labels already
                // drawn, over a wider set of places (both sides, above and below, further out, centred on the fork,
                // and to its right); the nearest place no branch crosses wins, and only when there is none, the one
                // crossed least.
                let size = 11.0 * lab;
                let lw = ancestor_width(label);
                let (fx, fy) = trait_anchor.map_or_else(|| position(*x, *y), |&(_, _, tx, ty, _, _)| (tx, ty));
                let from_above = placed.edges.iter().any(|(x0, y0, x1, y1)| *x1 == *x && *y1 == *y && position(*x0, *y0).1 < position(*x, *y).1);
                let gap = if trait_anchor.is_some() { 7.0 * lab } else { 5.0 };
                let above = fy - gap;
                let below = fy + gap + size * 0.75;
                let (start_x, start_anchor) = if trait_anchor.is_some() { (fx, "middle") } else { (fx - 5.0, "end") };
                let mut cands: Vec<(f64, f64, &str)> = vec![(start_x, above, start_anchor), (start_x, below, start_anchor)];
                if slanted && from_above { cands.swap(0, 1); }
                cands.push((fx - 5.0, above - 8.0 * lab, "end"));
                cands.push((fx - 5.0, below + 8.0 * lab, "end"));
                for k in 1..=3 {
                    let dy = (8.0 + 8.0 * k as f64) * lab;
                    for dx in [0.0, 12.0 * k as f64] {
                        cands.push((fx - 5.0 - dx, above - dy + 8.0 * lab, "end"));
                        cands.push((fx - 5.0 - dx, below + dy - 8.0 * lab, "end"));
                    }
                }
                for dx in [12.0, 24.0, 36.0, 48.0] {
                    cands.push((fx - 5.0 - dx, above, "end"));
                    cands.push((fx - 5.0 - dx, below, "end"));
                }
                for dy in [0.0, 8.0 * lab, 16.0 * lab, 24.0 * lab] {
                    cands.push((fx, above - dy, "middle"));
                    cands.push((fx, below + dy, "middle"));
                    cands.push((fx + 5.0, above - dy, "start"));
                    cands.push((fx + 5.0, below + dy, "start"));
                }
                if slanted && let Some(&(_, _, _, _, (dx, dy), _)) = trait_anchor {
                    let extent = dy.abs() * (lw / 2.0 + 1.0) + dx.abs() * size * 0.525;
                    for side in [-1.0, 1.0] {
                        let offset = (extent + tick_radius + 2.0) * side;
                        cands.push((fx - offset * dy, fy + offset * dx + size * 0.275, "middle"));
                    }
                    for forward in [0.0, 12.0, 24.0, 40.0, 64.0, 96.0, 128.0] {
                        for side in [-1.0, 1.0] {
                            let offset = (extent + 1.5 * lab) * side;
                            let lx = fx + forward * lab * dx - offset * dy;
                            let ly = fy + forward * lab * dy + offset * dx + size * 0.275;
                            cands.push((lx, ly, "middle"));
                        }
                    }
                }
                let bx = |(lx, ly, an): (f64, f64, &str)| {
                    let l = match an { "end" => lx - lw, "middle" => lx - lw / 2.0, _ => lx };
                    (l - 1.0, l + lw + 1.0, ly - size * 0.8, ly + size * 0.25)
                };
                // the round-8 places first, in their order; the rest nearest the fork first, so a clean place hugging
                // the fork wins over one further down that only happens to be clean too
                let dist = |c: &(f64, f64, &str)| {
                    let b = bx(*c);
                    let dx = (b.0 - fx).max(fx - b.1).max(0.0);
                    let dy = (b.2 - fy).max(fy - b.3).max(0.0);
                    (dx * dx + dy * dy).sqrt()
                };
                cands[4..].sort_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap_or(std::cmp::Ordering::Equal));
                let clear_of = |b: (f64, f64, f64, f64), o: &(f64, f64, f64, f64)| b.1 <= o.0 || o.1 <= b.0 || b.3 <= o.2 || o.3 <= b.2;
                let usable = |c: (f64, f64, &str)| {
                    let b = bx(c);
                    if b.0 < 2.0 || b.1 > w - 2.0 || b.2 < 2.0 || !taken.iter().all(|o| clear_of(b, o)) {
                        return false;
                    }
                    // A clear patch beyond an unrelated branch can make the
                    // label look like it belongs to that branch instead.
                    !slanted || trait_anchor.is_none() || !segs.iter().any(|&segment| {
                        distance_to_segment((fx, fy), segment) > 0.01
                            && branches_cross((fx, fy, (b.0 + b.1) / 2.0, (b.2 + b.3) / 2.0), segment)
                    })
                };
                let cost = |c: (f64, f64, &str)| { let b = bx(c); segs.iter().map(|sg| seg_in_box(*sg, b)).sum::<f64>() };
                let best = cands.iter().copied().find(|c| usable(*c) && cost(*c) == 0.0).unwrap_or_else(|| {
                    let pool: Vec<(f64, f64, &str)> = { let u: Vec<_> = cands.iter().copied().filter(|c| usable(*c)).collect(); if u.is_empty() { cands.clone() } else { u } };
                    pool.iter().copied().fold(pool[0], |a, c| if cost(c) < cost(a) { c } else { a })
                });
                taken.push(bx(best));
                d.raw(&label_el(best.0, best.1, size, best.2, ink, label, true));
            }
            for (i, &(x, y)) in node_forks.iter().enumerate() {
                let (x, y) = position(x, y);
                d.circle(x, y, node_radius, "#ffffff", ink, 1.25);
                d.raw(&text_el(x, y + 3.2 * lab, 10.0 * lab, "middle", ink, &(i + 1).to_string()));
            }
            for (index, (label, x, y)) in placed.leaves.iter().enumerate() {
                let (lx, ly, anchor) = tip_label(*x, *y);
                if blank_at(index) {
                    let start = if diagonal { lx - taxon_line / 2.0 } else { lx };
                    d.line(start, ly, start + taxon_line, ly, ink, 1.2);
                } else {
                    d.raw(&label_el(lx, ly, 12.0 * lab, anchor, leaf_col, label, false));
                }
            }
        }
        Err(e) => {
            // (round 6 minor) a tree cut at the shared cap never reached the parser: say it is too long, not that a
            // bracket is unclosed
            let head = if too_long { "The tree is too long:" } else { "The tree could not be read:" };
            d.raw(&text_el(24.0, 46.0, 13.0 * lab, "start", if print { "#555555" } else { ERR }, head));
            let mut y = 70.0 * lab;
            for line in wrap_w(e, err_max, 13.0 * lab) {
                d.raw(&text_el(24.0, y, 13.0 * lab, "start", ink, &line));
                y += 18.0 * lab;
            }
            // (round 2) after the reason, not at a fixed row it used to overprint; (round 4) wrapped like the reason,
            // which at Large ran off the 360 px canvas
            if !too_long {
                let mut ny = y + 8.0 * lab;
                for line in wrap_w(NO_TREE, err_max, 12.0 * lab) {
                    d.raw(&text_el(24.0, ny, 12.0 * lab, "start", ink, &line));
                    ny += 15.0 * lab;
                }
            }
        }
    }

    // what the text was read as: the leaves, so a typo is visible without counting brackets
    let y = h + 8.0 * lab;
    if node.is_ok() {
        if let Some(count) = &count_text {
            d.raw(&text_el(24.0, y, 12.0 * lab, "start", ink, count));
        }
        if latin_line {
            for (i, line) in order_lines.iter().enumerate() {
                // (round 3) the continuation lines are indented by x, not by leading spaces: SVG collapses those, so
                // the line used to start hard against the left margin
                let (x, text) = if i == 0 { (24.0, format!("Left to right: {line}")) } else { (24.0 + prefix_w, line.clone()) };
                d.raw(&text_el(x, y + (15.0 + i as f64 * 17.0) * lab, 12.0 * lab, "start", ink, &text));
            }
        } else {
            // (round 8 majors 2 and 4) A name that is not Latin is never set in the Latin prefix's element (an Arabic
            // name printed as tofu, an RTL pair reordered) and no run is placed at an estimated cumulative x (runs
            // overlapped or left holes, a comma vanished at a wrap). "Left to right:" is its own element, then each
            // name is its own element on its own numbered row, drawn exactly as its leaf is.
            d.raw(&text_el(24.0, y + 15.0 * lab, 12.0 * lab, "start", ink, "Left to right:"));
            let num_x = 24.0 + 12.0 * lab + num_w;
            for (i, (num, name)) in rows.iter().enumerate() {
                let yy = y + (15.0 + (i + 1) as f64 * 17.0) * lab;
                if !num.is_empty() { d.raw(&text_el(num_x, yy, 12.0 * lab, "end", ink, num)); }
                d.raw(&label_el(if num.is_empty() { 24.0 + 12.0 * lab } else { row_x }, yy, 12.0 * lab, "start", ink, name, false));
            }
        }
    }

    d.raw(&key_svg);
    if title_height > 0.0 { d.raw("</g>"); }
    d.finish()
}

pub fn classics() -> Vec<Example> {
    [
        (
            "Vertebrate lineages",
            "(Lamprey, (Skate, (Salmon, (Salamander, (Turtle, Mouse)Amniotic membranes)Limbs with digits)Bony skeleton)Jaws)",
            "Vertebral elements",
        ),
        (
            "Land plant lineages",
            "(Moss, (Clubmoss, (Fern, (Pine, (Lily)Flowers)Seeds)Megaphylls)Vascular tissue)",
            "Protected embryos",
        ),
        (
            "Ape lineages",
            "(Gibbon, (Orangutan, (Gorilla, (Chimpanzee, Human))))",
            "No external tail",
        ),
        (
            "Taxa A–F with numbered traits",
            "(A, (B, (C, (D, (E, F)5)4)3)2)",
            "1",
        ),
    ]
    .into_iter()
    .map(|(name, tree, root)| Example {
        name,
        params: vec![
            ("tree", Value::S(tree.into())),
            ("root_trait", Value::S(root.into())),
            ("clade_traits", Value::B(true)),
        ],
    })
    .collect()
}

pub fn examples(id: &str) -> Option<Vec<Example>> {
    if id != ID { return None; }
    let s = |k: &'static str, v: &str| (k, Value::S(v.to_string()));
    Some(vec![
        Example { name: "The great apes", params: vec![s("tree", "(((Human, Chimp), Gorilla), Orangutan)")] },
        Example { name: "A slanted tree of vertebrates", params: vec![s("tree", "(((Lizard, Bird), (Frog, Fish)), Lamprey)"), s("shape", "slanted")] },
        Example { name: "One ancestor, four descendants", params: vec![s("tree", "(Red, Blue, Green, Yellow)")] },
        Example { name: "A labelled ancestor", params: vec![s("tree", "((Human, Chimp)Great apes, Gorilla)")] },
        Example { name: "The same tree typed with a semicolon", params: vec![s("tree", "((A, B), (C, D));")] },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> FigureDef { registry().into_iter().find(|d| d.id == ID).unwrap() }
    fn with(list: &[(&'static str, Value)]) -> Params {
        let d = def();
        let mut p = Params::defaults(&(d.params)());
        for (k, v) in list { p.0.insert(k.to_string(), v.clone()); }
        p.normalize(&(d.params)(), false);
        p
    }
    fn s(k: &'static str, v: &str) -> (&'static str, Value) { (k, Value::S(v.to_string())) }
    fn render_of(list: &[(&'static str, Value)]) -> String { (def().render)(&with(list)) }

    fn texts(svg: &str) -> String {
        let mut out = String::new();
        let mut rest = svg;
        while let Some(i) = rest.find("<text") {
            rest = &rest[i..];
            let Some(j) = rest.find('>') else { break };
            let body = &rest[j + 1..];
            let Some(k) = body.find("</text>") else { break };
            if !out.is_empty() { out.push('\n'); }
            out.push_str(&body[..k]);
            rest = &body[k..];
        }
        out
    }

    /// Every drawn segment as (x1, y1, x2, y2).
    fn lines(svg: &str) -> Vec<(f64, f64, f64, f64)> {
        svg.split("<line ").skip(1).map(|part| {
            let num = |k: &str| -> f64 {
                let at = part.find(&format!("{k}=\"")).expect("attribute") + k.len() + 2;
                part[at..].split('"').next().unwrap().parse().unwrap()
            };
            (num("x1"), num("y1"), num("x2"), num("y2"))
        }).collect()
    }

    #[test]
    fn taxon_writing_lines_replace_names_without_hiding_traits() {
        let tree = "((Lamprey, 日本語)Paired organs, Ray)";
        for shape in ["rectangular", "slanted", "diagonal"] {
            let svg = render_of(&[
                s("tree", tree), s("shape", shape), s("taxon_labels", "Blank lines"),
                s("root_trait", "Shared stem trait"), ("clade_traits", Value::B(true)),
            ]);
            for text in ["Lamprey", "日本語", "Ray", "Left to right"] {
                assert!(!svg.contains(text), "{shape}: {text}");
            }
            for text in ["Paired organs", "Shared stem trait", "3 leaves"] {
                assert!(svg.contains(text), "{shape}: {text}");
            }
            let segments = lines(&svg);
            let (branches, blanks) = segments.split_at(segments.len() - 3);
            for &(x0, y0, x1, y1) in blanks {
                assert!((x1 - x0 - 64.0).abs() < 0.02 && y0 == y1 && x1 < canvas_w(&svg));
                let expected_tip = if shape == "diagonal" { ((x0 + x1) / 2.0, y0 + 8.0) }
                    else { (x0 - 8.0, y0 - 4.5) };
                assert!(branches.iter().any(|&(_, _, x, y)| {
                    (x - expected_tip.0).abs() < 0.02 && (y - expected_tip.1).abs() < 0.02
                }), "{shape}: no branch ends at {expected_tip:?}");
            }
        }
    }

    #[test]
    fn a_single_taxon_is_blanked_in_the_tree_and_its_order_list() {
        let tree = "((Lancelet, 日本語)Paired organs, Frog, Рай)";
        for shape in ["rectangular", "slanted", "diagonal"] {
            let svg = render_of(&[
                s("tree", tree), s("shape", shape), ("blank_taxon", Value::I(2)),
            ]);
            assert!(!svg.contains("日本語"), "{shape}");
            for shown in ["Lancelet", "Frog", "Рай", "Paired organs", "Left to right", "(blank)"] {
                assert!(svg.contains(shown), "{shape}: {shown}");
            }
            let segments = lines(&svg);
            let &(x0, y0, x1, y1) = segments.last().unwrap();
            assert!((x1 - x0 - 64.0).abs() < 0.02 && y0 == y1 && x1 < canvas_w(&svg));
            let placed = place(&parse(tree).unwrap());
            let (_, depth, row) = placed.leaves[1];
            let edge = placed.edges.iter().position(|&(_, _, x, y)| (x, y) == (depth, row)).unwrap();
            let (_, _, tip_x, tip_y) = segments[edge];
            if shape == "diagonal" {
                assert!((tip_x - (x0 + x1) / 2.0).abs() < 0.02 && (tip_y - y0 - 8.0).abs() < 0.02);
            } else {
                assert!((x0 - tip_x - 8.0).abs() < 0.02 && (y0 - tip_y - 4.5).abs() < 0.02);
            }
        }
    }

    #[test]
    fn any_taxon_can_be_selected_and_all_blanks_take_precedence() {
        let names: Vec<_> = (1..=16).map(|i| format!("Leaf{i:02}")).collect();
        let tree = format!("({})", names.join(", "));
        let options = taxon_names(&with(&[s("tree", &tree)]));
        assert_eq!(options, names);
        for (i, name) in options.iter().enumerate() {
            let svg = render_of(&[s("tree", &tree), ("blank_taxon", Value::I((i + 1) as i64))]);
            assert!(!svg.contains(name), "{name}");
            assert!(options.iter().enumerate().all(|(j, other)| i == j || svg.contains(other)));
        }
        let all = [s("tree", &tree), s("taxon_labels", "Blank lines")];
        let mut both = all.to_vec();
        both.push(("blank_taxon", Value::I(2)));
        assert_eq!(render_of(&all), render_of(&both));
    }

    #[test]
    fn trait_mark_modes_keep_names_blanks_ticks_and_the_root_stem_distinct() {
        let tree = "((Skate, Salmon)Skeleton, ((Turtle, Mouse)Amnion, Salamander)Limbs)Crown";
        let placed = place(&parse(tree).unwrap());
        let ordered: Vec<_> = trait_order(&placed).into_iter().map(|i| placed.nodes[i].0.as_str()).collect();
        assert_eq!(ordered, ["Skeleton", "Limbs", "Amnion"]);
        let traits = ["Vertebrae", "Skeleton", "Limbs", "Amnion"];
        for shape in ["rectangular", "slanted", "diagonal"] {
            let mode = |value| render_of(&[
                s("tree", tree), s("shape", shape), s("root_trait", "Vertebrae"),
                s("trait_marks", value), ("clade_traits", Value::B(true)),
            ]);
            let off = mode("Off");
            let branch_count = placed.edges.len() + 1
                + if shape == "rectangular" { placed.bars.len() } else { 0 };
            assert_eq!(lines(&off).len(), branch_count, "{shape}: bare tree and root stem");
            for choice in ["Names", "Blank lines", "Ticks only", "Off"] {
                let svg = mode(choice);
                let expected_ticks = if choice == "Off" { 0 } else { traits.len() };
                assert_eq!(lines(&svg).len(), branch_count + expected_ticks, "{shape}: {choice}");
                for (i, name) in traits.iter().enumerate() {
                    assert_eq!(svg.contains(name), choice == "Names", "{shape}: {choice}, {name}");
                    assert_eq!(svg.contains(&trait_blank(i + 1)), choice == "Blank lines", "{shape}: {choice}, {i}");
                }
                assert!(svg.contains("Crown") && svg.contains("Salamander"), "{shape}: {choice}");
            }
        }
    }

    #[test]
    fn hiding_trait_marks_keeps_slanted_unary_branches_straight() {
        let tree = "(A, (B)Trait, C, D, E, F, G, H, I, J, K, L, M, N, O, P)";
        let svg = render_of(&[
            s("tree", tree), s("shape", "slanted"), s("trait_marks", "Off"),
            ("clade_traits", Value::B(true)),
        ]);
        let branches = lines(&svg);
        assert_eq!(branches.len(), place(&parse(tree).unwrap()).edges.len());
        let (ax, ay, bx, by) = branches[2];
        let (_, _, cx, cy) = branches[0];
        assert!(((bx - ax) * (cy - by) - (by - ay) * (cx - bx)).abs() < 5.0);
        assert!(branches.iter().enumerate().all(|(i, &edge)| {
            branches[..i].iter().all(|&other| !branches_cross(edge, other))
        }));
    }

    fn node_circles(svg: &str) -> Vec<(f64, f64, f64)> {
        svg.split("<circle ").skip(1).map(|part| {
            let attr = |key: &str| {
                let (_, tail) = part.split_once(&format!("{key}=\"")).unwrap();
                tail.split('"').next().unwrap().parse::<f64>().unwrap()
            };
            (attr("cx"), attr("cy"), attr("r"))
        }).collect()
    }

    #[test]
    fn only_real_forks_are_numbered_root_first_in_each_shape() {
        let tree = "((A, (B)Terminal trait)Left group, (C, D)Right group)Ancestor";
        for shape in ["rectangular", "slanted", "diagonal"] {
            let svg = render_of(&[
                s("tree", tree), s("shape", shape), ("number_nodes", Value::B(true)),
                s("root_trait", "Common trait"), ("clade_traits", Value::B(true)),
            ]);
            let circles = node_circles(&svg);
            assert_eq!(circles.len(), 3, "{shape}: a one-child group is not a split");
            let (rx, ry, _) = circles[0];
            let before_root = |&(x, y, _): &(f64, f64, f64)| if shape == "diagonal" { y < ry } else { x > rx };
            assert!(circles[1..].iter().all(before_root), "{shape}: root is numbered first");
            let segments = lines(&svg);
            let labels = boxes(&svg);
            for (i, &(x, y, r)) in circles.iter().enumerate() {
                assert!(labels.iter().any(|&(lx, ly, _, _, ref text)| {
                    (lx - x).abs() < 0.02 && (ly - y - 3.2).abs() < 0.02 && text == &(i + 1).to_string()
                }));
                let fork = segments.iter().any(|&(x0, y0, x1, y1)| {
                    if shape == "rectangular" {
                        x == x0 && x0 == x1 && ((y0 + y1) / 2.0 - y).abs() < 0.02
                    } else {
                        (x0 - x).abs() < 0.02 && (y0 - y).abs() < 0.02
                    }
                });
                assert!(fork, "{shape}: node {} is centred on its fork", i + 1);
                let ticks = segments.iter().filter(|&&(a, b, c, d)| ((a - c).hypot(b - d) - 10.0).abs() < 0.02);
                assert!(ticks.clone().count() >= 4, "{shape}: all traits remain marked");
                assert!(ticks.into_iter().all(|&tick| distance_to_segment((x, y), tick) > r + 1.0));
            }
        }
    }

    #[test]
    fn slanted_node_number_leaves_an_unrelated_tip_branch_clear() {
        let tree = "(A,B,C,(D,E),F)";
        let placed = place(&parse(tree).unwrap());
        let (_, depth, row) = placed.leaves.last().unwrap();
        let tip_edge = placed.edges.iter().position(|&(_, _, x, y)| (x, y) == (*depth, *row)).unwrap();
        let svg = render_of(&[s("tree", tree), s("shape", "slanted"), ("number_nodes", Value::B(true))]);
        let branches = lines(&svg);
        let (x, y, radius) = node_circles(&svg)[1];
        assert_eq!(branches.len(), placed.edges.len());
        assert!(distance_to_segment((x, y), branches[tip_edge]) > radius + 1.6);
    }

    #[test]
    fn chart_title_wraps_above_the_tree_and_leaves_the_blank_default_unchanged() {
        let long_title = "W".repeat(480);
        for shape in ["rectangular", "slanted", "diagonal"] {
            let plain = render_of(&[s("shape", shape)]);
            assert_eq!(plain, render_of(&[s("shape", shape), s("chart_title", "   ")]));
            let titled = render_of(&[s("shape", shape), s("chart_title", &long_title)]);
            let (heading, diagram) = titled.split_once(r#"<g transform="translate(0 "#).expect("heading reserves space");
            let offset = diagram.split('"').next().unwrap().trim_end_matches(')').parse::<f64>().unwrap();
            let headings = boxes(heading);
            assert!(headings.len() > 1);
            let max_x = canvas_w(&titled);
            let mut reassembled = String::new();
            for (x, y, size, anchor, text) in headings {
                assert_eq!(anchor, "middle");
                assert!((x - max_x / 2.0).abs() < 0.02);
                assert!(real_w(&text, size) <= max_x - 46.0);
                assert!(y + size * 0.25 < offset);
                reassembled.push_str(&text);
            }
            assert_eq!(reassembled, long_title);
            assert_eq!(lines(&titled), lines(&plain));
        }
    }

    #[test]
    fn answer_key_lists_only_answers_with_writing_lines() {
        let tree = "((Skate, Salmon)Skeleton, ((Turtle, Mouse)Amnion, Salamander)Limbs)";
        let base = [s("tree", tree), s("root_trait", "Vertebrae"), ("clade_traits", Value::B(true))];
        let mut key = base.to_vec();
        key.push(("answer_key", Value::B(true)));
        assert_eq!(render_of(&base), render_of(&key), "no writing lines, no answer key");

        key.push(("blank_taxon", Value::I(2)));
        let single = texts(&render_of(&key));
        assert!(single.lines().any(|line| line == "Taxon answer · 2. Salmon"));
        assert!(!single.contains("Trait answers"));

        key.push(s("taxon_labels", "Blank lines"));
        key.push(s("trait_marks", "Blank lines"));
        let all = texts(&render_of(&key));
        assert!(all.contains("Taxon answers · Skate, Salmon, Turtle, Mouse, Salamander"));
        assert!(all.contains("Trait answers · 1. Vertebrae, 2. Skeleton, 3. Limbs, 4. Amnion"));

        for mode in ["Ticks only", "Off"] {
            key.pop();
            key.push(s("trait_marks", mode));
            let shown = texts(&render_of(&key));
            assert!(shown.contains("Taxon answers"));
            assert!(!shown.contains("Trait answers") && !shown.contains("Vertebrae"));
        }
    }

    #[test]
    fn a_long_answer_key_wraps_within_the_canvas() {
        let trait_name = "W".repeat(480);
        let svg = render_of(&[
            s("tree", "(A, B)"), s("root_trait", &trait_name), s("trait_marks", "Blank lines"),
            s("taxon_labels", "Blank lines"), ("answer_key", Value::B(true)),
        ]);
        let full_text = texts(&svg);
        let (_, key) = full_text.split_once("Trait answers · 1.").unwrap();
        assert_eq!(key.split_whitespace().collect::<String>(), trait_name);
        assert!(key.lines().count() > 2);
        for (x, y, size, _, text) in boxes(&svg).into_iter().filter(|b| b.4.starts_with('W')) {
            let half_width = real_w(&text, size) / 2.0;
            assert!(x - half_width > 2.0 && x + half_width < canvas_w(&svg) - 2.0);
            assert!(y + size < canvas_h(&svg));
        }
    }

    #[test]
    fn right_to_left_answers_keep_their_tip_and_trait_numbers() {
        for names in [["ألف", "باء", "جيم", "Delta"], ["אחד", "שתיים", "שלוש", "Delta"]] {
            let tree = format!("({})", names.join(", "));
            let svg = render_of(&[
                s("tree", &tree), s("shape", "diagonal"), s("taxon_labels", "Blank lines"),
                ("answer_key", Value::B(true)),
            ]);
            let labels = boxes(&svg);
            let mut last_y = 0.0;
            for (i, name) in names.iter().enumerate() {
                let (x, y, _, _, _) = labels.iter().find(|label| label.4 == *name).unwrap();
                assert!(*y > last_y);
                assert!(labels.iter().any(|label| label.0 < *x && label.1 == *y && label.4 == format!("{}.", i + 1)));
                last_y = *y;
            }
        }
        let svg = render_of(&[
            s("tree", "((A, B)ثانية, C)"), s("root_trait", "أولى"), s("trait_marks", "Blank lines"),
            ("answer_key", Value::B(true)), ("clade_traits", Value::B(true)),
        ]);
        let labels = boxes(&svg);
        let root = labels.iter().find(|label| label.4 == "أولى").unwrap();
        let clade = labels.iter().find(|label| label.4 == "ثانية").unwrap();
        assert!(root.1 < clade.1);
        assert!(labels.iter().any(|label| label.0 < root.0 && label.1 == root.1 && label.4 == "1."));
        assert!(labels.iter().any(|label| label.0 < clade.0 && label.1 == clade.1 && label.4 == "2."));
    }

    #[test]
    fn a_wide_ancestor_label_fits_in_the_diagonal_canvas() {
        let label = "W".repeat(48);
        let svg = render_of(&[s("tree", &format!("(A, B){label}")), s("shape", "diagonal")]);
        let (x, _, size, anchor, _) = ancestor_texts(&svg).into_iter()
            .find(|(_, _, _, _, text)| text == &label).expect("ancestor label");
        let width = real_w(&label, size).max(name_w(&label, size));
        let start = match anchor.as_str() {
            "middle" => x - width / 2.0,
            "end" => x - width,
            _ => x,
        };
        assert!(start >= 2.0 && start + width <= canvas_w(&svg) - 2.0);
    }

    #[test]
    fn diagonal_tips_share_a_top_row_above_the_root() {
        let tree = "(A, (B, (C, (D, E)))Clade trait, F)";
        let svg = render_of(&[
            s("tree", tree), s("shape", "diagonal"), s("root_trait", "Shared ancestry"),
            ("clade_traits", Value::B(true)),
        ]);
        let tips: Vec<_> = boxes(&svg).into_iter()
            .filter(|(_, _, _, _, text)| text.len() == 1 && "ABCDEF".contains(text.as_str()))
            .collect();
        assert_eq!(tips.iter().map(|tip| tip.4.as_str()).collect::<Vec<_>>(), ["A", "B", "C", "D", "E", "F"]);
        assert!(tips.windows(2).all(|pair| pair[0].0 < pair[1].0 && pair[0].1 == pair[1].1));
        assert!(tips.iter().all(|tip| tip.3 == "middle"));
        let segments = lines(&svg);
        let edge_count = place(&parse(tree).unwrap()).edges.len();
        let branches = &segments[..edge_count];
        assert!(branches.iter().all(|&(x0, y0, x1, y1)| y0 > y1 && y1 > tips[0].1 && (x0, y0) != (x1, y1)));
        assert!(branches.iter().enumerate().all(|(i, &edge)| branches[..i].iter().all(|&other| !branches_cross(edge, other))));
        let (sx, sy, ex, ey) = segments[edge_count];
        assert!(sx == ex && sy > ey);
        assert!(branches.iter().any(|&(x, y, _, _)| x == ex && y == ey));
    }

    #[test]
    fn a_wide_root_trait_fits_on_its_stem() {
        let trait_name = format!("Shared ancestry {}", "@".repeat(25));
        let svg = render_of(&[s("tree", "(A, B)"), s("root_trait", &trait_name)]);
        let segments = lines(&svg);
        let (start, _, end, _) = segments[segments.len() - 2];
        assert!(end - start > real_w(&trait_name, 11.0) + 20.0);
    }

    #[test]
    fn a_root_tick_clears_a_rectangular_ancestor_label() {
        let svg = render_of(&[s("tree", "(A, B)Crown group"), s("root_trait", "Skeleton")]);
        let (_, tick_top, _, _) = lines(&svg).last().copied().unwrap();
        let (_, y, size, _, _) = boxes(&svg).into_iter()
            .find(|(_, _, _, _, text)| text == "Crown group").expect("root ancestor label");
        assert!(y + size * 0.25 < tick_top - 1.0);
    }

    #[test]
    fn a_root_trait_marks_the_stem_before_the_first_split() {
        for shape in ["rectangular", "slanted"] {
            let input = [s("tree", "((A, B), C)Ancestor"), s("shape", shape)];
            let plain = render_of(&input);
            let mut marked_input = input.to_vec();
            marked_input.push(s("root_trait", "Shared ancestry"));
            let marked = render_of(&marked_input);
            let segments = lines(&marked);
            let (branches, stem_and_tick) = segments.split_at(segments.len() - 2);
            assert_eq!(branches.len(), lines(&plain).len());
            let (x0, y0, x1, y1) = stem_and_tick[0];
            let (tx, ty) = midpoint(stem_and_tick[1]);
            assert!(x0 < x1 && y0 == y1);
            assert!(branches.iter().any(|&edge| distance_to_segment((x1, y1), edge) < 0.02));
            assert_eq!(stem_and_tick[1].0, stem_and_tick[1].2);
            assert!((tx - (x0 + x1) / 2.0).abs() < 0.02);
            assert!((ty - y1).abs() < 0.02);
            let labels = texts(&marked);
            assert!(labels.lines().any(|line| line == "Shared ancestry"));
            assert!(labels.lines().any(|line| line == "Ancestor"));
        }
    }

    #[test]
    fn clade_traits_mark_only_the_incoming_branches() {
        for shape in ["rectangular", "slanted"] {
            let input = [s("tree", "((A, B)Clade trait, (C)Taxon trait)Ancestor"), s("shape", shape)];
            let mut traits = input.to_vec();
            traits.push(("clade_traits", Value::B(true)));
            let marked = render_of(&traits);
            let segments = lines(&marked);
            let (branches, ticks) = segments.split_at(segments.len() - 2);
            // The final two incoming branches enter the two named child groups.
            let plain = lines(&render_of(&input));
            assert_eq!(branches.len(), plain.len());
            if shape == "rectangular" { assert_eq!(branches, plain); }
            for (&(x0, y0, x1, y1), &(a0, b0, a1, b1)) in ticks.iter().zip(&branches[3..5]) {
                let (mark_x, mark_y) = (x1 - x0, y1 - y0);
                let (edge_x, edge_y) = (a1 - a0, b1 - b0);
                let cos = (mark_x * edge_x + mark_y * edge_y)
                    / (mark_x.hypot(mark_y) * edge_x.hypot(edge_y));
                // Compare the angle, allowing for rounded SVG coordinates.
                assert!(cos.abs() < 0.003);
                let center = midpoint((x0, y0, x1, y1));
                assert!(distance_to_segment(center, (a0, b0, a1, b1)) < 0.02);
                if shape == "rectangular" {
                    assert!((x0 + x1 - a0 - a1).abs() < 0.02);
                    assert!((y0 + y1 - b0 - b1).abs() < 0.02);
                }
            }
            let labels = texts(&marked);
            for label in ["Clade trait", "Taxon trait", "Ancestor"] {
                assert!(labels.lines().any(|line| line == label), "missing {label}");
            }
        }
    }

    #[test]
    fn slanted_marks_clear_sibling_branches_along_their_whole_stroke() {
        for tree in [
            "(A, (B, (C, (D, E)))Trait, F)",
            "(A, (B)Trait, C, D, E, F, G, H, I, J, K, L, M, N, O, P)",
            "(A, B, C, D, E, F, G, (H, I)Shared adaptation, J, K, L, M, N, O, P)",
            "(A, B, C, (D, E)Inherited wing structure, F, G, H)",
        ] {
            let svg = render_of(&[
                s("tree", tree),
                s("shape", "slanted"),
                ("clade_traits", Value::B(true)),
            ]);
            let segments = lines(&svg);
            let (&(x0, y0, x1, y1), branches) = segments.split_last().expect("trait tick");
            let original = lines(&render_of(&[s("tree", tree), s("shape", "slanted")]));
            assert_eq!(branches.len(), original.len(), "each branch must stay straight");
            assert!(branches.iter().enumerate().all(|(i, &edge)| {
                branches[..i].iter().all(|&other| !branches_cross(edge, other))
            }), "only branches meeting at their shared fork may touch in {tree}");
            if tree.contains("(B)Trait") {
                let (ax, ay, bx, by) = branches[2];
                let (_, _, cx, cy) = branches[0];
                assert!(((bx - ax) * (cy - by) - (by - ay) * (cx - bx)).abs() < 5.0,
                    "the single-child node must not turn the line to B");
            }
            let preview_scale = (731.0 / canvas_w(&svg)).min(553.0 / canvas_h(&svg));
            assert!(preview_scale * 11.0 >= 8.0, "trait text is too small in the preview for {tree}");
            // Include the two one-pixel stroke half-widths in the clearance check.
            let mark = (
                x0.min(x1) - 2.0,
                x0.max(x1) + 2.0,
                y0.min(y1) - 2.0,
                y0.max(y1) + 2.0,
            );
            let crossings = branches
                .iter()
                .filter(|&&segment| seg_in_box(segment, mark) > 0.0);
            assert_eq!(crossings.count(), 1, "the tick must mark only one branch in {tree}");
            let (lx, ly, size, anchor, label) = ancestor_texts(&svg).into_iter()
                .next().expect("trait label");
            let label_center = match anchor.as_str() {
                "start" => lx + name_w(&label, size) / 2.0,
                "end" => lx - name_w(&label, size) / 2.0,
                _ => lx,
            };
            let (mx, my) = midpoint((x0, y0, x1, y1));
            let half_width = name_w(&label, size) / 2.0;
            let label_box = (label_center - half_width, label_center + half_width, ly - size * 0.8, ly + size * 0.25);
            assert!(branches.iter().all(|&segment| seg_in_box(segment, label_box) < 0.05),
                "the trait label must not erase a branch in {tree}");
            assert!(branches.iter().all(|&segment| {
                distance_to_segment((mx, my), segment) <= 0.02
                    || !branches_cross((mx, my, label_center, ly - size * 0.275), segment)
            }), "an unrelated branch must not separate the tick from its label in {tree}");
        }
    }

    #[test]
    fn dense_slanted_trees_with_multiple_traits_fit_the_editor_preview() {
        for (tree, count) in [
            ("((A)One,(B)Two,(C)Three,(D)Four,(E)Five,(F)Six,(G)Seven,(H)Eight,(I)Nine,(J)Ten,(K)Eleven,(L)Twelve,(M)Thirteen,(N)Fourteen,(O)Fifteen,(P)Sixteen)", 16),
            ("(A,B,(C)Bony skeleton,D,E,F,G,(H)Forward-facing eyes,I,(J)Jaws,K,L,M,(N)Hair,O,P)", 4),
            ("(A,B,(C)Forward-facing eyes,(D)Hair,E,(F)Color vision,(G)Flowers,(H)Opposable thumbs,I,(J)Narrow leaves,K,(L)Lungs,M,(N)Seasonal molt,(O)Flight feathers,P)", 9),
        ] {
            let svg = render_of(&[
                s("tree", tree), s("shape", "slanted"), ("clade_traits", Value::B(true)),
            ]);
            let preview_scale = (731.0 / canvas_w(&svg)).min(553.0 / canvas_h(&svg));
            assert!(preview_scale * 11.0 >= 8.0, "trait text is too small for {tree}");
            assert_eq!(ancestor_texts(&svg).len(), count);
            let segments = lines(&svg);
            let original = place(&parse(tree).unwrap());
            assert_eq!(segments.len(), original.edges.len() + count);
            assert!(struck(&svg).iter().all(|(_, collision)| *collision < 0.05),
                "a trait label overlaps a branch in {tree}: {:?}", struck(&svg));
        }
    }

    #[test]
    fn the_parser_reads_nested_trees() {
        let n = parse("(((Human, Chimp), Gorilla), Orangutan)").unwrap();
        assert_eq!(leaves(&n), vec!["Human", "Chimp", "Gorilla", "Orangutan"]);
        assert_eq!(height(&n), 3);
        assert_eq!(leaves(&parse(" (A , B) ; ").unwrap()), vec!["A", "B"]);
        // a name after a bracket labels that ancestor
        assert_eq!(parse("((A, B)Ancestor, C)").unwrap().children[0].label, "Ancestor");
        // so is a label on the root
        assert_eq!(parse("((A, B), C)Root").unwrap().label, "Root");
        // a name may hold spaces (binomials, common names): whitespace is only skipped around brackets and commas
        assert_eq!(leaves(&parse(" (Homo sapiens, Pan troglodytes) ").unwrap()), vec!["Homo sapiens", "Pan troglodytes"]);
    }

    #[test]
    fn the_parser_refuses_malformed_trees() {
        for bad in ["(A, B", "A, B", "()", "(A,)", ")"] {
            assert!(parse(bad).is_err(), "{bad} parsed");
        }
        let t = texts(&render_of(&[s("tree", "(A, B")]));
        assert!(t.contains("could not be read"), "{t}");
        assert!(warnings(&with(&[s("tree", "(A, B")])).iter().any(|w| w.contains("never closed")), "{:?}", warnings(&with(&[s("tree", "(A, B")])));
    }

    #[test]
    fn the_layout_puts_the_leaves_in_order_and_the_root_on_the_left() {
        let n = parse("(((Human, Chimp), Gorilla), Orangutan)").unwrap();
        let placed = place(&n);
        let labels: Vec<String> = placed.leaves.iter().map(|l| l.0.clone()).collect();
        assert_eq!(labels, vec!["Human", "Chimp", "Gorilla", "Orangutan"]);
        // every leaf at the full depth, on its own row, in order
        for (i, (_, x, y)) in placed.leaves.iter().enumerate() {
            assert_eq!(*x, 3, "a leaf is not at the full depth");
            assert_eq!(*y, i as f64, "rows are not in order");
        }
        // a branch always runs from a shallower node to a deeper one
        for (x0, _, x1, _) in &placed.edges { assert!(x0 < x1, "edge goes backwards: {x0} -> {x1}"); }
        assert_eq!(placed.edges.len(), labels.len() + count_inner(&n) - 1);
        // one bar per branching point, and each starts above it ends
        assert_eq!(placed.bars.len(), count_inner(&n));
        for (_, a, b) in &placed.bars { assert!(a <= b); }
    }

    #[test]
    fn every_leaf_is_labelled() {
        for tree in ["(((Human, Chimp), Gorilla), Orangutan)", "(A, B, C, D, E, F)", "((A, B)X, (C, D)Y)"] {
            let t = texts(&render_of(&[s("tree", tree)]));
            for leaf in leaves(&parse(tree).unwrap()) { assert!(t.contains(&leaf), "{tree}: {leaf} missing"); }
        }
    }

    #[test]
    fn the_two_shapes_draw_differently() {
        let rect = render_of(&[]);
        let slant = render_of(&[s("shape", "slanted")]);
        assert_ne!(rect, slant);
        // the slanted tree draws no joining bars: it has exactly the branches, the rectangular one has the bars too
        let n = parse("(((Human, Chimp), Gorilla), Orangutan)").unwrap();
        let segs = |svg: &str| svg.matches("<line").count();
        assert_eq!(segs(&slant), placed_edges(), "the slanted tree drew more than its branches");
        assert_eq!(segs(&rect), placed_edges() + count_inner(&n), "the rectangular tree is missing its bars");
        fn placed_edges() -> usize { place(&parse("(((Human, Chimp), Gorilla), Orangutan)").unwrap()).edges.len() }
    }

    #[test]
    fn a_single_name_is_reported_not_drawn_as_a_tree() {
        let p = with(&[s("tree", "Human")]);
        assert!(warnings(&p).iter().any(|w| w.contains("single name")), "{:?}", warnings(&p));
        assert!(texts(&render_of(&[s("tree", "Human")])).contains("Human"));
    }

    #[test]
    fn every_leaf_gets_its_own_branch() {
        // (round 2) The rectangular branches were drawn along the PARENT's row, so a star of five names had one line at
        // the middle row and no line reaching the other four leaves. Every child's branch runs along the child's row.
        let svg = render_of(&[s("tree", "(A, B, C, D, E)")]);
        let ls = lines(&svg);
        let mut ys: Vec<f64> = ls.iter().filter(|l| l.1 == l.3).map(|l| l.1).collect();
        ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
        ys.dedup();
        assert_eq!(ys.len(), 5, "a star of five names drew {} horizontal branches: {ls:?}", ys.len());
        // one branching point, so one bar, joining the first branch's row to the last's
        let bars: Vec<_> = ls.iter().filter(|l| l.0 == l.2).copied().collect();
        assert_eq!(bars.len(), 1, "one branching point, one bar: {bars:?}");
        assert_eq!((bars[0].1, bars[0].3), (ys[0], ys[4]), "the bar does not join every child's branch");
        // and a nested tree: every branch starts on its parent's bar, at a row that bar actually spans
        let nested = lines(&render_of(&[s("tree", "(((A, B), C), D)")]));
        let bars: Vec<_> = nested.iter().filter(|l| l.0 == l.2).copied().collect();
        for l in nested.iter().filter(|l| l.1 == l.3) {
            assert!(
                bars.iter().any(|b| b.0 == l.0 && (b.1 - l.1) * (b.3 - l.1) <= 0.01),
                "a branch does not start on a bar at its row: {l:?} in {nested:?}"
            );
        }
    }

    #[test]
    fn a_long_list_of_names_prints_inside_the_canvas() {
        // twelve binomials wrap the leaf order onto four lines; the old fixed allowance reached the canvas edge, so the
        // last line was drawn outside the picture
        let tree = format!("({})", (1..=12).map(|i| format!("Species name{i}")).collect::<Vec<_>>().join(", "));
        let svg = render_of(&[("tree", Value::S(tree))]);
        let h: f64 = {
            let at = svg.find("height=\"").expect("height") + 8;
            svg[at..].split('"').next().unwrap().parse().unwrap()
        };
        let mut last = 0.0f64;
        for el in svg.split("<text").skip(1) {
            let at = el.find("y=\"").expect("y") + 3;
            last = last.max(el[at..].split('"').next().unwrap().parse::<f64>().unwrap());
        }
        assert!(last <= h, "the last line (y = {last}) is below the canvas (height {h})");
        assert!(texts(&svg).contains("Left to right: Species name1"), "{}", texts(&svg));
    }

    /// Every drawn text as (x, y, font-size, anchor, content).
    fn boxes(svg: &str) -> Vec<(f64, f64, f64, String, String)> {
        let mut out = Vec::new();
        for part in svg.split("<text").skip(1) {
            let num = |k: &str| -> Option<f64> {
                let at = part.find(&format!("{k}=\""))? + k.len() + 2;
                part[at..].split('"').next()?.parse().ok()
            };
            let Some(x) = num("x") else { continue };
            let anchor = match part.find("text-anchor=\"") {
                Some(i) => part[i + 13..].split('"').next().unwrap_or("start").to_string(),
                None => "start".to_string(),
            };
            let content = part.split_once('>').map(|(_, rest)| rest.split("</text>").next().unwrap_or("").to_string()).unwrap_or_default();
            out.push((x, num("y").unwrap_or(0.0), num("font-size").unwrap_or(12.0), anchor, content));
        }
        out
    }

    /// The haloed ancestor-label texts of a slanted render (the halo copy marks them): (x, y, size, anchor, text).
    fn ancestor_texts(svg: &str) -> Vec<(f64, f64, f64, String, String)> {
        let mut out = Vec::new();
        for part in svg.split("<text").skip(1) {
            if !part.contains(r##"fill="none" stroke="#fff""##) { continue; }
            let num = |k: &str| -> Option<f64> { let at = part.find(&format!("{k}=\""))? + k.len() + 2; part[at..].split('"').next()?.parse().ok() };
            let anchor = part.find("text-anchor=\"").map(|i| part[i + 13..].split('"').next().unwrap_or("start").to_string()).unwrap_or_else(|| "start".into());
            let content = part.split_once('>').map(|(_, r)| r.split("</text>").next().unwrap_or("").to_string()).unwrap_or_default();
            out.push((num("x").unwrap(), num("y").unwrap(), num("font-size").unwrap(), anchor, content));
        }
        out
    }

    /// Branch length inside each ancestor label's ink, over a slanted render: (label, px of branch inside).
    fn struck(svg: &str) -> Vec<(String, f64)> {
        let lines: Vec<(f64, f64, f64, f64)> = svg.split("<line ").skip(1).filter_map(|p| {
            let num = |k: &str| -> Option<f64> { let at = p.find(&format!("{k}=\""))? + k.len() + 2; p[at..].split('"').next()?.parse().ok() };
            Some((num("x1")?, num("y1")?, num("x2")?, num("y2")?))
        }).collect();
        ancestor_texts(svg).into_iter().filter_map(|(x, y, size, anchor, t)| {
            let w = text_w(&t.replace("&amp;", "&"), size);
            let l = match anchor.as_str() { "end" => x - w, "middle" => x - w / 2.0, _ => x };
            let ink = (l + 0.5, l + w - 0.5, y - 0.7 * size, y + 0.2 * size);
            let len: f64 = lines.iter().map(|sg| seg_in_box(*sg, ink)).sum();
            if len > 0.5 { Some((t, len)) } else { None }
        }).collect()
    }

    /// A random tree like the critic's: 1-4 children, depth to 4, labelled ancestors, mixed names.
    fn random_tree(r: &mut crate::figures::biology::Rng, depth: usize, labels: usize) -> String {
        const NAMES: [&str; 10] = ["Homo", "Pan", "Gorilla", "Pongo", "Hylobates lar", "Macaca", "Bos taurus", "Ovis", "X", "Felis catus"];
        const ANC: [&str; 6] = ["Great apes", "A", "Hominini", "Primates and others", "Clade 7", "Ruminantia"];
        if depth == 0 || r.below(4) == 0 { return NAMES[r.below(NAMES.len())].to_string(); }
        let k = [1usize, 2, 2, 2, 3, 4][r.below(6)];
        let kids: Vec<String> = (0..k).map(|_| random_tree(r, depth - 1, labels)).collect();
        let mut s = format!("({})", kids.join(", "));
        if r.below(10) < labels { s.push_str(ANC[r.below(ANC.len())]); }
        s
    }

    #[test]
    fn no_branch_strikes_a_slanted_ancestor_label() {
        // (round 9 major) the round-8 fix kept a slanted label off its OWN incoming diagonal only, and took the least-bad
        // spot even when struck: a sibling's diagonal ran through "Hominini" and "Primates and others" (432 of 2,733
        // random slanted trees). Every label is now tested against every branch, over a wider set of places.
        let repros = [
            ("(Gorilla, (Human, Chimp)Hominini, Orangutan)", "Medium"),
            ("((Homo, X)Ruminantia, (Ovis, Homo)Primates and others, Homo)A", "Large"),
            ("(Pongo, (Pongo, X)Ruminantia, Pan)Clade 7", "Large"),
            ("((Human, Chimp)Hominini, (Gorilla, Orangutan)Others)", "Medium"),
        ];
        for (t, size) in repros {
            let svg = render_of(&[s("tree", t), s("shape", "slanted"), s("label_size", size)]);
            assert_eq!(struck(&svg), vec![], "{t} ({size})");
            assert_fits(t, &svg);
        }
        let mut rng = crate::figures::biology::Rng::new(9);
        let sizes = ["Small", "Medium", "Large"];
        let (mut n, mut bad) = (0usize, Vec::new());
        while n < 2500 {
            let depth = 2 + rng.below(3);
            let labels = [3usize, 7, 10][rng.below(3)];
            let t = random_tree(&mut rng, depth, labels);
            if !t.starts_with('(') || t.chars().count() >= 480 { continue; }
            n += 1;
            let size = sizes[rng.below(3)];
            let svg = render_of(&[s("tree", &t), s("shape", "slanted"), s("label_size", size)]);
            let st = struck(&svg);
            if !st.is_empty() { bad.push(format!("[{size}] {st:?} {t}")); }
            // every ancestor label stays on the canvas
            let w: f64 = svg.split("width=\"").nth(1).and_then(|r| r.split('"').next()).and_then(|v| v.parse().ok()).unwrap();
            for (x, y, sz, anchor, txt) in ancestor_texts(&svg) {
                let tw = text_w(&txt, sz);
                let l = match anchor.as_str() { "end" => x - tw, "middle" => x - tw / 2.0, _ => x };
                if l < 0.0 || l + tw > w || y - sz < 0.0 { bad.push(format!("{t} ({size}): {txt:?} leaves the canvas")); }
            }
        }
        // Off the canvas: never. Struck: only where no place in the candidate set is clear of every branch and every
        // other label, which in this sweep is 4 of 2,500 dense trees (a root-to-leaf diagonal crossing a whole crowded
        // subtree); round 8 struck 432 of 2,733. The bound is kept tight so a regression shows.
        let off: Vec<_> = bad.iter().filter(|b| b.contains("leaves the canvas")).collect();
        assert!(off.is_empty(), "{off:?}");
        assert!(bad.len() <= 4, "{} of {n} slanted trees:\n{}", bad.len(), bad.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
    }

    #[test]
    fn only_what_the_latin_face_carries_shares_the_order_line() {
        // (round 9 minor) Armenian and whole symbol blocks were counted as Latin, and the whole "Left to right" line
        // switched to a fallback face. The allow-list is now the blocks Noto Sans carries.
        for c in ['A', 'z', 'é', 'ß', 'Ł', 'ǅ', 'ə', 'ʃ', '\u{301}', 'λ', 'Ω', 'Ж', 'ё', 'Ệ', 'ờ', 'ữ', '–', '\u{2032}', '…', '€', '₹', '²', '₂', '™', 'ℓ', 'ﬁ', 'ﬂ', '0', '9'] {
            assert!(latin_class(c), "{c:?} (U+{:04X}) should be Latin", c as u32);
        }
        for c in ['Հ', 'ա', '→', '⇒', '↔', '✈', '✓', '⠃', '─', '┼', '⭐', '⬆', '☀', '♥', '♀', '⌘', '①', '■', '∑', '∞', '😀', '👍', 'ا', 'א', '日', '한'] {
            assert!(!latin_class(c), "{c:?} (U+{:04X}) should not be Latin", c as u32);
        }
        // and the render: such a name moves the tree to numbered rows instead of the one-line list
        for name in ["Հայերեն", "→⇒↔", "⠃⠗⠇", "✈ plane", "⭐ star", "┼─┼"] {
            let t = texts(&render_of(&[s("tree", &format!("((Homo sapiens, {name}), Pan)"))]));
            assert!(!t.contains("Left to right: Homo sapiens"), "{name}: {t}");
            assert!(t.lines().any(|l| l == name), "{name} is not on a row of its own: {t}");
        }
        for name in ["Ελληνικά", "Кириллица", "Tiếng Việt", "ﬁsh"] {
            let t = texts(&render_of(&[s("tree", &format!("((Homo sapiens, {name}), Pan)"))]));
            assert!(t.contains(&format!("Left to right: Homo sapiens, {name}, Pan")), "{name}: {t}");
        }
    }

    #[test]
    fn the_latin_allow_list_is_exactly_what_noto_sans_carries() {
        // (round 10 minor) Coptic inside the Greek block (U+03E2-03EF) and the newest Latin Extended-D letters
        // (U+A7CB-A7CD, U+A7DA-A7DC) were allowed but are not in Noto Sans: the order line fell back to a serif or bold
        // monospace face and "Gorilla" clipped at the edge. The allow-list is now the face's own coverage of its blocks.
        for c in ['\u{3e1}', '\u{3f0}', '\u{3ff}', 'Ͱ', 'ʹ', ';', '\u{a720}', '\u{a7ca}', '\u{a7d0}', '\u{a7d9}', '\u{a7f2}', '\u{a7ff}', 'Ἀ', 'ῼ', '₿', '\u{2064}'] {
            assert!(latin_class(c), "{c:?} (U+{:04X}) is in Noto Sans", c as u32);
        }
        for c in ['\u{3e2}', 'ϣ', '\u{3ec}', '\u{3ef}', '\u{378}', '\u{a7cb}', '\u{a7cc}', '\u{a7cd}', '\u{a7da}', '\u{a7db}', '\u{a7dc}', '\u{a7ce}', '\u{a7f0}', '\u{1fff}', '\u{20c1}', '\u{7f}', '\u{85}', '\u{2065}'] {
            assert!(!latin_class(c), "{c:?} (U+{:04X}) is not in Noto Sans", c as u32);
        }
        for name in ["Ꟛꟛ Ɤ", "Ϣϣ Ϭ"] {
            let t = texts(&render_of(&[s("tree", &format!("((Homo sapiens, {name}), (Pan, Gorilla){name} anc)"))]));
            assert!(!t.contains("Left to right: Homo sapiens"), "{name}: {t}");
            assert!(t.lines().any(|l| l == name), "{name} is not on a row of its own: {t}");
        }
        // the neighbours that are carried stay on the one Latin line
        for name in ["Ϡϡ", "Ꟑꟑ", "ϰϱ"] {
            let t = texts(&render_of(&[s("tree", &format!("((Homo sapiens, {name}), Pan)"))]));
            assert!(t.contains(&format!("Left to right: Homo sapiens, {name}, Pan")), "{name}: {t}");
        }
    }

    #[test]
    fn a_mixed_script_name_has_no_double_gap() {
        // (round 9 minor) "Mixed 日本한국" as an ancestor showed a double gap before the Han run: the Latin run was placed
        // by its own over-estimated width. It now ends exactly where the next run starts, its space kept as a no-break
        // space.
        for shape in ["rectangular", "slanted"] {
            for size in ["Small", "Medium", "Large"] {
                let svg = render_of(&[s("tree", "((Homo, Pan)Mixed 日本한국, Gorilla)"), s("shape", shape), s("label_size", size)]);
                let bs: Vec<_> = boxes(&svg).into_iter().filter(|b| !b.4.is_empty()).collect();
                let latin = bs.iter().find(|b| b.4.starts_with("Mixed")).expect("the Latin run");
                let han = bs.iter().find(|b| b.4 == "日本").expect("the Han run");
                assert_eq!(latin.4, "Mixed\u{a0}", "{shape} {size}: {:?}", latin.4);
                // (round 10) every run is start-anchored; the Latin run ends, by Noto Sans's real advances, exactly
                // where the Han run starts (round 9 pinned it there by an end anchor, which moved the estimate's error
                // to its left end)
                assert_eq!(latin.3, "start", "{shape} {size}");
                let end = latin.0 + real_w(&latin.4, latin.2);
                assert!((end - han.0).abs() < 0.01, "{shape} {size}: {latin:?} ends at {end} but 日本 starts at {}", han.0);
            }
        }
    }

    /// A run's real width: Noto Sans's own advance for what the Latin face carries, one em for Han, kana and Hangul.
    fn real_w(s: &str, size: f64) -> f64 {
        s.chars().map(|c| size * match script_class(c) {
            1 | 2 => 1.0,
            _ => super::super::noto_adv::advance_em(c).unwrap_or_else(|| glyph_em(c)),
        }).sum()
    }

    fn unesc(s: &str) -> String { s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&") }

    /// The elements one name is drawn as, found on any baseline, as (left, right, text) by real widths, plus the right
    /// edge of whatever is drawn just before them on that baseline (the row number), every occurrence of the name.
    fn name_runs(svg: &str, name: &str) -> Vec<(Vec<(f64, f64, String)>, Option<f64>, f64)> {
        let mut rows: Vec<(f64, Vec<(f64, f64, String)>)> = Vec::new();
        for part in svg.split("<text").skip(1) {
            if part.contains(r##"fill="none""##) { continue; }
            let num = |k: &str| -> Option<f64> { let at = part.find(&format!("{k}=\""))? + k.len() + 2; part[at..].split('"').next()?.parse().ok() };
            let (Some(x), Some(y), Some(sz)) = (num("x"), num("y"), num("font-size")) else { continue };
            let anchor = part.find("text-anchor=\"").map(|i| part[i + 13..].split('"').next().unwrap_or("start").to_string()).unwrap_or_else(|| "start".into());
            let t = unesc(part.split_once('>').map(|(_, r)| r.split("</text>").next().unwrap_or("")).unwrap_or(""));
            let wd = real_w(&t, sz);
            let l = match anchor.as_str() { "end" => x - wd, "middle" => x - wd / 2.0, _ => x };
            match rows.iter_mut().find(|(ry, _)| (*ry - y).abs() < 0.01) {
                Some((_, v)) => v.push((l, l + wd, t)),
                None => rows.push((y, vec![(l, l + wd, t)])),
            }
        }
        let want = name.replace('\u{a0}', " ");
        let mut out = Vec::new();
        for (y, mut els) in rows {
            els.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            for i in 0..els.len() {
                let mut acc = String::new();
                for j in i..els.len() {
                    acc.push_str(&els[j].2.replace('\u{a0}', " "));
                    if acc == want {
                        out.push((els[i..=j].to_vec(), if i > 0 { Some(els[i - 1].1) } else { None }, y));
                        break;
                    }
                    if !want.starts_with(&acc) { break; }
                }
            }
        }
        out
    }

    #[test]
    fn a_mixed_name_is_laid_out_by_real_advances_and_never_runs_back_over_its_tip() {
        // (round 10 major) round 9 end-anchored a Latin run before a Han/Hangul run at an ESTIMATED width (lowercase at
        // 0.56 em, Noto Sans draws b/o/u at about 0.61): "Bubo bubo … 日本한국" ran left over its branch tip and over the
        // list's row number ("2Bubo"), wide glyphs clipped at the canvas edge, narrow ones left a 10-35 px hole. Each run
        // now starts where the previous one ends by Noto Sans's real advances, the name starts at its anchor, and the
        // canvas fits its real width.
        let pieces = [
            "Bubo bubo bubo bubo bubo bubo bubo bubo", "Bo", "mWwMW", "@@@@——%%%%", "iiiiiiiiiiii lllll", "ttt", "日本", "한국", "ひらがなカタカナ",
            "123", " ", "中文", "Ёжик", "Tiếng",
        ];
        let mut names: Vec<String> = vec![
            "Bubo bubo bubo bubo bubo bubo bubo bubo 日本한국".into(), "Bubo bubo bubo bubo 日本한국".into(), "@@@@@@@@——————%%%% 日本한국".into(),
            "iiiiiiiiiiii lllll 日本한국".into(), "Mixed 日本한국".into(), "日本 Mixed 한국".into(), "日本한국 tail".into(),
        ];
        let mut rng = crate::figures::biology::Rng::new(10);
        while names.len() < 60 {
            let k = 2 + rng.below(4);
            let n: String = (0..k).map(|_| pieces[rng.below(pieces.len())]).collect::<Vec<_>>().join(if rng.below(2) == 0 { "" } else { " " });
            let n = n.trim().split_whitespace().collect::<Vec<_>>().join(" ");
            if needs_runs(&n) && !names.contains(&n) { names.push(n); }
        }
        let mut bad = Vec::new();
        let mut checked = 0usize;
        for (i, name) in names.iter().enumerate() {
            let trees = [format!("((Gorilla, {name}), Pan)"), format!("((Homo, Pan){name}, (Gorilla, Pongo))")];
            for tree in &trees {
                for shape in ["rectangular", "slanted"] {
                    for (size, style) in [("Small", "Colour"), ("Medium", "Colour"), ("Large", "Colour"), (["Small", "Medium", "Large"][i % 3], "Print")] {
                        let ctx = format!("{tree} {shape} {size} {style}");
                        let svg = render_of(&[s("tree", tree), s("shape", shape), s("label_size", size), s("style", style)]);
                        let w = canvas_w(&svg);
                        let lab = svg::label_factor(size);
                        let segs = lines(&svg);
                        let found = name_runs(&svg, name);
                        // a leaf: in the tree and in the list; an ancestor: in the tree
                        let want = if tree.starts_with("((Gorilla") { 2 } else { 1 };
                        if found.len() < want { bad.push(format!("{ctx}: {name:?} drawn {} times", found.len())); continue; }
                        for (runs, before, y) in &found {
                            checked += 1;
                            let space = real_w(" ", 12.0 * lab);
                            for p in runs.windows(2) {
                                if p[0].1 > p[1].0 + 0.05 { bad.push(format!("{ctx}: {:?} overlaps {:?} by {:.1}", p[0].2, p[1].2, p[0].1 - p[1].0)); }
                                if p[1].0 - p[0].1 > space + 0.05 { bad.push(format!("{ctx}: {:.1} px between {:?} and {:?}", p[1].0 - p[0].1, p[0].2, p[1].2)); }
                            }
                            let (l, r) = (runs[0].0, runs.last().unwrap().1);
                            if l < 0.0 || r > w + 0.05 { bad.push(format!("{ctx}: {name:?} spans {l:.1}..{r:.1} on a {w} canvas")); }
                            // in the list: right of the row number
                            if let Some(b) = before { if l < b + 2.0 { bad.push(format!("{ctx}: {name:?} starts at {l:.1}, over the row number ending at {b:.1}")); } }
                            // a leaf in the tree: no branch runs into its ink (it starts right of its tip)
                            let ink = (l, r, y - 0.7 * 12.0 * lab, y + 0.2 * 12.0 * lab);
                            if tree.starts_with("((Gorilla") && before.is_none() {
                                let hit: f64 = segs.iter().map(|sg| seg_in_box(*sg, ink)).sum();
                                if hit > 0.0 { bad.push(format!("{ctx}: a branch runs {hit:.1} px into the leaf {name:?}")); }
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 500, "{checked}");
        assert!(bad.is_empty(), "{} problems, e.g.:\n{}", bad.len(), bad.iter().take(16).cloned().collect::<Vec<_>>().join("\n"));
    }

    #[test]
    fn every_line_of_text_fits_the_canvas() {
        // (round 3) the wrap was 74 characters whatever the canvas: on the 360 px floor the last names of a student's
        // list were cut off at the right edge, and a malformed-tree reason was cut mid-word. Both wrap to the width now.
        let twelve = format!("({})", (1..=12).map(|i| format!("Species name{i}")).collect::<Vec<_>>().join(", "));
        for tree in [
            "(Homo sapiens, Pan troglodytes, Gorilla gorilla, Pongo pygmaeus)".to_string(),
            twelve.clone(),
            "(((Human, Chimp), Gorilla), Orangutan)".to_string(),
            "()".to_string(),
            "(A,)".to_string(),
            "".to_string(),
            // (round 6) one name too long to break: it takes a line of its own, so the canvas must fit it
            "a".repeat(60),
        ] {
            // (round 4) at Large the closing sentence ("Nothing is drawn…") was the one line still unwrapped
            for size in ["Medium", "Large"] {
                let svg = render_of(&[("tree", Value::S(tree.clone())), ("label_size", Value::S(size.to_string()))]);
                let w = {
                    let at = svg.find("width=\"").expect("width") + 7;
                    svg[at..].split('"').next().unwrap().parse::<f64>().unwrap()
                };
                for (x, _y, size, anchor, text) in boxes(&svg) {
                    let n = text_w(&text, size) * 1.05;
                    let right = match anchor.as_str() { "end" => x, "middle" => x + n / 2.0, _ => x + n };
                    assert!(right <= w + 1.0, "{tree:?} at {size}: {text:?} ends at {right:.1} on a {w} canvas");
                }
                // and every name typed is somewhere on the page
                if let Ok(n) = parse(&tree) {
                    let all = texts(&svg);
                    for leaf in leaves(&n) { assert!(all.contains(&leaf), "{tree:?}: {leaf} is not printed"); }
                }
            }
        }
    }

    #[test]
    fn a_one_name_group_is_not_called_a_branching_point() {
        let t = texts(&render_of(&[s("tree", "(A)")]));
        assert!(t.contains("1 leaf, 0 branching points, 1 level"), "{t}");
    }

    #[test]
    fn the_count_line_reads_as_english() {
        let t = texts(&render_of(&[s("tree", "(A, B, C)")]));
        assert!(t.contains("3 leaves, 1 branching point, 1 level"), "{t}");
        let t = texts(&render_of(&[s("tree", "(A, (B, C))")]));
        assert!(t.contains("3 leaves, 2 branching points, 2 levels"), "{t}");
    }

    #[test]
    fn an_ancestor_named_in_the_text_is_drawn_at_its_branching_point() {
        // the hint, the blurb and the "A labelled ancestor" example all promise this: before round 2 the parser kept the
        // name and the picture never showed it.
        let n = parse("((Human, Chimp)Great apes, Gorilla)").unwrap();
        assert_eq!(ancestor_labels(&n), vec!["Great apes"], "the ancestor name is not recognised");
        assert_eq!(place(&n).nodes, vec![("Great apes".to_string(), 1, 0.5)], "the ancestor is not placed at its branching point");
        let t = texts(&render_of(&[s("tree", "((Human, Chimp)Great apes, Gorilla)")]));
        assert!(t.contains("Great apes"), "the ancestor name is not drawn: {t}");
        // a labelled root too, and it must not run off the left edge: the margin grows for it
        let root = parse("((A, B), C)Root").unwrap();
        assert_eq!(place(&root).nodes, vec![("Root".to_string(), 0, 1.25)]);
        assert!(texts(&render_of(&[s("tree", "((A, B), C)Root")])).contains("Root"));
        // an unlabelled tree draws no such label
        assert!(place(&parse("((A, B), C)").unwrap()).nodes.is_empty());
    }

    #[test]
    fn a_name_that_is_not_latin_fits_the_canvas() {
        // (round 6 major) every non-ASCII glyph was measured at 0.56 em, so a Japanese name sized its canvas ~45 % too
        // narrow and ran off the right edge, the leaf and the "Left to right:" line alike.
        let name = "日本語の名前がとても長い場合のテストですこれはどうなるでしょうか";
        for tree in [format!("({name}, B)"), name.to_string()] {
            for size in ["Small", "Medium", "Large"] {
                let svg = render_of(&[("tree", Value::S(tree.clone())), ("label_size", Value::S(size.to_string()))]);
                let w = {
                    let at = svg.find("width=\"").expect("width") + 7;
                    svg[at..].split('"').next().unwrap().parse::<f64>().unwrap()
                };
                for (x, _y, sz, anchor, text) in boxes(&svg) {
                    let n = text_w(&text, sz) * 1.05;
                    let right = match anchor.as_str() { "end" => x, "middle" => x + n / 2.0, _ => x + n };
                    assert!(right <= w + 1.0, "{tree:?} at {size}: {text:?} ends at {right:.1} on a {w} canvas");
                }
                // the whole name is on the page, not cut at the edge
                assert!(texts(&svg).contains(name), "{tree:?} at {size}: the name is cut: {}", texts(&svg));
            }
        }
        // the Latin cases the round-5 fix already held still fit (no regression in the table)
        let svg = render_of(&[s("tree", &format!("({})", "W".repeat(29)))]);
        let w = { let at = svg.find("width=\"").unwrap() + 7; svg[at..].split('"').next().unwrap().parse::<f64>().unwrap() };
        for (x, _y, sz, anchor, text) in boxes(&svg) {
            let n = text_w(&text, sz) * 1.05;
            let right = match anchor.as_str() { "end" => x, "middle" => x + n / 2.0, _ => x + n };
            assert!(right <= w + 1.0, "{text:?} ends at {right:.1} on a {w} canvas");
        }
    }

    #[test]
    fn a_mixed_script_order_line_is_drawn_as_one_text_per_script_run() {
        // (round 7 major) "Left to right:" built one string for the whole line and drew it as one <text>: a line
        // holding both a Han and a Hangul name printed as tofu ("\u{25a1}\u{25a1}\u{25a1}\u{25a1}\u{25a1}\u{25a1}, \u{25a1}\u{25a1}\u{25a1}\u{25a1}\u{25a1}"),
        // and at Small an emoji in the same run was tofu too. Each run is now its own <text>, at the x its glyphs would
        // have started at, so the concatenation is unchanged but no element mixes scripts the rasteriser cannot share.
        let mixed = script_runs("Left to right: 日本語のテスト, 한국어이름");
        assert_eq!(mixed, vec!["Left to right: ", "日本語のテスト", ", ", "한국어이름"], "{mixed:?}");
        assert_eq!(mixed.concat(), "Left to right: 日本語のテスト, 한국어이름");
        let emoji = script_runs(", 🦕🦖, B");
        assert_eq!(emoji, vec![", ", "🦕🦖", ", B"], "{emoji:?}");
        assert_eq!(emoji.concat(), ", 🦕🦖, B");

        // (round 8) a line holding a non-Latin name is no longer one line of runs at estimated x (they overlapped and
        // left holes): "Left to right:" is its own element and each name is its own element on its own row. Still no
        // element mixes scripts, and the rows still spell the leaves in order.
        for tree in ["(日本語のテスト, 한국어이름)", "(Homo sapiens, 日本語のテスト, 한국어이름, 🦕🦖, B)"] {
            let names = leaves(&parse(tree).unwrap());
            for size in ["Small", "Medium", "Large"] {
                let svg = render_of(&[("tree", Value::S(tree.to_string())), ("label_size", Value::S(size.to_string()))]);
                let (header, rows) = order_list(&svg);
                assert_eq!(header.as_deref(), Some("Left to right:"), "{tree:?} at {size}:\n{}", texts(&svg));
                for (_, body) in &rows {
                    let classes: std::collections::BTreeSet<u8> = body.chars().filter(|c| !joins_previous(*c)).map(script_class).collect();
                    assert_eq!(classes.len(), 1, "{tree:?} at {size}: {body:?} mixes scripts {classes:?}");
                }
                assert_eq!(rows.iter().map(|r| r.1.clone()).collect::<Vec<_>>(), names, "{tree:?} at {size}: the rows do not spell the leaves in order");
            }
        }
    }

    /// The order list under a non-Latin tree: the "Left to right:" header, then (number, name) per row, read from the
    /// drawn elements below the count line, a row's runs joined in x order.
    fn order_list(svg: &str) -> (Option<String>, Vec<(String, String)>) {
        let bs = boxes(svg);
        let yc = bs.iter().find(|b| b.4.contains("leaves,") || b.4.contains("leaf,")).map(|b| b.1).unwrap_or(f64::MAX);
        let mut lines: Vec<(f64, Vec<(f64, String, String)>)> = Vec::new();
        for (x, y, _s, a, t) in &bs {
            if *y > yc + 1.0 {
                match lines.iter_mut().find(|(ly, _)| (*ly - *y).abs() < 0.01) {
                    Some((_, v)) => v.push((*x, a.clone(), t.clone())),
                    None => lines.push((*y, vec![(*x, a.clone(), t.clone())])),
                }
            }
        }
        lines.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let mut header = None;
        let mut rows = Vec::new();
        for (k, (_, mut els)) in lines.into_iter().enumerate() {
            els.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            if k == 0 { header = Some(els.iter().map(|e| e.2.as_str()).collect::<String>()); continue; }
            let num = els.iter().find(|e| e.1 == "end").map(|e| e.2.clone()).unwrap_or_default();
            let body: String = els.iter().filter(|e| e.1 != "end").map(|e| e.2.as_str()).collect();
            rows.push((num, body));
        }
        (header, rows)
    }

    fn canvas_w(svg: &str) -> f64 {
        let at = svg.find("width=\"").expect("width") + 7;
        svg[at..].split('"').next().unwrap().parse::<f64>().unwrap()
    }
    fn canvas_h(svg: &str) -> f64 {
        let at = svg.find("height=\"").expect("height") + 8;
        svg[at..].split('"').next().unwrap().parse::<f64>().unwrap()
    }

    /// Every element inside the canvas, measured by the larger of the estimate (+5 %) and the conservative width.
    fn assert_fits(ctx: &str, svg: &str) {
        let (w, h) = (canvas_w(svg), canvas_h(svg));
        for (x, y, sz, anchor, text) in boxes(svg) {
            let n = (text_w(&text, sz) * 1.05).max(safe_w(&text, sz));
            let (l, r) = match anchor.as_str() { "end" => (x - n, x), "middle" => (x - n / 2.0, x + n / 2.0), _ => (x, x + n) };
            assert!(l >= -1.0 && r <= w + 1.0, "{ctx}: {text:?} spans {l:.1}..{r:.1} on a {w} canvas");
            assert!(y - sz * 0.8 >= -1.0 && y + sz * 0.25 <= h + 1.0, "{ctx}: {text:?} at y {y} on a {h} canvas");
        }
    }

    #[test]
    fn a_name_that_is_not_latin_gets_its_own_row_in_the_order_list() {
        // (round 8 majors 2 and 4, minors 2, 3 and 8) Arabic was lumped with Latin, so an Arabic tree's order line was
        // all tofu; an RTL pair was reordered by bidi inside the Latin run; runs placed at an estimated cumulative x
        // overlapped ("polyphemus,日本語") or left holes ("Canis lupus,    日本語"); a joined emoji split into three
        // faces; and the comma at a wrap break vanished. Any non-Latin name now puts every name in its own element on
        // its own numbered row, each drawn exactly as its leaf is.
        let trees = [
            "((إنسان, شمبانزي), غوريلا)",
            "((אדם, שימפנזה), גורילה)",
            "((שלום, עולם), Dog)",
            "((Русский, Ελληνικά), (עברית, العربية), (ภาษาไทย, Ñandú), 🦕🦖)",
            "(Hippopotamus amphibius, Bubo bubo, Gopherus polyphemus, 日本語, 한국어)",
            "(Mus musculus, Rattus norvegicus, Felis catus, Canis lupus, 日本語, 한국어)",
            "(((👨\u{200d}👩\u{200d}👧, ❤\u{fe0f}), (☀ sun, ✈ plane)), (🇯🇵, 👍🏽))",
            "((日本한국, 中文Latin), (Русский, Ελληνικά), (עברית, العربية), (ภาษาไทย, Ñandú), 🦕🦖)",
            "(हिन्दी, English)",
            "(Homo sapiens, 日本語のテスト, 한국어이름, 🦕🦖, B)",
        ];
        for tree in trees {
            let names = leaves(&parse(tree).unwrap());
            for size in ["Small", "Medium", "Large"] {
                for style in ["Colour", "Print"] {
                    for shape in ["rectangular", "slanted"] {
                        let ctx = format!("{tree:?} {size} {style} {shape}");
                        let svg = render_of(&[s("tree", tree), s("label_size", size), s("style", style), s("shape", shape)]);
                        let (header, rows) = order_list(&svg);
                        assert_eq!(header.as_deref(), Some("Left to right:"), "{ctx}:\n{}", texts(&svg));
                        assert_eq!(rows.iter().map(|r| r.1.clone()).collect::<Vec<_>>(), names, "{ctx}");
                        for (i, (num, _)) in rows.iter().enumerate() { assert_eq!(num, &format!("{}.", i + 1), "{ctx}"); }
                        // the header is its own element: no name shares the Latin prefix's element
                        let bs = boxes(&svg);
                        assert!(bs.iter().any(|b| b.4 == "Left to right:"), "{ctx}");
                        assert!(!bs.iter().any(|b| b.4.starts_with("Left to right:") && b.4 != "Left to right:"), "{ctx}");
                        // every name's row starts at one fixed x: nothing is placed by a cumulative width
                        let ys: Vec<f64> = { let mut v: Vec<f64> = bs.iter().map(|b| b.1).collect(); v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v };
                        let last_y = *ys.last().unwrap();
                        let name_xs: Vec<f64> = bs.iter().filter(|b| b.3 == "start" && b.1 > last_y - (names.len() as f64) * 17.5 * svg::label_factor(size) && b.4 != "Left to right:").map(|b| b.0).collect();
                        let x0 = name_xs.iter().cloned().fold(f64::MAX, f64::min);
                        for n in &names {
                            if needs_runs(n) { continue; }
                            assert!(bs.iter().any(|b| b.4 == *n && (b.0 - x0).abs() < 0.01), "{ctx}: {n:?} is not its own element at x {x0}");
                        }
                        assert_fits(&ctx, &svg);
                    }
                }
            }
        }
        // a joined emoji stays one element, in the leaf and in the list
        let svg = render_of(&[s("tree", "(((👨\u{200d}👩\u{200d}👧, ❤\u{fe0f}), (☀ sun, ✈ plane)), (🇯🇵, 👍🏽))")]);
        assert_eq!(boxes(&svg).iter().filter(|b| b.4 == "👨\u{200d}👩\u{200d}👧").count(), 2, "{}", texts(&svg));
        assert_eq!(boxes(&svg).iter().filter(|b| b.4 == "👍🏽").count(), 2, "{}", texts(&svg));
        // (round 9) ❤ is a dingbat, which the Latin face does not carry: it is its own run now, after the separator
        assert_eq!(script_runs("👨\u{200d}👩\u{200d}👧, ❤\u{fe0f}"), vec!["👨\u{200d}👩\u{200d}👧", ", ", "❤\u{fe0f}"]);
        // the classifier no longer lumps RTL and other alphabets with Latin
        for c in ['ا', 'א', 'ก', 'ह'] { assert!(!latin_class(c) && script_class(c) != 0, "{c}"); }
        // (round 9) ☀ moved to the non-Latin side with the other symbol blocks (see the round-9 boundary test)
        for c in ['A', 'ñ', 'Ж', 'λ', '–'] { assert!(latin_class(c), "{c}"); }
        assert!(!latin_class('☀'));
    }

    #[test]
    fn a_very_long_non_latin_list_is_capped_and_fits() {
        let tree = format!("({}, 日本)", (1..=60).map(|i| format!("S{i}")).collect::<Vec<_>>().join(", "));
        for size in ["Small", "Medium", "Large"] {
            let svg = render_of(&[s("tree", &tree), s("label_size", size)]);
            let (_, rows) = order_list(&svg);
            assert_eq!(rows.len(), MAX_ORDER_ROWS, "{size}");
            assert!(rows.last().unwrap().1.contains("and 22 more"), "{size}: {:?}", rows.last());
            assert_fits(size, &svg);
        }
    }

    #[test]
    fn a_wrapped_latin_order_line_keeps_its_comma() {
        // (round 8 minor) "… Bubo bubo" / "Gopherus polyphemus …" with the comma lost at the break
        let tree = "(Hippopotamus amphibius, Bubo bubo, Gopherus polyphemus, Panthera leo, Canis lupus familiaris, Felis silvestris catus, Mus musculus)";
        for size in ["Small", "Medium", "Large"] {
            let svg = render_of(&[s("tree", tree), s("label_size", size)]);
            let t = texts(&svg);
            let lines: Vec<&str> = t.lines().skip_while(|l| !l.starts_with("Left to right:")).collect();
            assert!(lines.len() >= 2, "{size}: the fixture does not wrap: {t}");
            for l in &lines[..lines.len() - 1] { assert!(l.ends_with(','), "{size}: {l:?} drops the separator at the break"); }
            assert!(!lines.last().unwrap().ends_with(','), "{size}");
            assert_eq!(lines.join(" ").replace("Left to right: ", ""), leaves(&parse(tree).unwrap()).join(", "), "{size}");
            assert_fits(size, &svg);
        }
        // (round 8 minor) o/p/b/d-heavy names are measured conservatively, so the line does not clip at the edge
        for size in ["Small", "Medium", "Large"] {
            for shape in ["rectangular", "slanted"] {
                let svg = render_of(&[s("tree", "(Mogonmono, Homodo hopudro, Gopuobpoop, Buhydbobopo)"), s("label_size", size), s("shape", shape)]);
                assert_fits(&format!("{size} {shape}"), &svg);
            }
        }
    }

    #[test]
    fn a_name_mixing_han_and_hangul_is_drawn_as_runs_in_the_leaf_and_the_ancestor() {
        // (round 8 major) one `<text>` holding Han and Hangul printed "日本ㅎㅏㄴㄱㅜㄱ" for the leaf 日本한국, and the
        // same for an ancestor, whose wider jamo ran over its branch
        for (tree, name) in [("((日本한국, 中文Latin), Dog)", "日本한국"), ("((Human, Chimp)日本한국, Gorilla)", "日本한국"), ("((Human, Chimp)日本한국, (日本, 한국)東亜)", "日本한국")] {
            for size in ["Small", "Medium", "Large"] {
                for shape in ["rectangular", "slanted"] {
                    let svg = render_of(&[s("tree", tree), s("label_size", size), s("shape", shape)]);
                    let bs = boxes(&svg);
                    assert!(!bs.iter().any(|b| b.4 == name), "{tree} {size} {shape}: {name} is still one element");
                    let runs: Vec<_> = bs.iter().filter(|b| b.4 == "日本" || b.4 == "한국").collect();
                    assert!(runs.len() >= 2, "{tree} {size} {shape}: {:?}", texts(&svg));
                    for b in &bs {
                        let classes: std::collections::BTreeSet<u8> = b.4.chars().filter(|c| !joins_previous(*c)).map(script_class).filter(|k| *k != 0).collect();
                        assert!(classes.len() <= 1, "{tree} {size} {shape}: {:?} mixes scripts", b.4);
                    }
                    // the ancestor's runs end where the single label ended, clear of the parent's bar
                    if tree.contains(")日本한국") {
                        let n = parse(tree).unwrap();
                        let pl = place(&n);
                        let (_, x, _) = pl.nodes.iter().find(|nd| nd.0 == name).unwrap().clone();
                        let lab = svg::label_factor(size);
                        let root_w = text_w(&n.label, 11.0 * lab);
                        let widest_anc = ancestor_labels(&n).iter().map(|l| text_w(l, 11.0 * lab)).fold(0.0f64, f64::max);
                        let step = (STEP_X * lab).max(widest_anc + 30.0);
                        let fork = 30.0 + root_w + x as f64 * step;
                        let parent_bar = fork - step;
                        let first = bs.iter().filter(|b| b.4 == "日本").map(|b| b.0).fold(f64::MAX, f64::min);
                        assert!(first > parent_bar + 10.0, "{tree} {size} {shape}: the ancestor label starts at {first}, over the bar at {parent_bar}");
                    }
                    assert_fits(&format!("{tree} {size} {shape}"), &svg);
                }
            }
        }
    }

    #[test]
    fn a_slanted_ancestor_label_is_not_struck_through_by_its_own_branch() {
        // (round 8 major) the label always sat above-left of its fork, exactly where the parent's diagonal arrives at a
        // lower child: "Others" had the diagonal through it
        for tree in [
            "((Human, Chimp)Hominini, (Gorilla, Orangutan)Others)",
            "((Human, Chimp)Great apes, (日本, 한국)東亜)",
            "(((A, B)Lower, C)Middle, ((D, E)Upper, F)Again)",
            "((A, B)One, (C, D)Two, (E, F)Three)",
        ] {
            let n = parse(tree).unwrap();
            for size in ["Small", "Medium", "Large"] {
                for style in ["Colour", "Print"] {
                    let svg = render_of(&[s("tree", tree), s("shape", "slanted"), s("label_size", size), s("style", style)]);
                    let segs = lines(&svg);
                    for label in ancestor_labels(&n) {
                        // haloed: an outline copy is drawn under the fill
                        assert!(svg.contains(&format!(r##"stroke-linejoin="round">{}</text>"##, svg::esc(&label))), "{tree} {size}: {label} has no halo");
                        for (x, y, sz, anchor, text) in boxes(&svg).into_iter().filter(|b| b.4 == label) {
                            let w = text_w(&text, sz);
                            let (l, r) = if anchor == "end" { (x - w, x) } else { (x, x + w) };
                            let b = (l, r, y - sz * 0.75, y + sz * 0.2);
                            for sg in &segs {
                                assert!(seg_in_box(*sg, b) == 0.0, "{tree} {size} {style}: {label:?} {b:?} is crossed by the branch {sg:?}");
                            }
                        }
                    }
                }
            }
        }
        // the rectangular tree is unchanged: no halo, the label above-left of the fork
        let rect = render_of(&[s("tree", "((Human, Chimp)Great apes, Gorilla)")]);
        assert!(!rect.contains(r##"stroke="#fff""##), "the rectangular tree changed");
    }

    #[test]
    fn a_latin_tree_renders_byte_for_byte_as_before() {
        // (round 8) the order-line rework applies only when a name is not Latin: a Latin tree's SVG must be exactly what
        // the frozen round-7 build (80b2eb1) drew, every size, style and shape of the examples. The hashes are FNV-1a 64
        // of those frozen renders, the census's own hash (the Medium Colour default is the census entry). Expected
        // exceptions, not listed: a slanted labelled ancestor (halo, placement), a wrapped line (its comma), and a
        // name the conservative width says could clip (the canvas widens).
        fn fnv64(s: &str) -> u64 {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in s.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
            h
        }
        let frozen: &[(&str, &str, &str, &str, u64)] = &[
            ("(((Human, Chimp), Gorilla), Orangutan)", "Small", "Colour", "rectangular", 0xaaf7bf8633d380b3),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Small", "Print", "rectangular", 0xb9efce3e4487c077),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Small", "Colour", "slanted", 0x70d7bdcce8780f6a),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Small", "Print", "slanted", 0x7064d137c578f396),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Medium", "Colour", "rectangular", 0x4041fa1d6b9d93f9),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Medium", "Print", "rectangular", 0x593abe211d8dc2b5),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Medium", "Colour", "slanted", 0xc9c65aec02c60842),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Medium", "Print", "slanted", 0x8ebdf29a1544db86),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Large", "Colour", "rectangular", 0x834922361c831abf),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Large", "Print", "rectangular", 0x6026bb6278e65017),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Large", "Colour", "slanted", 0x1e3c43121fa809aa),
            ("(((Human, Chimp), Gorilla), Orangutan)", "Large", "Print", "slanted", 0x5140bcc0e22775aa),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Small", "Colour", "rectangular", 0xa971bd086723df55),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Small", "Print", "rectangular", 0xab044c6b36660693),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Small", "Colour", "slanted", 0x014db5c0adeedf15),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Small", "Print", "slanted", 0xf0209f04b567d953),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Medium", "Colour", "rectangular", 0x2784d3aa37522a5d),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Medium", "Print", "rectangular", 0x8cff41a8165d1c2b),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Medium", "Colour", "slanted", 0xaa33b7a4ba12f599),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Medium", "Print", "slanted", 0x9caf767a3ae4ce37),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Large", "Colour", "rectangular", 0x31efd4c6f7c34910),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Large", "Print", "rectangular", 0x78925f4ea6c9dc2e),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Large", "Colour", "slanted", 0x7b4a9b6b09fb5606),
            ("(((Lizard, Bird), (Frog, Fish)), Lamprey)", "Large", "Print", "slanted", 0x31fc76cb9b93ee24),
            ("(Red, Blue, Green, Yellow)", "Small", "Colour", "rectangular", 0x8a1b7f7dac9651f9),
            ("(Red, Blue, Green, Yellow)", "Small", "Print", "rectangular", 0xb645fbd9c209e875),
            ("(Red, Blue, Green, Yellow)", "Small", "Colour", "slanted", 0x51b7c9352efb7755),
            ("(Red, Blue, Green, Yellow)", "Small", "Print", "slanted", 0x6d1907e22b024501),
            ("(Red, Blue, Green, Yellow)", "Medium", "Colour", "rectangular", 0x6a4baad1f4b75613),
            ("(Red, Blue, Green, Yellow)", "Medium", "Print", "rectangular", 0x984cd94738f7da17),
            ("(Red, Blue, Green, Yellow)", "Medium", "Colour", "slanted", 0xf5317667ef606d10),
            ("(Red, Blue, Green, Yellow)", "Medium", "Print", "slanted", 0x15f5fa3b0952aa54),
            ("(Red, Blue, Green, Yellow)", "Large", "Colour", "rectangular", 0x5da0bd4a1136e30e),
            ("(Red, Blue, Green, Yellow)", "Large", "Print", "rectangular", 0x994d85f6df66800e),
            ("(Red, Blue, Green, Yellow)", "Large", "Colour", "slanted", 0x62fd7f9537e4a8af),
            ("(Red, Blue, Green, Yellow)", "Large", "Print", "slanted", 0xcf7e7ce1fca40da7),
            ("((Human, Chimp)Great apes, Gorilla)", "Small", "Colour", "rectangular", 0xab62decb939b7b09),
            ("((Human, Chimp)Great apes, Gorilla)", "Small", "Print", "rectangular", 0x261a6b50f5c1d9f7),
            ("((Human, Chimp)Great apes, Gorilla)", "Medium", "Colour", "rectangular", 0x439d6f31abe7bb1e),
            ("((Human, Chimp)Great apes, Gorilla)", "Medium", "Print", "rectangular", 0x2a19485f5fbccb94),
            ("((Human, Chimp)Great apes, Gorilla)", "Large", "Colour", "rectangular", 0x3a0bdb026cc22741),
            ("((Human, Chimp)Great apes, Gorilla)", "Large", "Print", "rectangular", 0xba00656302f5702f),
            ("((A, B), (C, D));", "Small", "Colour", "rectangular", 0x349ca13e0e19ab69),
            ("((A, B), (C, D));", "Small", "Print", "rectangular", 0x98ca4fbac2c06831),
            ("((A, B), (C, D));", "Small", "Colour", "slanted", 0xdf54631db555a592),
            ("((A, B), (C, D));", "Small", "Print", "slanted", 0x8a2037f0be3749a2),
            ("((A, B), (C, D));", "Medium", "Colour", "rectangular", 0x0a09a2caeeb7fc2d),
            ("((A, B), (C, D));", "Medium", "Print", "rectangular", 0xf4dc9bc3d72236f5),
            ("((A, B), (C, D));", "Medium", "Colour", "slanted", 0xe1191458af61e9ec),
            ("((A, B), (C, D));", "Medium", "Print", "slanted", 0x9d898227e8348dec),
            ("((A, B), (C, D));", "Large", "Colour", "rectangular", 0x71dc8a97d55242ac),
            ("((A, B), (C, D));", "Large", "Print", "rectangular", 0x350a2955a06dd218),
            ("((A, B), (C, D));", "Large", "Colour", "slanted", 0x7cacdb9647cdc0f7),
            ("((A, B), (C, D));", "Large", "Print", "slanted", 0xfd4b09f819c87bfb),
            ("(A, B, C, D, E, F, G, H)", "Small", "Colour", "rectangular", 0x24592e6a4abf7082),
            ("(A, B, C, D, E, F, G, H)", "Small", "Print", "rectangular", 0xf0a833d5d15633ea),
            ("(A, B, C, D, E, F, G, H)", "Small", "Colour", "slanted", 0x738c62f1eda6e180),
            ("(A, B, C, D, E, F, G, H)", "Small", "Print", "slanted", 0xd442ca637d766a40),
            ("(A, B, C, D, E, F, G, H)", "Medium", "Colour", "rectangular", 0x92a74ff48774f0dc),
            ("(A, B, C, D, E, F, G, H)", "Medium", "Print", "rectangular", 0x665648daf35941ac),
            ("(A, B, C, D, E, F, G, H)", "Medium", "Colour", "slanted", 0xc0deddceddf67090),
            ("(A, B, C, D, E, F, G, H)", "Medium", "Print", "slanted", 0xe79570c06ea5e010),
            ("(A, B, C, D, E, F, G, H)", "Large", "Colour", "rectangular", 0x736780cce7fda399),
            ("(A, B, C, D, E, F, G, H)", "Large", "Print", "rectangular", 0x586b9696ba4b2b6d),
            ("(A, B, C, D, E, F, G, H)", "Large", "Colour", "slanted", 0x250b31a3e830e059),
            ("(A, B, C, D, E, F, G, H)", "Large", "Print", "slanted", 0x4bf1aa78f175642d),
            ("(((((A, B), C), D), E), F)", "Small", "Colour", "rectangular", 0x5586d7be9ef14f53),
            ("(((((A, B), C), D), E), F)", "Small", "Print", "rectangular", 0x869fe682125302f3),
            ("(((((A, B), C), D), E), F)", "Small", "Colour", "slanted", 0xd5778333d44a6784),
            ("(((((A, B), C), D), E), F)", "Small", "Print", "slanted", 0x4b9a9a95d8e74a6c),
            ("(((((A, B), C), D), E), F)", "Medium", "Colour", "rectangular", 0x5c2f327a7c04d888),
            ("(((((A, B), C), D), E), F)", "Medium", "Print", "rectangular", 0xe3eaa17c1d92a89c),
            ("(((((A, B), C), D), E), F)", "Medium", "Colour", "slanted", 0xa7979e7469961517),
            ("(((((A, B), C), D), E), F)", "Medium", "Print", "slanted", 0xe6a2d2af56651593),
            ("(((((A, B), C), D), E), F)", "Large", "Colour", "rectangular", 0xb2091346769e9bcd),
            ("(((((A, B), C), D), E), F)", "Large", "Print", "rectangular", 0xd0d6c0cb1a39d15d),
            ("(((((A, B), C), D), E), F)", "Large", "Colour", "slanted", 0x62fdf88cc5cdddf6),
            ("(((((A, B), C), D), E), F)", "Large", "Print", "slanted", 0x40b9fb2618235e7e),
            ("(A, B", "Small", "Colour", "rectangular", 0x3b7eb918f2266409),
            ("(A, B", "Small", "Print", "rectangular", 0x6716b5c40d1212ae),
            ("(A, B", "Small", "Colour", "slanted", 0x3b7eb918f2266409),
            ("(A, B", "Small", "Print", "slanted", 0x6716b5c40d1212ae),
            ("(A, B", "Medium", "Colour", "rectangular", 0x2a0bb0a022a2b428),
            ("(A, B", "Medium", "Print", "rectangular", 0x21debb369b93b0fd),
            ("(A, B", "Medium", "Colour", "slanted", 0x2a0bb0a022a2b428),
            ("(A, B", "Medium", "Print", "slanted", 0x21debb369b93b0fd),
            ("(A, B", "Large", "Colour", "rectangular", 0xa630f328140185ba),
            ("(A, B", "Large", "Print", "rectangular", 0x86148b13dd6d1a29),
            ("(A, B", "Large", "Colour", "slanted", 0xa630f328140185ba),
            ("(A, B", "Large", "Print", "slanted", 0x86148b13dd6d1a29),
        ];
        for (tree, size, style, shape, want) in frozen {
            let svg = render_of(&[s("tree", tree), s("label_size", size), s("style", style), s("shape", shape)]);
            assert_eq!(fnv64(&svg), *want, "{tree:?} {size} {style} {shape} no longer renders as the frozen build did:\n{svg}");
        }
    }

    #[test]
    fn a_tree_cut_at_the_text_cap_says_it_is_too_long() {
        // (round 6 minor) the shared 500-character text cap cut the typed tree mid-name, and the page blamed the
        // brackets. It must name the real cause.
        let long = format!("({})", (0..130).map(|i| format!("S{i}")).collect::<Vec<_>>().join(", "));
        let p = with(&[s("tree", &long)]);
        assert_eq!(p.s("tree").chars().count(), MAX_TREE_CHARS, "the fixture is not cut at the cap");
        let t = texts(&render_of(&[s("tree", &long)]));
        assert!(t.contains("The tree is too long"), "{t}");
        assert!(!t.contains("A bracket is never closed"), "{t}");
        assert!(!t.contains("until the brackets balance"), "{t}");
        assert!(warnings(&p).iter().any(|w| w.contains("too long")), "{:?}", warnings(&p));
        // a tree under the cap still draws, and a genuinely unbalanced one still blames the brackets
        let ok = texts(&render_of(&[s("tree", "(A, B)")]));
        assert!(ok.contains("2 leaves"), "{ok}");
        assert!(texts(&render_of(&[s("tree", "(A, B")])).contains("A bracket is never closed"), "{}", texts(&render_of(&[s("tree", "(A, B")])));
    }

    #[test]
    fn print_is_neutral_grey_only() {
        let svg = render_of(&[s("style", "Print")]);
        for line in svg.lines().filter(|x| x.contains("stroke=\"#") || x.contains("fill=\"#")) {
            for part in line.split('"').filter(|x| x.starts_with('#') && x.len() == 7 && x[1..].chars().all(|c| c.is_ascii_hexdigit())) {
                let (r, g, bl) = (
                    u8::from_str_radix(&part[1..3], 16).unwrap(),
                    u8::from_str_radix(&part[3..5], 16).unwrap(),
                    u8::from_str_radix(&part[5..7], 16).unwrap(),
                );
                assert!(r == g && g == bl, "Print draws a hue: {part} in {line}");
            }
        }
    }

    /// Writes every case (Colour and Print, both shapes) to $VERSHION_PNG_DIR.
    #[test]
    fn cladogram_pngs() {
        let Ok(dir) = std::env::var("VERSHION_PNG_DIR") else { return };
        let s2 = |k: &'static str, v: &str| (k, Value::S(v.to_string()));
        let mut cases: Vec<(String, Vec<(&'static str, Value)>)> = vec![
            ("default".into(), vec![]),
            ("large".into(), vec![s2("label_size", "Large")]),
            ("slanted".into(), vec![s2("shape", "slanted")]),
            ("wide".into(), vec![s2("tree", "(A, B, C, D, E, F, G, H)")]),
            ("deep".into(), vec![s2("tree", "(((((A, B), C), D), E), F)")]),
            ("named".into(), vec![s2("tree", "((Homo sapiens, Pan troglodytes)Homininae, Gorilla gorilla)Hominidae")]),
            ("spaces".into(), vec![s2("tree", "(Homo sapiens, Pan troglodytes, Gorilla gorilla)")]),
            ("bad".into(), vec![s2("tree", "(A, B")]),
        ];
        for (idx, (_, l)) in examples(ID).unwrap().into_iter().map(|e| (e.name.to_string(), e.params)).enumerate() { cases.push((format!("ex{idx}"), l)); }
        for (tag, list) in cases {
            for (kind, extra) in [("colour", vec![]), ("print", vec![s2("style", "Print")])] {
                let mut l = list.clone();
                l.extend(extra);
                let svg = render_of(&l);
                std::fs::write(format!("{dir}/clado-{tag}-{kind}.png"), to_png(&svg, 1.3).unwrap()).unwrap();
                if kind == "print" {
                    let (w, h, px) = to_rgba(&svg, 1.3).unwrap();
                    let buf: Vec<u8> = px.chunks(4).map(|c| { let a = c[3] as f64 / 255.0; let l = (0.299 * c[0] as f64 + 0.587 * c[1] as f64 + 0.114 * c[2] as f64) * a + 255.0 * (1.0 - a); if l < 0.66 * 255.0 { 0 } else { 255 } }).collect();
                    image::GrayImage::from_raw(w, h, buf).unwrap().save(format!("{dir}/clado-{tag}-print-bw66.png")).unwrap();
                }
            }
        }
    }
}
