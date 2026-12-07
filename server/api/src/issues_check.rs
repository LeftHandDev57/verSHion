//! "Is this already known?" before a report is filed: a port of seSHion's `lib/issue-check-core.ts`
//! word-overlap step (stop words, crude stemming, cosine over word sets with the title counted twice,
//! the 0.18 shortlist floor and the 0.55 words-only bar). seSHion then asks a decision model; verSHion
//! has no model here (that would be a paid call per report), so only an unmistakable overlap counts,
//! exactly as seSHion answers when it has no key.
use std::collections::HashSet;

const STOP: &str = "the and for but not you your yours with this that these those there their they them then than \
    from into onto over under when what which who whom why how where was were are is be been being \
    has have had having does did doing done can cant could would should will wont just like really \
    very some any all also only even still much more most other about after before again here its \
    it's im ive dont doesnt didnt isnt wasnt arent get got gets getting make makes made thing things \
    stuff please thanks thank help want wants wanted need needs one two lot lots way try tried trying \
    page site vershion work works working worked happen happens happened something anything nothing \
    because while each every same instead able use used using see seen saw says said tell know";

/// Below this nothing is "close".
pub const SHORTLIST_MIN: f64 = 0.18;
/// How many candidates are kept.
pub const SHORTLIST_MAX: usize = 6;
/// Without a model, only an overlap this strong is shown as a match.
pub const WORDS_ONLY_MIN: f64 = 0.55;

/// Crude English stemming: enough that "figures"/"figure" and "clicking"/"clicked" meet.
fn stem(w: &str) -> String {
    let n = w.chars().count();
    if n > 5 && w.ends_with("ing") {
        return w[..w.len() - 3].to_string();
    }
    if n > 4 && w.ends_with("ed") {
        return w[..w.len() - 2].to_string();
    }
    if n > 4 && w.ends_with("es") && !w.ends_with("ses") {
        return w[..w.len() - 1].to_string();
    }
    if n > 3 && w.ends_with('s') && !w.ends_with("ss") {
        return w[..w.len() - 1].to_string();
    }
    w.to_string()
}

/// Lower-case content words of 3+ letters (digits kept: "2.4", "3d"), stop words out, stemmed.
pub fn words(text: &str) -> HashSet<String> {
    let stop: HashSet<&str> = STOP.split_whitespace().collect();
    let lower = text.to_lowercase();
    let mut out = HashSet::new();
    for raw in lower.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.')) {
        let w = raw.trim_matches('.');
        if w.is_empty() || (w.len() < 3 && !w.bytes().any(|b| b.is_ascii_digit())) || stop.contains(w) {
            continue;
        }
        out.insert(stem(w));
    }
    out
}

/// How much two texts talk about the same things, 0..1 (seSHion's `overlapScore`).
pub fn overlap_score(q_title: &str, q_text: &str, c_title: &str, c_text: &str) -> f64 {
    let qt = words(q_title);
    let qa: HashSet<String> = qt.iter().cloned().chain(words(q_text)).collect();
    let ct = words(c_title);
    let ca: HashSet<String> = ct.iter().cloned().chain(words(c_text)).collect();
    if qa.is_empty() || ca.is_empty() {
        return 0.0;
    }
    let (mut shared, mut shared_title) = (0usize, 0usize);
    for w in &qa {
        if ca.contains(w) {
            shared += 1;
            if qt.contains(w) || ct.contains(w) {
                shared_title += 1;
            }
        }
    }
    if shared < 2 {
        return 0.0;
    }
    let base = shared as f64 / ((qa.len() * ca.len()) as f64).sqrt();
    let title_bonus = (shared_title as f64 / ((qt.len().max(1) * ct.len().max(1)) as f64).sqrt()).min(1.0);
    (0.7 * base + 0.3 * title_bonus).min(1.0)
}

/// One report a new one might repeat.
pub struct Candidate {
    pub id: i64,
    pub title: String,
    pub text: String,
}

/// The best candidate when its overlap clears the words-only bar (seSHion's `shortlist` + `wordsOnlyVerdict`).
pub fn best_match<'a>(title: &str, message: &str, candidates: &'a [Candidate]) -> Option<(&'a Candidate, f64)> {
    let mut scored: Vec<(&Candidate, f64)> = candidates.iter().map(|c| (c, overlap_score(title, message, &c.title, &c.text))).filter(|(_, s)| *s >= SHORTLIST_MIN).collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(SHORTLIST_MAX);
    scored.into_iter().next().filter(|(_, s)| *s >= WORDS_ONLY_MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_and_stop_words_match_seshion() {
        let w = words("The figures were clicking, clicked and 2.4 boxes.");
        assert!(w.contains("figur") || w.contains("figure"), "{w:?}");
        assert!(w.contains("click") && w.contains("2.4") && w.contains("boxe"), "{w:?}");
        assert!(!w.contains("the") && !w.contains("were"));
    }

    #[test]
    fn a_near_copy_matches_and_a_topic_neighbour_does_not() {
        let known = [
            Candidate { id: 1, title: "Import drops the second page of a worksheet".into(), text: "Importing a two page worksheet PDF only keeps page one questions.".into() },
            Candidate { id: 2, title: "Graph labels overlap".into(), text: "Axis labels collide on small graphs.".into() },
        ];
        let hit = best_match("Import drops second page", "My two page worksheet import only kept the first page questions.", &known);
        assert_eq!(hit.map(|(c, _)| c.id), Some(1));
        assert!(best_match("Export to Canvas fails", "The Canvas export shows an error.", &known).is_none());
        assert_eq!(overlap_score("a", "b", "c", "d"), 0.0);
    }
}
