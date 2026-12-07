//! The issues routes against a migrated temp database, a header-named signed-in user, a header-named
//! admin guard and a mail recorder (no SMTP, no network).
use super::*;
use crate::ai::store::AiStore;
use crate::db;
use rusqlite::OptionalExtension;
use crate::pool::ctx::PoolError;
use axum::http::Request;
use http_body_util::BodyExt;
use std::path::Path;
use tower::ServiceExt;

const NOW: i64 = 1_796_000_000_000;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDRfake-crop-bytes";

struct HeaderAuth;
impl Authenticator for HeaderAuth {
    fn user(&self, h: &HeaderMap) -> Option<String> {
        h.get("x-user").and_then(|v| v.to_str().ok()).map(str::to_string)
    }
}

/// The admin screens' guard as the tests drive it: `x-device: known` is a known device.
struct HeaderGuard;
impl PoolAdminGuard for HeaderGuard {
    fn admin(&self, h: &HeaderMap, _write: bool) -> Result<String, PoolError> {
        if h.get("x-device").and_then(|v| v.to_str().ok()) != Some("known") {
            return Err(PoolError::new(403, "known_device_required"));
        }
        h.get("x-user").and_then(|v| v.to_str().ok()).map(str::to_string).ok_or_else(|| PoolError::new(401, "unauthorized"))
    }
}

struct World {
    st: Arc<IssuesState>,
    mail: Arc<Mutex<Vec<Mail>>>,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = db::open(&dir.path().join("t.db")).unwrap();
    db::migrate(&mut conn, &Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker/migrations")).unwrap();
    conn.execute_batch(
        "INSERT INTO users (id, email, trust, created_at) VALUES
           ('t1', 't1@school.test', 'teacher', 1), ('t2', 't2@school.test', 'teacher', 1), ('t3', 't3@school.test', 'teacher', 1),
           ('boss', 'boss@school.test', 'admin', 1);",
    )
    .unwrap();
    let mail = Arc::new(Mutex::new(vec![]));
    let rec = mail.clone();
    let blobs = BlobStore::new(dir.path().join("blobs")).unwrap();
    let st = IssuesState::new(conn, Box::new(HeaderAuth), Some(Box::new(HeaderGuard)), Some(blobs), Box::new(move |m| rec.lock().unwrap().extend(m)), Box::new(|| NOW));
    World { st: Arc::new(st), mail, _dir: dir }
}

fn b64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

impl World {
    async fn raw(&self, method: &str, path: &str, body: Option<Value>, user: Option<&str>, admin_device: bool) -> (u16, Vec<u8>, HeaderMap) {
        let text = body.map(|b| b.to_string());
        let mut req = Request::builder().method(method).uri(path).header("content-type", "application/json");
        if let Some(t) = &text {
            req = req.header("content-length", t.len().to_string());
        }
        if let Some(u) = user {
            req = req.header("x-user", u);
        }
        if admin_device {
            req = req.header("x-device", "known");
        }
        let res = router(self.st.clone()).oneshot(req.body(text.map(Body::from).unwrap_or_else(Body::empty)).unwrap()).await.unwrap();
        let (status, h) = (res.status().as_u16(), res.headers().clone());
        (status, res.into_body().collect().await.unwrap().to_bytes().to_vec(), h)
    }
    async fn call(&self, method: &str, path: &str, body: Option<Value>, user: &str) -> (u16, Value) {
        let admin = user == "boss";
        let (s, b, _) = self.raw(method, path, body, Some(user), admin).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }
    async fn file(&self, user: &str, body: Value) -> (u16, Value) {
        self.call("POST", "/issues", Some(body), user).await
    }
    async fn bug(&self, user: &str, title: &str) -> i64 {
        let (s, b) = self.file(user, json!({ "kind": "bug", "title": title, "message": "Steps: open the bank, press Import.", "context": { "screen": "Bank", "bank": "Unit 3" }, "app_version": "0.9.1" })).await;
        assert_eq!(s, 201, "{b}");
        b["id"].as_i64().unwrap()
    }
    async fn figure(&self, user: &str) -> i64 {
        let (s, b) = self
            .file(user, json!({ "kind": "figure_request", "title": "Figure request: a picture from a worksheet", "message": "", "screenshot": b64(PNG), "stem": "Find the rate constant k from the graph.", "question_id": "q-123" }))
            .await;
        assert_eq!(s, 201, "{b}");
        b["id"].as_i64().unwrap()
    }
    async fn list(&self, user: &str) -> Value {
        let (s, b) = self.call("GET", "/issues", None, user).await;
        assert_eq!(s, 200, "{b}");
        b
    }
    fn mails(&self) -> Vec<Mail> {
        std::mem::take(&mut *self.mail.lock().unwrap())
    }
}

fn find(list: &Value, id: i64) -> Value {
    list["reports"].as_array().unwrap().iter().find(|r| r["id"] == id).cloned().unwrap_or(Value::Null)
}

#[tokio::test]
async fn filing_a_report_needs_a_sign_in_and_seshions_fields() {
    let w = world();
    let (s, _, _) = w.raw("POST", "/issues", Some(json!({ "kind": "bug", "title": "abc", "message": "def" })), None, false).await;
    assert_eq!(s, 401);
    assert_eq!(w.file("t1", json!({ "kind": "nope", "title": "abc", "message": "def" })).await.0, 400);
    assert_eq!(w.file("t1", json!({ "kind": "improvement", "title": "abc", "message": "def" })).await.0, 400, "seSHion's stored value is enhancement");
    let (s, b) = w.file("t1", json!({ "kind": "bug", "title": "ab", "message": "def" })).await;
    assert_eq!((s, b["error"]["message"].as_str()), (400, Some("Please give this a short title (at least 3 characters).")));
    let (s, b) = w.file("t1", json!({ "kind": "quirk", "title": "abc", "message": "  " })).await;
    assert_eq!((s, b["error"]["message"].as_str()), (400, Some("Please describe the issue (at least 3 characters).")));
    assert_eq!(w.file("t1", json!({ "kind": "bug", "title": "x".repeat(121), "message": "def" })).await.0, 413);
    assert_eq!(w.file("t1", json!({ "kind": "bug", "title": "abc", "message": "d".repeat(4001) })).await.0, 413);
    assert_eq!(w.file("t1", json!({ "kind": "bug", "title": "abc", "message": "def", "screenshot": b64(b"not an image") })).await.0, 400);
    assert_eq!(w.file("t1", json!({ "kind": "figure_request", "title": "Figure request", "message": "" })).await.0, 400, "a figure request needs its picture");
    let (s, b) = w.file("t1", json!({ "kind": "enhancement", "title": "Let me rename banks", "message": "What I would like.", "notify": true })).await;
    assert_eq!(s, 201);
    assert_eq!(b["id"], 1, "ids count up, as seSHion's #12");
    // an oversized context is dropped whole, the report still goes
    let (s, b) = w.file("t1", json!({ "kind": "bug", "title": "Huge context", "message": "It is big.", "context": { "x": "y".repeat(20_000) } })).await;
    assert_eq!(s, 201);
    let mine = find(&w.list("t1").await, b["id"].as_i64().unwrap());
    assert!(mine["context"].is_null());
}

#[tokio::test]
async fn a_new_report_mails_the_admins_with_the_picture_attached() {
    let w = world();
    let (s, _) = w.file("t1", json!({ "kind": "bug", "title": "Import drops page two", "message": "Only page one came in.", "screenshot": b64(PNG), "app_version": "0.9.1" })).await;
    assert_eq!(s, 201);
    let m = w.mails();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].to, None, "to ADMIN_EMAIL");
    assert!(m[0].subject.contains("Bug: Import drops page two"), "{}", m[0].subject);
    assert!(m[0].text.contains("t1@school.test") && m[0].text.contains("Only page one came in.") && m[0].text.contains("0.9.1"));
    let (name, bytes, mime) = m[0].attachment.clone().unwrap();
    assert_eq!((name.as_str(), bytes.as_slice(), mime.as_str()), ("report-1.png", PNG, "image/png"));
}

#[tokio::test]
async fn the_public_queue_hides_reporters_and_ranks_worst_first() {
    let w = world();
    let a = w.bug("t1", "First bug").await;
    let b = w.bug("t2", "Second bug").await;
    let c = w.bug("t3", "Third bug").await;
    assert_eq!(w.call("POST", &format!("/issues/{b}/vote"), Some(json!({ "vote": 1 })), "t1").await.0, 200);
    assert_eq!(w.call("POST", &format!("/issues/{b}/vote"), Some(json!({ "vote": 1 })), "t3").await.0, 200);
    assert_eq!(w.call("POST", &format!("/issues/{c}/vote"), Some(json!({ "vote": -1 })), "t1").await.0, 200);
    let l = w.list("t1").await;
    let ids: Vec<i64> = l["reports"].as_array().unwrap().iter().map(|r| r["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, vec![b, a, c], "score first, ties newest first");
    let other = find(&l, b);
    assert_eq!((other["up"].as_i64(), other["score"].as_i64(), other["myVote"].as_i64(), other["mine"].as_bool()), (Some(2), Some(2), Some(1), Some(false)));
    assert_eq!(other["message"], "Steps: open the bank, press Import.", "seSHion shows the description to everyone");
    assert_eq!(other["context"], json!({ "screen": "Bank" }), "only the screen survives publicly");
    for k in ["reporter", "reporter_email", "triaged_by", "stem", "question_id", "app_version", "image_sha256", "notify"] {
        assert!(other.get(k).is_none(), "{k} leaked: {other}");
    }
    let own = find(&l, a);
    assert_eq!((own["mine"].as_bool(), own["app_version"].as_str()), (Some(true), Some("0.9.1")));
    assert_eq!(own["context"]["bank"], "Unit 3", "the reporter sees their own context");
}

#[tokio::test]
async fn a_figure_request_never_shows_its_crop_stem_or_reply_publicly() {
    let w = world();
    let f = w.figure("t1").await;
    let m = w.mails();
    assert!(m[0].text.contains("Find the rate constant k"), "admins get the stem");
    assert!(m[0].attachment.is_some());
    assert_eq!(w.call("POST", &format!("/issues/{f}/status"), Some(json!({ "status": "in-progress", "note": "Drawing the rate constant k graph now." })), "boss").await.0, 200);
    let public = find(&w.list("t2").await, f);
    assert_eq!((public["kind"].as_str(), public["title"].as_str(), public["status"].as_str()), (Some("figure_request"), Some("Figure request: a picture from a worksheet"), Some("in-progress")));
    let text = public.to_string();
    assert!(!text.contains("rate constant") && !text.contains("q-123"), "{text}");
    assert_eq!((public["message"].is_null(), public["resolution_note"].is_null(), public["has_screenshot"].as_bool()), (true, true, Some(false)));
    // the crop: the reporter and admins only, the same 404 for anyone else
    assert_eq!(w.raw("GET", &format!("/issues/{f}/screenshot"), None, Some("t2"), false).await.0, 404);
    let (s, bytes, h) = w.raw("GET", &format!("/issues/{f}/screenshot"), None, Some("t1"), false).await;
    assert_eq!((s, bytes.as_slice(), h["content-type"].to_str().unwrap()), (200, PNG, "image/png"));
    assert_eq!(w.raw("GET", &format!("/issues/{f}/screenshot"), None, Some("boss"), true).await.0, 200);
    // it cannot be shared, and the check never names it
    let (s, b) = w.call("POST", &format!("/issues/{f}/share-screenshot"), Some(json!({ "shared": true })), "boss").await;
    assert_eq!((s, b["error"]["message"].as_str()), (400, Some("A figure request's crop stays private.")));
    let own = find(&w.list("t1").await, f);
    assert_eq!((own["stem"].as_str(), own["question_id"].as_str(), own["has_screenshot"].as_bool()), (Some("Find the rate constant k from the graph."), Some("q-123"), Some(true)));
    assert_eq!(own["resolution_note"], "Drawing the rate constant k graph now.");
}

#[tokio::test]
async fn a_shared_screenshot_opens_to_everyone_signed_in() {
    let w = world();
    let (_, b) = w.file("t1", json!({ "kind": "quirk", "title": "Grid snaps oddly", "message": "It snaps to halves.", "screenshot": b64(PNG) })).await;
    let id = b["id"].as_i64().unwrap();
    assert_eq!(w.raw("GET", &format!("/issues/{id}/screenshot"), None, Some("t2"), false).await.0, 404);
    assert!(!find(&w.list("t2").await, id)["has_screenshot"].as_bool().unwrap());
    assert_eq!(w.call("POST", &format!("/issues/{id}/share-screenshot"), Some(json!({ "shared": true })), "t1").await.0, 403, "admins only");
    assert_eq!(w.call("POST", &format!("/issues/{id}/share-screenshot"), Some(json!({ "shared": true })), "boss").await.0, 200);
    assert_eq!(w.raw("GET", &format!("/issues/{id}/screenshot"), None, Some("t2"), false).await.0, 200);
    assert!(find(&w.list("t2").await, id)["has_screenshot"].as_bool().unwrap());
    let plain = w.bug("t1", "No picture").await;
    assert_eq!(w.call("POST", &format!("/issues/{plain}/share-screenshot"), Some(json!({ "shared": true })), "boss").await.0, 400);
}

#[tokio::test]
async fn votes_replace_clear_and_answer_the_fresh_tally() {
    let w = world();
    let id = w.bug("t1", "Votable").await;
    let path = format!("/issues/{id}/vote");
    assert_eq!(w.call("POST", &path, Some(json!({ "vote": 2 })), "t2").await.0, 400);
    assert_eq!(w.call("POST", &path, Some(json!({ "vote": "1" })), "t2").await.0, 400);
    assert_eq!(w.call("POST", "/issues/999/vote", Some(json!({ "vote": 1 })), "t2").await.0, 404);
    let (_, b) = w.call("POST", &path, Some(json!({ "vote": 1 })), "t2").await;
    assert_eq!((b["up"].as_i64(), b["down"].as_i64(), b["score"].as_i64(), b["myVote"].as_i64()), (Some(1), Some(0), Some(1), Some(1)));
    let (_, b) = w.call("POST", &path, Some(json!({ "vote": -1 })), "t2").await;
    assert_eq!((b["up"].as_i64(), b["down"].as_i64(), b["score"].as_i64()), (Some(0), Some(1), Some(-1)), "changing your mind replaces the vote");
    let (_, b) = w.call("POST", &path, Some(json!({ "vote": 0 })), "t2").await;
    assert_eq!((b["up"].as_i64(), b["down"].as_i64(), b["myVote"].as_i64()), (Some(0), Some(0), Some(0)));
    // as seSHion: a reporter may vote on their own report too
    assert_eq!(w.call("POST", &path, Some(json!({ "vote": 1 })), "t1").await.0, 200);
}

#[tokio::test]
async fn withdrawing_hides_a_report_from_everyone_but_its_author_and_admins() {
    let w = world();
    let id = w.bug("t1", "Take it back").await;
    let path = format!("/issues/{id}/withdraw");
    assert_eq!(w.call("POST", &path, Some(json!({ "withdrawn": true })), "t2").await.0, 403);
    let (s, b) = w.call("POST", &path, Some(json!({ "withdrawn": true })), "t1").await;
    assert_eq!((s, b["withdrawn"].as_bool()), (200, Some(true)));
    assert!(find(&w.list("t2").await, id).is_null());
    assert_eq!(find(&w.list("t1").await, id)["withdrawn"], true);
    assert!(find(&w.list("boss").await, id)["withdrawn_at"].is_i64());
    assert_eq!(w.call("POST", &path, Some(json!({ "withdrawn": false })), "boss").await.0, 200);
    assert!(!find(&w.list("t2").await, id).is_null());
}

#[tokio::test]
async fn only_an_admin_on_a_known_device_triages() {
    let w = world();
    let id = w.bug("t1", "Needs triage").await;
    let path = format!("/issues/{id}/status");
    assert_eq!(w.call("POST", &path, Some(json!({ "status": "fixed" })), "t2").await.0, 403);
    // an admin on a device the guard does not know gets the guard's own answer
    let (s, b, _) = w.raw("POST", &path, Some(json!({ "status": "fixed" })), Some("boss"), false).await;
    let b: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!((s, b["error"]["code"].as_str()), (403, Some("known_device_required")), "{b}");
    assert_eq!(w.call("POST", &path, Some(json!({ "status": "in_progress" })), "boss").await.0, 400, "seSHion's in-progress, hyphenated");
    assert_eq!(w.call("DELETE", &format!("/issues/{id}"), None, "t1").await.0, 403);
    // a teacher's list never carries who filed what, an admin's does
    assert!(find(&w.list("t2").await, id).get("reporter_email").is_none());
    let staff = w.list("boss").await;
    assert_eq!(staff["admin"], true);
    assert_eq!(find(&staff, id)["reporter_email"], "t1@school.test");
    // filters
    let (_, b) = w.call("GET", "/issues?status=fixed", None, "boss").await;
    assert_eq!(b["reports"].as_array().unwrap().len(), 0);
    let (_, b) = w.call("GET", "/issues?status=open&kind=bug", None, "boss").await;
    assert_eq!(b["reports"].as_array().unwrap().len(), 1);
    // the markdown handoff file is for admins
    assert_eq!(w.call("GET", "/issues?format=md", None, "t1").await.0, 403);
    let (s, md, h) = w.raw("GET", "/issues?format=md", None, Some("boss"), true).await;
    let md = String::from_utf8(md).unwrap();
    assert_eq!(s, 200);
    assert!(h["content-type"].to_str().unwrap().starts_with("text/markdown"));
    assert!(md.contains("Exported from verSHion. 1 open, 0 in progress, 0 fixed, 0 deferred (1 total).") && md.contains("## #1 — [BUG] Needs triage") && md.contains("t1@school.test"), "{md}");
}

#[tokio::test]
async fn a_plain_status_flip_keeps_the_reply_and_the_note_key_writes_or_clears_it() {
    let w = world();
    let id = w.bug("t1", "Reply rules").await;
    let path = format!("/issues/{id}/status");
    let (_, b) = w.call("POST", &path, Some(json!({ "status": "in-progress", "note": "Looking at it." })), "boss").await;
    assert_eq!(b["resolution_note"], "Looking at it.");
    let (_, b) = w.call("POST", &path, Some(json!({ "status": "deferred" })), "boss").await;
    assert!(b.get("resolution_note").is_none());
    let r = find(&w.list("boss").await, id);
    assert_eq!((r["status"].as_str(), r["resolution_note"].as_str(), r["triaged_by"].as_str()), (Some("deferred"), Some("Looking at it."), Some("boss@school.test")));
    assert_eq!(w.call("POST", &path, Some(json!({ "status": "deferred", "note": "x".repeat(2001) })), "boss").await.0, 413);
    assert_eq!(w.call("POST", &path, Some(json!({ "status": "deferred", "note": 5 })), "boss").await.0, 400);
    w.call("POST", &path, Some(json!({ "status": "deferred", "note": "" })), "boss").await;
    assert!(find(&w.list("t1").await, id)["resolution_note"].is_null(), "an empty note clears the reply");
}

#[tokio::test]
async fn the_reporter_is_mailed_on_a_change_when_they_opted_in_and_always_for_figure_requests() {
    let w = world();
    let quiet = w.bug("t1", "No mail please").await;
    let (_, b) = w.file("t2", json!({ "kind": "bug", "title": "Mail me", "message": "Tell me when.", "notify": true })).await;
    let loud = b["id"].as_i64().unwrap();
    let fig = w.figure("t3").await;
    w.mails();
    w.call("POST", &format!("/issues/{quiet}/status"), Some(json!({ "status": "fixed", "note": "Done." })), "boss").await;
    assert!(w.mails().is_empty(), "no opt-in, no mail");
    w.call("POST", &format!("/issues/{loud}/status"), Some(json!({ "status": "in-progress", "note": "On it." })), "boss").await;
    let m = w.mails();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].to.as_deref(), Some("t2@school.test"));
    assert!(m[0].subject.ends_with("In progress") && m[0].text.contains("Reply: On it."), "{m:?}");
    // the same status and reply again is not news
    w.call("POST", &format!("/issues/{loud}/status"), Some(json!({ "status": "in-progress" })), "boss").await;
    assert!(w.mails().is_empty());
    w.call("POST", &format!("/issues/{fig}/status"), Some(json!({ "status": "fixed" })), "boss").await;
    let m = w.mails();
    assert_eq!(m[0].to.as_deref(), Some("t3@school.test"));
    // its crop (test bytes, not a picture) could not be fingerprinted, so no free redraw is promised (review 2, finding 5)
    assert!(m[0].text.contains("The figure is in the catalog now.") && !m[0].text.contains("free"), "{}", m[0].text);
}

/// Review finding 2: marking a figure request fixed records the server's own fingerprint of its crop (not the
/// client's question id or hash), which the free redraws are later matched against (`ai::policy` tests).
#[tokio::test]
async fn fixing_a_figure_request_records_the_servers_fingerprint_of_its_crop() {
    let w = world();
    let real = crate::ai::fingerprint::tests::png(&crate::ai::fingerprint::tests::crop(0));
    let (s, b) = w.file("t1", json!({ "kind": "figure_request", "title": "Figure request", "message": "", "screenshot": b64(&real), "question_id": "q-123", "image_sha256": "0".repeat(64) })).await;
    assert_eq!(s, 201, "{b}");
    let fig = b["id"].as_i64().unwrap();
    let row = |w: &World| w.st.with_conn(|c| c.query_row("SELECT crop_fingerprint, uses FROM figure_entitlements WHERE report = ?1", [fig], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?))).optional().unwrap());
    w.call("POST", &format!("/issues/{fig}/status"), Some(json!({ "status": "in-progress" })), "boss").await;
    assert_eq!(row(&w), None, "in progress is not shipped");
    w.call("POST", &format!("/issues/{fig}/status"), Some(json!({ "status": "fixed", "note": "In the catalog now." })), "boss").await;
    let (fingerprint, uses) = row(&w).unwrap();
    assert_eq!(fingerprint, crate::ai::fingerprint::fingerprint(&real), "the server's fingerprint of the crop it holds");
    assert_eq!(uses, 0);
    assert!(w.st.with_conn(|c| AiStore::new(c).live_entitlement("t1").unwrap()));
    assert!(!w.st.with_conn(|c| AiStore::new(c).live_entitlement("t2").unwrap()), "only the reporter");
    // a bug marked fixed entitles nothing; a deleted report keeps the shipped figure's entitlement
    let bug = w.bug("t2", "Not a figure").await;
    w.call("POST", &format!("/issues/{bug}/status"), Some(json!({ "status": "fixed" })), "boss").await;
    assert_eq!(w.st.with_conn(|c| c.query_row("SELECT COUNT(*) FROM figure_entitlements", [], |r| r.get::<_, i64>(0)).unwrap()), 1);
    let (s, b) = w.call("DELETE", &format!("/issues/{fig}"), None, "boss").await;
    assert_eq!((s, b["screenshotDeleted"].as_bool()), (200, Some(true)));
    assert!(row(&w).is_some());
    assert_eq!(w.raw("GET", &format!("/issues/{fig}/screenshot"), None, Some("t1"), false).await.0, 404);
}

/// Review 2, finding 5: a request shipped without a fingerprint (before fingerprints existed, or marked fixed again)
/// gets one: at start from its screenshot blob, or when it is marked fixed again; and a fingerprinted crop's email
/// promises the free redraws.
#[tokio::test]
async fn shipped_requests_without_a_fingerprint_get_one_and_only_then_promise_free_redraws() {
    let w = world();
    let real = crate::ai::fingerprint::tests::png(&crate::ai::fingerprint::tests::crop(0));
    let (_, b) = w.file("t1", json!({ "kind": "figure_request", "title": "Figure request", "message": "", "screenshot": b64(&real) })).await;
    let fig = b["id"].as_i64().unwrap();
    w.mails();
    w.call("POST", &format!("/issues/{fig}/status"), Some(json!({ "status": "fixed" })), "boss").await;
    assert!(w.mails()[0].text.contains("free, up to 3 times"));
    let fp = |w: &World| w.st.with_conn(|c| c.query_row("SELECT crop_fingerprint FROM figure_entitlements WHERE report = ?1", [fig], |r| r.get::<_, Option<String>>(0)).unwrap());
    let want = crate::ai::fingerprint::fingerprint(&real);
    // an old row with no fingerprint: the start-up backfill fills it from the blob
    w.st.with_conn(|c| c.execute("UPDATE figure_entitlements SET crop_fingerprint = NULL", []).unwrap());
    assert_eq!(w.st.backfill_fingerprints(), 1);
    assert_eq!(fp(&w), want);
    assert_eq!(w.st.backfill_fingerprints(), 0, "idempotent");
    // marked fixed again: the fingerprint is filled if missing, never replaced
    w.st.with_conn(|c| c.execute("UPDATE figure_entitlements SET crop_fingerprint = NULL", []).unwrap());
    w.call("POST", &format!("/issues/{fig}/status"), Some(json!({ "status": "in-progress" })), "boss").await;
    w.call("POST", &format!("/issues/{fig}/status"), Some(json!({ "status": "fixed" })), "boss").await;
    assert_eq!(fp(&w), want);
}

#[tokio::test]
async fn deleting_removes_the_report_and_its_votes() {
    let w = world();
    let id = w.bug("t1", "Noise").await;
    w.call("POST", &format!("/issues/{id}/vote"), Some(json!({ "vote": 1 })), "t2").await;
    assert_eq!(w.call("DELETE", &format!("/issues/{id}"), None, "boss").await.0, 200);
    assert_eq!(w.st.with_conn(|c| c.query_row("SELECT COUNT(*) FROM issue_report_votes", [], |r| r.get::<_, i64>(0)).unwrap()), 0);
    assert_eq!(w.call("DELETE", &format!("/issues/{id}"), None, "boss").await.0, 404);
    assert_eq!(w.call("DELETE", "/issues/abc", None, "boss").await.0, 400);
}

#[tokio::test]
async fn the_open_report_cap_and_the_hourly_cap_hold() {
    let w = world();
    for i in 0..10 {
        w.bug("t1", &format!("Bug number {i}")).await;
    }
    let (s, b) = w.file("t1", json!({ "kind": "bug", "title": "Eleventh", "message": "Too many this hour." })).await;
    assert_eq!((s, b["error"]["code"].as_str()), (429, Some("rate_limited")), "{b}");
    // seSHion's flood guard: 20 open or in-progress
    let w = world();
    w.st.with_conn(|c| {
        for i in 0..20 {
            c.execute("INSERT INTO issue_reports (reporter, kind, title, message, created_at) VALUES ('t1', 'bug', ?1, 'm', 1)", [format!("old {i}")]).unwrap();
        }
    });
    let (s, b) = w.file("t1", json!({ "kind": "bug", "title": "One more", "message": "Over the cap." })).await;
    assert_eq!((s, b["error"]["message"].as_str()), (429, Some("You have a lot of open reports already. They will be triaged soon — try again later.")));
    w.st.with_conn(|c| c.execute("UPDATE issue_reports SET status = 'fixed' WHERE id = 1", []).unwrap());
    assert_eq!(w.file("t1", json!({ "kind": "bug", "title": "One more", "message": "Under the cap now." })).await.0, 201, "resolved ones do not count");
}

#[tokio::test]
async fn the_badge_counts_changes_until_the_reporter_has_seen_them() {
    let w = world();
    let id = w.bug("t1", "Badge me").await;
    assert_eq!(w.list("t1").await["changed"], 0);
    w.call("POST", &format!("/issues/{id}/status"), Some(json!({ "status": "fixed", "note": "Fixed in 0.9.2." })), "boss").await;
    let l = w.list("t1").await;
    assert_eq!((l["changed"].as_i64(), find(&l, id)["changed"].as_bool()), (Some(1), Some(true)));
    assert_eq!(w.list("t2").await["changed"], 0, "only the reporter's own");
    assert_eq!(w.call("POST", "/issues/seen", Some(json!({})), "t1").await.0, 200);
    assert_eq!(w.list("t1").await["changed"], 0);
}

#[tokio::test]
async fn the_check_names_a_known_report_and_never_a_figure_request_or_a_withdrawn_one() {
    let w = world();
    let (_, b) = w.file("t2", json!({ "kind": "bug", "title": "Import drops the second page of a worksheet", "message": "Importing a two page worksheet PDF only keeps page one questions." })).await;
    let known = b["id"].as_i64().unwrap();
    w.call("POST", &format!("/issues/{known}/status"), Some(json!({ "status": "in-progress", "note": "Working on multi-page imports." })), "boss").await;
    let ask = json!({ "kind": "bug", "title": "Import drops second page", "message": "My two page worksheet import only kept the first page questions." });
    let (s, b) = w.call("POST", "/issues/check", Some(ask.clone()), "t1").await;
    assert_eq!(s, 200);
    let m = &b["match"];
    assert_eq!((m["id"].as_i64(), m["outcome"].as_str(), m["detail"].as_str(), m["mine"].as_bool()), (Some(known), Some("in-progress"), Some("Working on multi-page imports."), Some(false)));
    w.call("POST", &format!("/issues/{known}/withdraw"), Some(json!({ "withdrawn": true })), "t2").await;
    assert!(w.call("POST", "/issues/check", Some(ask), "t1").await.1["match"].is_null());
    w.figure("t2").await;
    let (_, b) = w.call("POST", "/issues/check", Some(json!({ "kind": "bug", "title": "Figure request: a picture from a worksheet", "message": "Figure request a picture from a worksheet please" })), "t1").await;
    assert!(b["match"].is_null(), "{b}");
    // never refuses
    let (s, b) = w.call("POST", "/issues/check", Some(json!({ "title": "x" })), "t1").await;
    assert_eq!((s, b["match"].is_null()), (200, true));
}

#[test]
fn base64_and_days_decode() {
    assert_eq!(b64_decode(&b64(PNG)).unwrap(), PNG);
    assert_eq!(b64_decode("aGk=").unwrap(), b"hi");
    assert_eq!(b64_decode("aGk").unwrap(), b"hi");
    assert!(b64_decode("a").is_none() && b64_decode("@@@@").is_none());
    assert_eq!(day_of(0), "1970-01-01");
    assert_eq!(day_of(1_793_361_600_000), "2026-10-30");
    assert_eq!(day_of(951_782_400_000), "2000-02-29");
}

#[test]
fn tallies_count_only_voted_reports_and_know_the_viewers_vote() {
    let t = tally_votes(&[(1, "a".into(), 1), (1, "b".into(), -1), (1, "c".into(), 1), (2, "b".into(), -1)], "b");
    assert_eq!(t[&1], Tally { up: 2, down: 1, my_vote: -1 });
    assert_eq!(t[&2], Tally { up: 0, down: 1, my_vote: -1 });
    assert!(!t.contains_key(&3));
}
