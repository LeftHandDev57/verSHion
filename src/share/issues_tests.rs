//! The issues panel against a scripted server: the model's requests and what it does with the answers,
//! then the dialog, the Reports page and the triage drawn in egui_kittest.
use super::*;
use crate::model::ImageRef;
use std::sync::Mutex;

const ME: &str = "t1@school.test";

/// A scripted `/issues` server: it records every call and answers from `answer`.
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<(Method, String, Option<Value>)>>,
    /// (method, path) -> answers in turn (the last one repeats).
    script: Mutex<HashMap<(String, String), Vec<Reply>>>,
}

fn m_name(m: Method) -> &'static str {
    match m {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Delete => "DELETE",
        _ => "OTHER",
    }
}

impl Fake {
    fn on(&self, method: &str, path: &str, status: u16, json: Value) {
        self.script.lock().unwrap().entry((method.into(), path.into())).or_default().push(Reply { status, json, bytes: vec![] });
    }
    fn on_bytes(&self, path: &str, bytes: &[u8]) {
        self.script.lock().unwrap().entry(("GET".into(), path.into())).or_default().push(Reply { status: 200, json: Value::Null, bytes: bytes.to_vec() });
    }
    fn calls_to(&self, method: &str, path: &str) -> Vec<Option<Value>> {
        self.calls.lock().unwrap().iter().filter(|(m, p, _)| m_name(*m) == method && p == path).map(|(_, _, b)| b.clone()).collect()
    }
}

impl IssuesBackend for Fake {
    fn call(&self, method: Method, path: String, body: Option<Value>, _binary: bool) -> LocalFuture<'_, Result<Reply, String>> {
        self.calls.lock().unwrap().push((method, path.clone(), body));
        let mut s = self.script.lock().unwrap();
        let r = match s.get_mut(&(m_name(method).to_string(), path)) {
            Some(q) if q.len() > 1 => q.remove(0),
            Some(q) if !q.is_empty() => q[0].clone(),
            _ => Reply { status: 404, json: json!({ "error": { "code": "not_found", "message": "Not found." } }), bytes: vec![] },
        };
        Box::pin(async move { Ok(r) })
    }
}

#[derive(Default)]
struct Queue {
    items: Mutex<BTreeMap<Id, FigureRequest>>,
    pictures: HashMap<String, Vec<u8>>,
}

impl FigureQueue for Queue {
    fn load(&self) -> BTreeMap<Id, FigureRequest> {
        self.items.lock().unwrap().clone()
    }
    fn remove(&self, id: &str) {
        self.items.lock().unwrap().remove(id);
    }
    fn picture(&self, file: &str) -> Option<Vec<u8>> {
        self.pictures.get(file).cloned()
    }
}

fn report(id: i64, kind: &str, title: &str, mine: bool, extra: Value) -> Value {
    let mut v = json!({ "id": id, "kind": kind, "title": title, "status": "open", "created_at": 1_000 + id, "mine": mine, "withdrawn": false,
        "message": format!("Steps for {title}."), "up": 0, "down": 0, "score": 0, "myVote": 0 });
    if let (Some(o), Value::Object(e)) = (v.as_object_mut(), extra) {
        o.extend(e);
    }
    v
}

fn list(reports: Vec<Value>, changed: usize, admin: bool) -> Value {
    json!({ "reports": reports, "changed": changed, "admin": admin })
}

fn fig_req(stem: &str, note: &str) -> FigureRequest {
    FigureRequest { question: Some("q-7".into()), crop: ImageRef { file: "media/abc.png".into(), width: 10, height: 10, worksheet_alt: None }, stem: stem.into(), note: note.into(), time: 1, sent: false }
}

struct World {
    m: IssuesModel,
    fake: Arc<Fake>,
    queue: Arc<Queue>,
}

fn world(setup: impl FnOnce(&Fake, &mut Queue)) -> World {
    let fake = Arc::new(Fake::default());
    let mut queue = Queue::default();
    setup(&fake, &mut queue);
    let queue = Arc::new(queue);
    let m = IssuesModel::new(Runner::Inline, queue.clone());
    World { m, fake, queue }
}

impl World {
    fn frame(&mut self) {
        let b: Arc<dyn IssuesBackend> = self.fake.clone();
        self.m.frame(Some(b), Some(ME));
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }
}

#[test]
fn signing_in_reads_the_list_once_and_the_badge_counts_changes_until_the_page_opens() {
    let mut w = world(|f, _| {
        f.on("GET", "/issues", 200, list(vec![report(1, "bug", "Mine", true, json!({ "changed": true }))], 1, false));
        f.on("POST", "/issues/seen", 200, json!({ "ok": true }));
    });
    w.m.frame(None, None);
    assert!(!w.m.signed_in() && w.fake.calls.lock().unwrap().is_empty(), "signed out: no request at all");
    // the page was already open when the sign-in arrived: "seen" still goes once the list is in
    w.m.open_page();
    w.frames(3);
    assert_eq!(w.m.badge(), 0, "seen");
    assert_eq!(w.fake.calls_to("POST", "/issues/seen").len(), 1);
    assert!(w.fake.calls_to("GET", "/issues").len() >= 1);
    // another account: nothing of the first one stays
    let b: Arc<dyn IssuesBackend> = w.fake.clone();
    w.m.frame(Some(b), Some("t2@school.test"));
    assert!(w.m.list.is_none() || w.m.account.as_deref() == Some("t2@school.test"));
}

#[test]
fn the_badge_stays_until_the_reports_page_opens() {
    let mut w = world(|f, _| {
        f.on("GET", "/issues", 200, list(vec![report(1, "bug", "Mine", true, json!({ "changed": true }))], 1, false));
        f.on("GET", "/issues", 200, list(vec![report(1, "bug", "Mine", true, json!({}))], 0, false));
        f.on("POST", "/issues/seen", 200, json!({ "ok": true }));
    });
    w.frames(3);
    assert_eq!(w.m.badge(), 1);
    assert!(w.fake.calls_to("POST", "/issues/seen").is_empty());
    w.m.open_page();
    w.frame();
    assert_eq!(w.m.badge(), 0, "the page opened: seen");
    w.frames(3);
    assert_eq!(w.fake.calls_to("POST", "/issues/seen").len(), 1);
    assert_eq!(w.fake.calls_to("GET", "/issues").len(), 2, "the page reads the list again");
    assert_eq!(w.m.badge(), 0);
}

#[test]
fn send_report_checks_first_then_files_with_the_context() {
    let mut w = world(|f, _| {
        f.on("GET", "/issues", 200, list(vec![], 0, false));
        f.on("POST", "/issues/check", 200, json!({ "match": null, "checked": true }));
        f.on("POST", "/issues", 201, json!({ "id": 9, "ok": true }));
    });
    w.frame();
    w.m.draft.kind = 1;
    w.m.draft.title = "Grid snaps oddly".into();
    w.m.draft.message = "It snaps to halves only.".into();
    w.m.draft.shot = Some(Shot { bytes: b"\x89PNGxx".to_vec(), width: 1, height: 1 });
    assert!(!w.m.draft.notify, "email is opt-in");
    w.m.draft.notify = true;
    w.m.submit(json!({ "screen": "Bank", "bank": "Unit 3" }));
    w.frames(3);
    let check = w.fake.calls_to("POST", "/issues/check");
    assert_eq!(check[0].as_ref().unwrap()["kind"], "quirk");
    let sent = w.fake.calls_to("POST", "/issues");
    let b = sent[0].as_ref().unwrap();
    assert_eq!((b["kind"].as_str(), b["title"].as_str(), b["context"]["bank"].as_str(), b["notify"].as_bool()), (Some("quirk"), Some("Grid snaps oddly"), Some("Unit 3"), Some(true)));
    assert_eq!(b["screenshot"], crate::bankexport::b64_encode(b"\x89PNGxx"));
    assert_eq!(w.m.draft.stage, Stage::Done);
}

#[test]
fn a_known_report_offers_the_vote_and_send_anyway_carries_the_hint() {
    let known = json!({ "match": { "source": "report", "id": 4, "title": "Import drops page two", "outcome": "in-progress", "detail": "Working on it.", "mine": false }, "checked": true });
    let mut w = world(|f, _| {
        f.on("GET", "/issues", 200, list(vec![report(4, "bug", "Import drops page two", false, json!({}))], 0, false));
        f.on("POST", "/issues/check", 200, known.clone());
        f.on("POST", "/issues/4/vote", 200, json!({ "ok": true, "up": 1, "down": 0, "score": 1, "myVote": 1 }));
        f.on("POST", "/issues", 201, json!({ "id": 5 }));
    });
    w.frame();
    w.m.draft.title = "Second page lost".into();
    w.m.draft.message = "Two page import lost page two.".into();
    w.m.submit(json!({}));
    w.frames(2);
    let Stage::Known(k) = w.m.draft.stage.clone() else { panic!("{:?}", w.m.draft.stage) };
    assert_eq!((k.id, k.outcome.as_str(), k.detail.as_deref()), (4, "in-progress", Some("Working on it.")));
    assert!(w.fake.calls_to("POST", "/issues").is_empty(), "nothing filed while it asks");
    // Back, then Send again: the same words are not checked twice, they go
    w.m.back_to_form();
    w.m.submit(json!({}));
    w.frames(2);
    assert_eq!(w.fake.calls_to("POST", "/issues/check").len(), 1);
    assert_eq!(w.fake.calls_to("POST", "/issues").len(), 1);
    // a fresh report past the match: "Add my vote" instead
    w.m.reset_draft();
    w.m.draft.title = "Page two missing".into();
    w.m.draft.message = "Lost the second page.".into();
    w.m.submit(json!({}));
    w.frames(2);
    w.m.vote_for_known();
    w.frames(2);
    assert_eq!(w.fake.calls_to("POST", "/issues/4/vote")[0].as_ref().unwrap()["vote"], 1);
    assert_eq!(w.m.draft.stage, Stage::Voted);
    // send anyway: the admin sees it came past a match
    w.m.reset_draft();
    w.m.draft.title = "Page two gone again".into();
    w.m.draft.message = "Still loses page two.".into();
    w.m.submit(json!({ "screen": "Import" }));
    w.frames(2);
    w.m.send_anyway();
    w.frames(2);
    let last = w.fake.calls_to("POST", "/issues").pop().unwrap().unwrap();
    assert_eq!(last["context"]["possibleRepeatOf"]["id"], 4);
    assert_eq!(last["context"]["screen"], "Import");
}

#[test]
fn a_refused_report_returns_to_the_form_with_the_servers_words() {
    let mut w = world(|f, _| {
        f.on("GET", "/issues", 200, list(vec![], 0, false));
        f.on("POST", "/issues/check", 200, json!({ "match": null }));
        f.on("POST", "/issues", 429, json!({ "error": { "code": "too_many_open", "message": "You have a lot of open reports already. They will be triaged soon — try again later." } }));
    });
    w.frame();
    w.m.draft.title = "abc".into();
    w.m.draft.message = "def".into();
    assert!(w.m.draft.ready());
    w.m.draft.title = "ab".into();
    assert!(!w.m.draft.ready(), "seSHion's 3-character title");
    w.m.draft.title = "abc".into();
    w.m.submit(json!({}));
    w.frames(3);
    assert_eq!(w.m.draft.stage, Stage::Form);
    assert_eq!(w.m.draft.error.as_deref(), Some("You have a lot of open reports already. They will be triaged soon — try again later."));
}

#[test]
fn a_thumb_counts_at_once_and_goes_back_when_refused() {
    let mut w = world(|f, _| {
        f.on("GET", "/issues", 200, list(vec![report(2, "bug", "Theirs", false, json!({ "up": 2 }))], 0, false));
        f.on("POST", "/issues/2/vote", 500, json!({}));
        f.on("POST", "/issues/2/vote", 200, json!({ "up": 3, "down": 0, "myVote": 1 }));
    });
    w.frames(2);
    w.m.press_thumb(2, 1);
    // inline: the answer is already waiting; before the next frame the optimistic count shows
    assert_eq!(w.m.list.as_ref().unwrap().get(2).unwrap().up, 3);
    w.frame();
    let r = w.m.list.as_ref().unwrap().get(2).unwrap();
    assert_eq!((r.up, r.my_vote), (2, 0), "refused: back as it was");
    assert!(w.m.action_error.is_some());
    w.m.press_thumb(2, 1);
    w.frame();
    assert_eq!(w.m.list.as_ref().unwrap().get(2).unwrap().my_vote, 1);
    // pressing the active thumb again clears the vote
    w.fake.on("POST", "/issues/2/vote", 200, json!({ "up": 2, "down": 0, "myVote": 0 }));
    w.m.press_thumb(2, 1);
    assert_eq!(w.fake.calls_to("POST", "/issues/2/vote").last().unwrap().as_ref().unwrap()["vote"], 0);
}

#[test]
fn the_reports_page_ranks_worst_first_hides_others_withdrawn_and_narrows_to_yours() {
    let mut w = world(|f, _| {
        f.on(
            "GET",
            "/issues",
            200,
            list(
                vec![
                    report(1, "bug", "Low", false, json!({ "up": 0 })),
                    report(2, "quirk", "High", false, json!({ "up": 3 })),
                    report(3, "bug", "Mine withdrawn", true, json!({ "withdrawn": true })),
                    report(4, "bug", "Theirs withdrawn", false, json!({ "withdrawn": true, "up": 9 })),
                ],
                0,
                false,
            ),
        );
    });
    w.frames(2);
    let ids: Vec<i64> = w.m.ranked().iter().map(|r| r.id).collect();
    assert_eq!(ids, vec![2, 3, 1]);
    w.m.only_mine = true;
    assert_eq!(w.m.ranked().iter().map(|r| r.id).collect::<Vec<_>>(), vec![3]);
    assert_eq!(w.m.mine_count(), 1);
}

#[test]
fn triage_filters_sorts_and_keeps_the_reply_out_of_a_plain_status_flip() {
    let mut w = world(|f, _| {
        f.on(
            "GET",
            "/issues",
            200,
            list(
                vec![
                    report(1, "bug", "Old open", false, json!({ "created_at": 10, "reporter_email": "a@x.test" })),
                    report(2, "figure_request", "Figure request", false, json!({ "created_at": 20, "up": 2, "stem": "Find k", "resolution_note": "Drawing it." })),
                    report(3, "quirk", "Fixed one", false, json!({ "status": "fixed", "created_at": 30 })),
                ],
                0,
                true,
            ),
        );
        f.on("POST", "/issues/2/status", 200, json!({ "ok": true }));
    });
    w.frames(2);
    assert!(w.m.is_admin());
    assert_eq!(w.m.triaged().iter().map(|r| r.id).collect::<Vec<_>>(), vec![2, 1], "open by default, most voted first");
    assert_eq!((w.m.count("open"), w.m.count("fixed")), (2, 1));
    w.m.triage.status = None;
    w.m.triage.sort = Sort::Oldest;
    assert_eq!(w.m.triaged().iter().map(|r| r.id).collect::<Vec<_>>(), vec![1, 2, 3]);
    w.m.triage.kind = Some("figure_request");
    assert_eq!(w.m.triaged().len(), 1);
    w.m.triage.kind = None;
    w.m.triage.query = "a@x.test".into();
    assert_eq!(w.m.triaged().iter().map(|r| r.id).collect::<Vec<_>>(), vec![1], "the reporter is searchable");
    w.m.triage.query = "find k".into();
    assert_eq!(w.m.triaged().iter().map(|r| r.id).collect::<Vec<_>>(), vec![2], "every word must match, the stem too");
    w.m.set_status(2, "in-progress");
    w.frame();
    let flip = w.fake.calls_to("POST", "/issues/2/status")[0].clone().unwrap();
    assert_eq!(flip, json!({ "status": "in-progress" }), "no note key: the reply stays");
    assert_eq!(w.m.note_text(2), "Drawing it.");
    w.m.triage.notes.insert(2, "In the catalog now.".into());
    w.m.save_reply(2);
    w.frame();
    let save = w.fake.calls_to("POST", "/issues/2/status")[1].clone().unwrap();
    assert_eq!(save, json!({ "status": "in-progress", "note": "In the catalog now." }));
    assert_eq!(w.m.list.as_ref().unwrap().get(2).unwrap().resolution_note.as_deref(), Some("In the catalog now."));
}

#[test]
fn queued_figure_requests_go_on_sign_in_and_only_the_sent_ones_leave_the_queue() {
    let mut w = world(|f, q| {
        f.on("GET", "/issues", 200, list(vec![], 0, false));
        // the first goes in, the second is refused for now
        f.on("POST", "/issues", 201, json!({ "id": 11 }));
        f.on("POST", "/issues", 503, json!({ "error": { "code": "unavailable", "message": "Reports are not available right now." } }));
        q.pictures.insert("media/abc.png".into(), b"\x89PNGcrop".to_vec());
        q.items.lock().unwrap().insert("a".into(), fig_req("Find the slope of the line.", "linear graph"));
        q.items.lock().unwrap().insert("b".into(), fig_req("Label the cell parts.", ""));
    });
    w.m.frame(None, None);
    assert!(w.fake.calls.lock().unwrap().is_empty(), "signed out: they wait");
    w.frames(3);
    let sent = w.fake.calls_to("POST", "/issues");
    assert_eq!(sent.len(), 2);
    let first = sent[0].as_ref().unwrap();
    assert_eq!((first["kind"].as_str(), first["title"].as_str(), first["message"].as_str()), (Some("figure_request"), Some(FIGURE_TITLE), Some("linear graph")));
    assert_eq!((first["stem"].as_str(), first["question_id"].as_str()), (Some("Find the slope of the line."), Some("q-7")));
    assert_eq!(first["screenshot"], crate::bankexport::b64_encode(b"\x89PNGcrop"));
    assert!(!first["title"].as_str().unwrap().contains("slope"), "the public title never carries the stem");
    let left: Vec<Id> = w.queue.load().into_keys().collect();
    assert_eq!(left, vec!["b".to_string()], "the refused one stays for next time");
    assert_eq!(w.m.figure_sends.get("a"), Some(&FigureSend::Sent(11)));
    assert!(matches!(w.m.figure_sends.get("b"), Some(FigureSend::Kept(_))));
    w.frames(3);
    assert_eq!(w.fake.calls_to("POST", "/issues").len(), 2, "once per sign-in");
}

#[test]
fn a_request_this_figure_sends_now_when_signed_in_and_waits_when_not() {
    let mut w = world(|f, q| {
        f.on("GET", "/issues", 200, list(vec![], 0, false));
        f.on("POST", "/issues", 201, json!({ "id": 21 }));
        q.pictures.insert("media/abc.png".into(), b"\x89PNGcrop".to_vec());
    });
    w.m.send_figure("x".into(), &fig_req("Stem", "note"));
    assert!(matches!(w.m.figure_sends.get("x"), Some(FigureSend::Kept(_))), "signed out: kept");
    w.frames(2);
    w.queue.items.lock().unwrap().insert("y".into(), fig_req("Stem", "note"));
    w.m.send_figure("y".into(), &fig_req("Stem", "note"));
    w.frame();
    assert_eq!(w.m.figure_sends.get("y"), Some(&FigureSend::Sent(21)));
    assert!(w.queue.load().is_empty());
}

#[test]
fn screenshots_load_once_per_report() {
    let mut w = world(|f, _| {
        f.on("GET", "/issues", 200, list(vec![report(3, "bug", "Pic", true, json!({ "has_screenshot": true }))], 0, false));
        f.on_bytes("/issues/3/screenshot", b"\x89PNGshot");
    });
    w.frame();
    w.m.want_shot(3);
    w.m.want_shot(3);
    w.frame();
    assert_eq!(w.fake.calls_to("GET", "/issues/3/screenshot").len(), 1);
    assert_eq!(w.m.shots.get(&3), Some(&ShotState::Ready(Arc::new(b"\x89PNGshot".to_vec()))));
}

#[test]
fn the_wording_follows_seshion() {
    assert_eq!(KINDS.map(|k| (k.1, k.2)), [("Bug", "doesn't work"), ("Quirk", "works, but picky"), ("Improve", "wish it had")]);
    assert_eq!(known_text("fixed").0, "This was already fixed");
    assert_eq!(known_text("open").1, "Add your vote so it moves up the list.");
    assert_eq!(status_label("in-progress"), "In progress");
    assert_eq!(super::super::issues_ui::relative_time(0, 3 * 86_400_000), "3 days ago");
    assert_eq!(super::super::issues_ui::relative_time(0, 1_000), "1 second ago");
}

// ---- drawn ---------------------------------------------------------------------------------------

mod drawn {
    use super::*;
    use crate::share::issues_ui::{self, DialogOut};
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct S {
        w: World,
        out: DialogOut,
        dialog: bool,
    }

    fn harness<'a>(w: World, dialog: bool) -> Harness<'a, S> {
        let mut first = true;
        Harness::builder().with_size(egui::vec2(1100.0, 900.0)).build_ui_state(
            move |ui, s: &mut S| {
                if std::mem::take(&mut first) {
                    crate::theme::setup(ui.ctx());
                    ui.ctx().request_repaint();
                    return;
                }
                s.w.frame();
                if s.dialog {
                    let o = issues_ui::report_dialog(ui.ctx(), &mut s.w.m);
                    if o.send {
                        if matches!(s.w.m.draft.stage, Stage::Known(_)) {
                            s.w.m.send_anyway();
                        } else {
                            s.w.m.submit(json!({ "screen": "Bank" }));
                        }
                    }
                    if o != DialogOut::default() {
                        s.out = o;
                    }
                } else {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        issues_ui::reports_page(ui, &mut s.w.m);
                    });
                }
            },
            S { w, out: DialogOut::default(), dialog },
        )
    }

    /// Types into the text field named `label` (a single or multiline field, not the label above it).
    fn type_into(h: &mut Harness<'_, S>, label: &str, text: &str) {
        let field = |h: &Harness<'_, S>| {
            h.query_by_role_and_label(Role::TextInput, label).or_else(|| h.query_by_role_and_label(Role::MultilineTextInput, label)).map(|n| n.rect().center()).expect(label)
        };
        let at = field(h);
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.run();
        h.event(egui::Event::Text(text.into()));
        h.run();
    }

    #[test]
    fn the_dialog_posts_a_report_and_thanks() {
        let w = world(|f, _| {
            f.on("GET", "/issues", 200, list(vec![], 0, false));
            f.on("POST", "/issues/check", 200, json!({ "match": null }));
            f.on("POST", "/issues", 201, json!({ "id": 3 }));
        });
        let mut h = harness(w, true);
        h.run();
        assert!(h.query_by_label("Report an issue").is_some());
        assert!(h.query_by_label_contains("attached automatically").is_some());
        h.get_by_label("Improve: wish it had").click();
        h.run();
        type_into(&mut h, "Title", "Let me rename a bank");
        type_into(&mut h, "Description", "Renaming would help.");
        h.get_by_label("Send report").click();
        h.run();
        h.run();
        let sent = h.state().w.fake.calls_to("POST", "/issues");
        let b = sent[0].as_ref().unwrap();
        assert_eq!((b["kind"].as_str(), b["title"].as_str(), b["message"].as_str(), b["context"]["screen"].as_str()), (Some("enhancement"), Some("Let me rename a bank"), Some("Renaming would help."), Some("Bank")));
        assert!(h.query_by_label("Reported — thank you!").is_some());
        h.get_by_label("See what everyone else has reported").click();
        h.run();
        assert!(h.state().out.open_reports);
    }

    #[test]
    fn signed_out_the_dialog_explains_and_offers_the_account() {
        let w = world(|_, _| {});
        let mut first = true;
        let mut h = Harness::builder().build_ui_state(
            move |ui, s: &mut S| {
                if std::mem::take(&mut first) {
                    crate::theme::setup(ui.ctx());
                    ui.ctx().request_repaint();
                    return;
                }
                s.w.m.frame(None, None);
                let o = issues_ui::report_dialog(ui.ctx(), &mut s.w.m);
                if o != DialogOut::default() {
                    s.out = o;
                }
            },
            S { w, out: DialogOut::default(), dialog: true },
        );
        h.run();
        assert!(h.query_by_label_contains("sent from your verSHion account, so sign in first").is_some());
        assert!(h.query_by_label_contains("github").is_none());
        h.get_by_label("Open account…").click();
        h.run();
        assert!(h.state().out.open_account);
        assert!(h.state().w.fake.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn the_reports_page_shows_mine_with_the_reply_and_votes_on_others() {
        let w = world(|f, _| {
            f.on(
                "GET",
                "/issues",
                200,
                list(
                    vec![
                        report(1, "bug", "Import stops after page 2", true, json!({ "status": "fixed", "resolution_note": "Fixed in 0.9.2.", "changed": true, "context": { "screen": "Import" } })),
                        // a server that sent too much: the page still keeps someone else's figure request private
                        report(2, "figure_request", "Figure request", false, json!({ "message": "Secret worksheet words", "resolution_note": "Secret reply", "has_screenshot": true, "up": 4 })),
                        report(3, "quirk", "Grid snaps oddly", false, json!({ "up": 1 })),
                    ],
                    1,
                    false,
                ),
            );
            f.on("POST", "/issues/3/vote", 200, json!({ "up": 2, "down": 0, "myVote": 1 }));
            f.on("POST", "/issues/1/withdraw", 200, json!({ "ok": true }));
        });
        let mut h = harness(w, false);
        h.run();
        h.run();
        for text in ["Issue reports", "Import stops after page 2", "Reply: Fixed in 0.9.2.", "FIGURE REQUEST", "Grid snaps oddly", "Yours", "Updated"] {
            assert!(h.query_all_by_label_contains(text).next().is_some(), "{text}");
        }
        assert!(h.query_all_by_label_contains("Secret").next().is_none(), "no message or reply of another's figure request");
        assert!(h.query_by_label("Screenshot attached to report #2").is_none());
        assert!(h.state().w.fake.calls_to("GET", "/issues/2/screenshot").is_empty(), "its crop is not even asked for");
        h.get_by_label("Upvote report 3").click();
        h.run();
        assert_eq!(h.state().w.fake.calls_to("POST", "/issues/3/vote")[0].as_ref().unwrap()["vote"], 1);
        h.get_by_label("Withdraw").click();
        h.run();
        assert!(h.query_by_label_contains("only you can see this report now").is_some());
        h.get_by_label("Yours (1)").click();
        h.run();
        assert!(h.query_all_by_label_contains("Grid snaps oddly").next().is_none());
    }

    #[test]
    fn the_admin_triage_opens_a_figure_request_with_its_crop_and_saves_a_reply() {
        let w = world(|f, _| {
            f.on(
                "GET",
                "/issues",
                200,
                list(vec![report(7, "figure_request", "Figure request", false, json!({ "has_screenshot": true, "stem": "Find the rate constant k.", "reporter_email": "t2@school.test" }))], 0, true),
            );
            f.on_bytes("/issues/7/screenshot", &tiny_png());
            f.on("POST", "/issues/7/status", 200, json!({ "ok": true }));
        });
        let mut h = harness(w, false);
        h.run();
        h.run();
        h.get_by_label("Triage").click();
        h.run();
        assert!(h.query_by_label_contains("Open 1").is_some());
        h.get_by_label("Expand report 7").click();
        h.run();
        h.run();
        assert!(h.query_by_label("Screenshot attached to report #7").is_some(), "the crop shows for the admin");
        assert!(h.query_by_label_contains("Question: Find the rate constant k.").is_some());
        assert!(h.query_by_label_contains("Show the screenshot to everyone").is_none(), "a figure request's crop cannot be shared");
        type_into(&mut h, "Reply (shown to the reporter only)", "In the catalog now.");
        h.get_by_label("Save reply").click();
        h.run();
        let saved = h.state().w.fake.calls_to("POST", "/issues/7/status");
        assert_eq!(saved[0].clone().unwrap(), json!({ "status": "open", "note": "In the catalog now." }));
    }

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(8, 6, image::Rgba([200, 30, 30, 255]));
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }
}
