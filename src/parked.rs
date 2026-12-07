//! Question drafts set aside while the teacher went to buy credits (Make editable with AI, Buy credits).
//! A draft opens again, unsaved edits and all, the next time its bank is on screen. Several can wait at once
//! (none is ever replaced), and they are kept in the store (`parked_drafts.json`) so quitting the app before
//! going back to the bank loses nothing.
use crate::model::{Id, ImageRef, Question};
use crate::qedit::Draft;
use crate::store::CropSource;
use serde::{Deserialize, Serialize};

pub const DOC: &str = "parked_drafts.json";

/// One draft as the store keeps it: the question as it stands in the editor, and what the editor keeps beside it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Saved {
    bank_id: Id,
    /// None: a question not saved yet.
    qid: Option<Id>,
    question: Question,
    #[serde(default)]
    original_image: Option<ImageRef>,
    #[serde(default)]
    crop_source: Option<CropSource>,
}

fn to_saved(d: &Draft) -> Saved {
    Saved { bank_id: d.bank_id.clone(), qid: d.qid.clone(), question: d.build_question(None), original_image: d.original_image.clone(), crop_source: d.crop_source.clone() }
}

fn from_saved(s: Saved) -> Draft {
    let mut d = Draft::from_question(s.bank_id, &s.question);
    d.qid = s.qid;
    d.original_image = s.original_image;
    d.crop_source = s.crop_source;
    d
}

/// The drafts waiting, as the store has them.
pub fn load() -> Vec<Draft> {
    crate::store::with_backend(|b| load_in(b))
}

pub fn load_in(b: &dyn crate::store::Backend) -> Vec<Draft> {
    b.read_doc(DOC).and_then(|bytes| serde_json::from_slice::<Vec<Saved>>(&bytes).ok()).unwrap_or_default().into_iter().map(from_saved).collect()
}

/// Keeps the list in the store (an empty list too, so a draft taken back does not return on the next start).
pub fn save(drafts: &[Draft]) {
    crate::store::with_backend(|b| save_in(b, drafts))
}

pub fn save_in(b: &dyn crate::store::Backend, drafts: &[Draft]) {
    let saved: Vec<Saved> = drafts.iter().map(to_saved).collect();
    let written = serde_json::to_vec(&saved).map_err(|e| e.to_string()).and_then(|bytes| b.write_doc(DOC, &bytes));
    if let Err(e) = written {
        eprintln!("parked drafts not saved: {e}");
    }
}

/// Sets `d` aside (never replacing another) and keeps the list.
pub fn park(drafts: &mut Vec<Draft>, d: Draft) {
    drafts.push(d);
    save(drafts);
}

/// The first draft waiting for `bank_id`, taken out of the list (kept).
pub fn take_for(drafts: &mut Vec<Draft>, bank_id: &str) -> Option<Draft> {
    let d = take_first(drafts, bank_id)?;
    save(drafts);
    Some(d)
}

fn take_first(drafts: &mut Vec<Draft>, bank_id: &str) -> Option<Draft> {
    let at = drafts.iter().position(|d| d.bank_id == bank_id)?;
    Some(drafts.remove(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(bank: &str, qid: Option<&str>, stem: &str) -> Draft {
        let q = crate::model::Question {
            id: qid.unwrap_or("tmp").into(),
            stem: stem.into(),
            kind: crate::model::Kind::Short { sample: String::new() },
            points: None,
            difficulty: None,
            topics: vec![],
            image: Some(ImageRef { file: "media/abc.png".into(), width: 4, height: 3 }),
            explanation: None,
            figure: None,
            created: 1,
            modified: 1,
        };
        let mut d = Draft::from_question(bank.into(), &q);
        d.qid = qid.map(str::to_string);
        d
    }

    /// Review finding 5: a second Buy credits never replaces the first draft set aside, and all of them outlive a
    /// restart (written to the store each time the list changes).
    #[test]
    fn drafts_set_aside_are_all_kept_and_survive_a_restart() {
        let tmp = std::env::temp_dir().join(format!("vs-parked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let store = crate::store::FsBackend::new(tmp);
        let mut waiting = Vec::new();
        for d in [draft("b1", Some("q1"), "First unsaved edit."), draft("b2", None, "A new question not saved yet."), draft("b1", Some("q9"), "Second draft of the same bank.")] {
            waiting.push(d);
            save_in(&store, &waiting);
        }
        assert_eq!(waiting.len(), 3, "none replaced");
        // the app quits and starts again
        let mut again = load_in(&store);
        assert_eq!(again.iter().map(|d| d.stem.as_str()).collect::<Vec<_>>(), ["First unsaved edit.", "A new question not saved yet.", "Second draft of the same bank."]);
        assert_eq!(again[1].qid, None, "a new question stays new");
        assert_eq!(again[0].image.as_ref().map(|i| i.file.as_str()), Some("media/abc.png"));
        // opening bank b1 takes its first draft back; the rest wait, also after another restart
        let back = take_first(&mut again, "b1").unwrap();
        save_in(&store, &again);
        assert_eq!((back.qid.as_deref(), back.stem.as_str()), (Some("q1"), "First unsaved edit."));
        let left = load_in(&store);
        assert_eq!(left.iter().map(|d| d.bank_id.as_str()).collect::<Vec<_>>(), ["b2", "b1"]);
        assert!(take_first(&mut again, "nope").is_none());
    }
}
