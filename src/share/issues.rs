//! The issues panel's client (owner, 2026-12-06), in seSHion's report style: the "Report an issue" dialog
//! (kind, title, description, screenshot, then "is this already known?"), the Reports page (everyone's
//! reports worst-first with thumbs up and down, the reader's own with the reply and Withdraw), the admin
//! triage (status chips, kind filter, a status per report and a separate reply), the badge for a report
//! whose status changed, and the figure requests ("Request this figure", and the ones queued on this
//! computer before, sent once the person is signed in). The server is `server/api/src/issues.rs`.
//!
//! No egui here; `issues_ui` draws it. Every request goes through an [`IssuesBackend`]: the signed-in
//! [`Client`] in the app, a scripted one in tests.
use super::client::Client;
use super::model::Runner;
use super::transport::{LocalFuture, Method};
use crate::model::Id;
use crate::store::FigureRequest;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// seSHion's three kinds and their glosses, word for word: "quirk" and "improve" are our words, the
/// hint says what they mean. The stored value stays `enhancement`, as seSHion's.
pub const KINDS: [(&str, &str, &str); 3] = [("bug", "Bug", "doesn't work"), ("quirk", "Quirk", "works, but picky"), ("enhancement", "Improve", "wish it had")];

/// The placeholders, in seSHion's pattern with a teacher's examples.
pub fn placeholder(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "quirk" => ("Grid snaps only to halves", "What feels off or picky about how this works?"),
        "enhancement" => ("Let me rename a bank", "What would you like to be able to do?"),
        _ => ("Import stops after page 2", "What did you try, and what happened instead?"),
    }
}

/// What the dialog says when the check finds the report already known (seSHion's `KNOWN_TEXT`): what
/// happened to it, then what the teacher can do now.
pub fn known_text(outcome: &str) -> (&'static str, &'static str) {
    match outcome {
        "fixed" => ("This was already fixed", "Update the app to get the fix. If it still happens after that, send yours."),
        "in-progress" => ("This is already being worked on", "Add your vote so we know it matters to you too."),
        "deferred" => ("This is on hold for now", "We decided to wait on this one. Your vote tells us it still matters."),
        _ => ("Someone already reported this", "Add your vote so it moves up the list."),
    }
}

pub const STATUSES: [&str; 4] = ["open", "in-progress", "fixed", "deferred"];

/// The Reports page's labels (seSHion's `/issues` page).
pub fn status_label(s: &str) -> &'static str {
    match s {
        "open" => "Open",
        "in-progress" => "In progress",
        "fixed" => "Fixed",
        "deferred" => "Deferred",
        _ => "Unknown",
    }
}

pub fn kind_label(k: &str) -> &'static str {
    match k {
        "bug" => "Bug",
        "quirk" => "Quirk",
        "enhancement" => "Improve",
        "figure_request" => "Figure request",
        _ => "Report",
    }
}

/// A figure request's public title: fixed, so the question's words never reach the public list.
pub const FIGURE_TITLE: &str = "Figure request";
pub const MAX_TITLE: usize = 120;
pub const MAX_MESSAGE: usize = 4000;
pub const MAX_NOTE: usize = 2000;
/// The server's limit for a screenshot.
pub const MAX_SHOT_BYTES: usize = 4 * 1024 * 1024;

/// One report as the server sent it for this reader (public, own, or an admin's full view).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Report {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub message: Option<String>,
    pub status: String,
    pub created_at: i64,
    pub mine: bool,
    pub withdrawn: bool,
    pub resolution_note: Option<String>,
    pub context: Value,
    pub has_screenshot: bool,
    pub screenshot_shared: bool,
    pub stem: Option<String>,
    pub question_id: Option<String>,
    pub app_version: Option<String>,
    pub changed: bool,
    pub up: i64,
    pub down: i64,
    pub my_vote: i64,
    /// Admins only.
    pub reporter_email: Option<String>,
    pub triaged_by: Option<String>,
}

impl Report {
    pub fn score(&self) -> i64 {
        self.up - self.down
    }

    pub fn parse(v: &Value) -> Option<Report> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let i = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        Some(Report {
            id: v.get("id")?.as_i64()?,
            kind: s("kind")?,
            title: s("title").unwrap_or_default(),
            message: s("message"),
            status: s("status")?,
            created_at: i("created_at"),
            mine: b("mine"),
            withdrawn: b("withdrawn"),
            resolution_note: s("resolution_note"),
            context: v.get("context").cloned().unwrap_or(Value::Null),
            has_screenshot: b("has_screenshot"),
            screenshot_shared: b("screenshot_shared"),
            stem: s("stem"),
            question_id: s("question_id"),
            app_version: s("app_version"),
            changed: b("changed"),
            up: i("up"),
            down: i("down"),
            my_vote: i("myVote"),
            reporter_email: s("reporter_email"),
            triaged_by: s("triaged_by"),
        })
    }

    /// The context's screen (the page the report was sent from), when there is one.
    pub fn screen(&self) -> Option<&str> {
        self.context.get("screen").and_then(Value::as_str)
    }
}

/// `GET /issues`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ReportList {
    pub reports: Vec<Report>,
    /// The reader's own reports whose status or reply changed since they last looked.
    pub changed: usize,
    pub admin: bool,
}

impl ReportList {
    pub fn parse(v: &Value) -> Option<ReportList> {
        let reports = v.get("reports")?.as_array()?.iter().filter_map(Report::parse).collect();
        Some(ReportList { reports, changed: v.get("changed").and_then(Value::as_u64).unwrap_or(0) as usize, admin: v.get("admin").and_then(Value::as_bool).unwrap_or(false) })
    }
    pub fn get(&self, id: i64) -> Option<&Report> {
        self.reports.iter().find(|r| r.id == id)
    }
    fn get_mut(&mut self, id: i64) -> Option<&mut Report> {
        self.reports.iter_mut().find(|r| r.id == id)
    }
}

/// What the check found (`POST /issues/check`).
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub id: i64,
    pub title: String,
    pub outcome: String,
    pub detail: Option<String>,
    pub mine: bool,
}

impl Known {
    pub fn parse(v: &Value) -> Option<Known> {
        let m = v.get("match")?;
        Some(Known {
            id: m.get("id")?.as_i64()?,
            title: m.get("title")?.as_str()?.to_string(),
            outcome: m.get("outcome")?.as_str()?.to_string(),
            detail: m.get("detail").and_then(Value::as_str).map(str::to_string),
            mine: m.get("mine").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// A server answer, whatever its status.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub status: u16,
    pub json: Value,
    pub bytes: Vec<u8>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    /// The server's sentence for a refusal (worded for the person), or a plain one by status.
    pub fn problem(&self) -> String {
        if let Some(m) = self.json.pointer("/error/message").and_then(Value::as_str).filter(|m| !m.trim().is_empty()) {
            return m.to_string();
        }
        match self.status {
            401 => "You are signed out. Sign in again to see reports.".into(),
            403 => "Admins only.".into(),
            404 => "Report not found".into(),
            429 => "That is a lot at once. Try again later.".into(),
            _ => "Reports are not available right now. Try again later.".into(),
        }
    }
}

/// Where the requests go: the signed-in [`Client`], or a test's script. `Err` is a sentence for the
/// person (no answer at all: offline, signed out).
pub trait IssuesBackend: Send + Sync {
    fn call(&self, method: Method, path: String, body: Option<Value>, binary: bool) -> LocalFuture<'_, Result<Reply, String>>;
}

impl IssuesBackend for Client {
    fn call(&self, method: Method, path: String, body: Option<Value>, binary: bool) -> LocalFuture<'_, Result<Reply, String>> {
        Box::pin(async move {
            match self.issues_call(method, &path, body, binary).await {
                Ok(r) => Ok(Reply { status: r.status, json: if binary { Value::Null } else { r.json() }, bytes: r.bytes }),
                Err(e) => Err(e.message(super::api::Flow::Status)),
            }
        })
    }
}

/// QA hook (`VERSHION_ISSUES_FIXTURE=<file>`): a server that answers from a file, for screenshots with no
/// server. The file holds `{"list": <GET /issues answer>, "check": <POST /issues/check answer>,
/// "screenshots": {"<id>": "<png path>"}}`; anything sent is accepted and forgotten.
pub struct FixtureBackend {
    list: Value,
    check: Value,
    shots: HashMap<i64, Vec<u8>>,
}

impl FixtureBackend {
    pub fn load(path: &str) -> Option<FixtureBackend> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        let shots = v["screenshots"].as_object().map(|o| o.iter().filter_map(|(k, p)| Some((k.parse().ok()?, std::fs::read(p.as_str()?).ok()?))).collect()).unwrap_or_default();
        Some(FixtureBackend { list: v["list"].clone(), check: v.get("check").cloned().unwrap_or(json!({ "match": null })), shots })
    }
}

impl IssuesBackend for FixtureBackend {
    fn call(&self, method: Method, path: String, _body: Option<Value>, _binary: bool) -> LocalFuture<'_, Result<Reply, String>> {
        let id = path.strip_prefix("/issues/").and_then(|r| r.strip_suffix("/screenshot")).and_then(|n| n.parse::<i64>().ok());
        let reply = match (method, path.as_str(), id) {
            (Method::Get, "/issues", _) => Reply { status: 200, json: self.list.clone(), bytes: vec![] },
            (Method::Get, _, Some(id)) => match self.shots.get(&id) {
                Some(b) => Reply { status: 200, json: Value::Null, bytes: b.clone() },
                None => Reply { status: 404, json: Value::Null, bytes: vec![] },
            },
            (Method::Post, "/issues/check", _) => Reply { status: 200, json: self.check.clone(), bytes: vec![] },
            _ => Reply { status: 200, json: json!({ "ok": true, "id": 99 }), bytes: vec![] },
        };
        Box::pin(async move { Ok(reply) })
    }
}

/// The figure requests waiting on this computer (`figure_requests.json`) and the pictures they point at.
pub trait FigureQueue: Send + Sync {
    fn load(&self) -> BTreeMap<Id, FigureRequest>;
    fn remove(&self, id: &str);
    fn picture(&self, file: &str) -> Option<Vec<u8>>;
}

/// The store's queue.
pub struct StoreQueue;
impl FigureQueue for StoreQueue {
    fn load(&self) -> BTreeMap<Id, FigureRequest> {
        crate::store::load_figure_requests()
    }
    fn remove(&self, id: &str) {
        if let Err(e) = crate::store::remove_figure_request(id) {
            eprintln!("a sent figure request was not cleared: {e}");
        }
    }
    fn picture(&self, file: &str) -> Option<Vec<u8>> {
        crate::store::read_media(file)
    }
}

/// Where the report dialog is.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Form,
    Checking,
    /// The check found it already known.
    Known(Known),
    Sending,
    /// "Reported — thank you!"
    Done,
    /// "Your vote was added. Thank you!"
    Voted,
}

/// A screenshot attached to the report being written.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The report being written.
#[derive(Clone, Debug)]
pub struct Draft {
    pub kind: usize,
    pub title: String,
    pub message: String,
    pub notify: bool,
    pub shot: Option<Shot>,
    pub stage: Stage,
    pub error: Option<String>,
    /// The words the check last looked at: "Send mine anyway" files at once instead of asking again.
    checked_for: Option<String>,
}

impl Default for Draft {
    fn default() -> Self {
        // opt-in, as the owner asked (a figure request's reporter is always told, by the server)
        Draft { kind: 0, title: String::new(), message: String::new(), notify: false, shot: None, stage: Stage::Form, error: None, checked_for: None }
    }
}

impl Draft {
    pub fn kind_value(&self) -> &'static str {
        KINDS[self.kind.min(KINDS.len() - 1)].0
    }
    /// seSHion's rule: a title and a description of 3 characters or more.
    pub fn ready(&self) -> bool {
        self.title.trim().chars().count() >= 3 && self.message.trim().chars().count() >= 3
    }
    fn words(&self) -> String {
        format!("{}\n{}\n{}", self.kind_value(), self.title.trim(), self.message.trim())
    }
}

/// A figure request on its way (by the queue's id).
#[derive(Clone, Debug, PartialEq)]
pub enum FigureSend {
    Sending,
    /// On the server as report #n.
    Sent(i64),
    /// Still on this computer (not signed in, offline, or the server said no for now).
    Kept(String),
}

/// A report's screenshot, fetched when its card opens.
#[derive(Clone, Debug, PartialEq)]
pub enum ShotState {
    Loading,
    Ready(Arc<Vec<u8>>),
    Failed(String),
}

/// The triage view's order (seSHion's sort keys; most voted first by default, the owner's choice there).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Votes,
    Newest,
    Oldest,
    Status,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Votes, Sort::Newest, Sort::Oldest, Sort::Status];
    pub fn label(self) -> &'static str {
        match self {
            Sort::Votes => "Most voted",
            Sort::Newest => "Newest first",
            Sort::Oldest => "Oldest first",
            Sort::Status => "By status",
        }
    }
}

/// The admin triage's filters and drafts.
#[derive(Clone, Debug)]
pub struct Triage {
    /// None: every status.
    pub status: Option<&'static str>,
    pub kind: Option<&'static str>,
    pub sort: Sort,
    pub query: String,
    /// The reply being written per report (none: the saved one shows).
    pub notes: HashMap<i64, String>,
    pub open: HashSet<i64>,
    /// The report waiting on "Delete report #n permanently?".
    pub confirm_delete: Option<i64>,
}

impl Default for Triage {
    fn default() -> Self {
        Triage { status: Some("open"), kind: None, sort: Sort::Votes, query: String::new(), notes: HashMap::new(), open: HashSet::new(), confirm_delete: None }
    }
}

enum Done {
    /// The list, and how many "seen" answers had come back when it was asked for.
    Listed(u64, Result<ReportList, String>),
    Checked(String, Option<Known>),
    Created(Result<i64, String>),
    Voted { id: i64, before: (i64, i64, i64), result: Result<(i64, i64, i64), String>, from_dialog: bool },
    /// A withdraw, status, share or delete: only a refusal matters (the change was shown at once).
    Acted(Result<(), String>),
    Shot { id: i64, result: Result<Vec<u8>, String> },
    Seen,
    Figure { local: Id, result: Result<i64, String> },
}

type Job = Box<dyn FnOnce(Arc<dyn IssuesBackend>) -> LocalFuture<'static, Done> + Send>;

/// The issues panel's state. One per app; it follows whoever is signed in.
pub struct IssuesModel {
    runner: Runner,
    repaint: Option<Arc<dyn Fn() + Send + Sync>>,
    queue: Arc<dyn FigureQueue>,
    backend: Option<Arc<dyn IssuesBackend>>,
    jobs: Vec<Receiver<Done>>,
    /// Bumps when the account changes: answers for the account before are dropped.
    generation: u64,
    gens: Vec<u64>,
    /// Who the data below belongs to (the signed-in email), None while signed out.
    pub account: Option<String>,
    pub list: Option<ReportList>,
    pub loading: bool,
    pub load_error: Option<String>,
    /// A vote, withdraw or triage change the server refused.
    pub action_error: Option<String>,
    pub draft: Draft,
    pub figure_sends: BTreeMap<Id, FigureSend>,
    pub shots: HashMap<i64, ShotState>,
    pub triage: Triage,
    /// The Reports page shows only the reader's own reports ("Yours").
    pub only_mine: bool,
    /// The badge was cleared on this computer (the page was opened); the server is told too.
    seen_local: bool,
    /// "Seen" answers so far: a list asked for after one counts changes afresh (the badge can come back).
    seen_epoch: u64,
    /// The Reports page opened: "seen" goes once the list is in.
    mark_seen: bool,
    flushed: bool,
    /// The Reports page asked for a fresh list.
    want_load: bool,
    /// What the app attached to the report being sent (kept while the check answers).
    pending_context: Option<Value>,
}

impl IssuesModel {
    pub fn new(runner: Runner, queue: Arc<dyn FigureQueue>) -> IssuesModel {
        IssuesModel {
            runner,
            repaint: None,
            queue,
            backend: None,
            jobs: vec![],
            generation: 0,
            gens: vec![],
            account: None,
            list: None,
            loading: false,
            load_error: None,
            action_error: None,
            draft: Draft::default(),
            figure_sends: BTreeMap::new(),
            shots: HashMap::new(),
            triage: Triage::default(),
            only_mine: false,
            seen_local: false,
            seen_epoch: 0,
            mark_seen: false,
            flushed: false,
            want_load: false,
            pending_context: None,
        }
    }

    pub fn set_repaint(&mut self, f: Arc<dyn Fn() + Send + Sync>) {
        self.repaint = Some(f);
    }

    pub fn has_repaint(&self) -> bool {
        self.repaint.is_some()
    }

    pub fn signed_in(&self) -> bool {
        self.account.is_some() && self.backend.is_some()
    }

    pub fn is_admin(&self) -> bool {
        self.list.as_ref().is_some_and(|l| l.admin)
    }

    pub fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// The badge: the reader's reports whose status or reply changed since they last looked.
    pub fn badge(&self) -> usize {
        if self.seen_local { 0 } else { self.list.as_ref().map_or(0, |l| l.changed) }
    }

    fn spawn(&mut self, job: Job) {
        let Some(backend) = self.backend.clone() else { return };
        let (tx, rx) = channel();
        let repaint = self.repaint.clone();
        let done = move |d: Done| {
            let _ = tx.send(d);
            if let Some(r) = repaint {
                r();
            }
        };
        match self.runner {
            #[cfg(not(target_arch = "wasm32"))]
            Runner::Inline => done(super::transport::block_on(job(backend))),
            #[cfg(not(target_arch = "wasm32"))]
            Runner::Background => {
                std::thread::spawn(move || done(super::transport::block_on(job(backend))));
            }
            #[cfg(target_arch = "wasm32")]
            _ => wasm_bindgen_futures::spawn_local(async move { done(job(backend).await) }),
        }
        self.jobs.push(rx);
        self.gens.push(self.generation);
    }

    /// Once a frame: who is signed in now (their email and the client), the answers that arrived, the
    /// first read of the list after a sign-in (the badge) and the flush of queued figure requests.
    pub fn frame(&mut self, backend: Option<Arc<dyn IssuesBackend>>, account: Option<&str>) {
        let account = account.filter(|_| backend.is_some()).map(str::to_string);
        if account != self.account {
            // another account (or signed out): nothing read for the one before is shown
            self.generation += 1;
            let switched = self.account.is_some();
            self.account = account;
            self.list = None;
            self.loading = false;
            self.load_error = None;
            self.action_error = None;
            self.shots.clear();
            self.seen_local = false;
            self.flushed = false;
            if switched {
                // the page's choices belong to the account before; a first sign-in keeps them (an open page)
                self.triage = Triage::default();
                self.mark_seen = false;
            }
            self.figure_sends.retain(|_, s| matches!(s, FigureSend::Sent(_)));
        }
        self.backend = if self.account.is_some() { backend } else { None };
        self.drain();
        if self.account.is_none() {
            return;
        }
        if (self.list.is_none() && self.load_error.is_none() && !self.loading) || (self.want_load && !self.loading) {
            self.want_load = false;
            self.load();
        }
        self.send_seen();
        if !self.flushed {
            self.flushed = true;
            self.flush_queue();
        }
    }

    fn drain(&mut self) {
        let mut i = 0;
        while i < self.jobs.len() {
            let mut finished = false;
            let mut outs = vec![];
            loop {
                match self.jobs[i].try_recv() {
                    Ok(d) => outs.push(d),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }
            let current = self.gens[i] == self.generation;
            if finished {
                self.jobs.remove(i);
                self.gens.remove(i);
            } else {
                i += 1;
            }
            if current {
                for d in outs {
                    self.apply(d);
                }
            }
        }
    }

    fn apply(&mut self, d: Done) {
        match d {
            Done::Listed(epoch, r) => {
                self.loading = false;
                match r {
                    Ok(l) => {
                        self.load_error = None;
                        if self.seen_local && epoch > 0 && epoch == self.seen_epoch {
                            // asked for after the server heard "seen": its count is current again
                            self.seen_local = false;
                        }
                        self.list = Some(l);
                    }
                    Err(e) => self.load_error = Some(e),
                }
            }
            Done::Checked(words, found) => {
                if self.draft.stage != Stage::Checking {
                    return;
                }
                self.draft.checked_for = Some(words);
                match found {
                    Some(k) => self.draft.stage = Stage::Known(k),
                    None => {
                        self.draft.stage = Stage::Form;
                        self.file(None);
                    }
                }
            }
            Done::Created(r) => match r {
                Ok(_) => {
                    self.draft.stage = Stage::Done;
                    self.want_load = true;
                }
                Err(e) => {
                    // back to the form, where the error shows and Send can be pressed again
                    self.draft.stage = Stage::Form;
                    self.draft.error = Some(e);
                }
            },
            Done::Voted { id, before, result, from_dialog } => match result {
                Ok(t) => {
                    self.set_tally(id, t);
                    if from_dialog {
                        self.draft.stage = Stage::Voted;
                        self.want_load = true;
                    }
                }
                Err(e) => {
                    self.set_tally(id, before);
                    if from_dialog {
                        self.draft.error = Some(e);
                    } else {
                        self.action_error = Some(e);
                    }
                }
            },
            Done::Acted(result) => {
                if let Err(e) = result {
                    // the optimistic change is undone by reading the list again
                    self.action_error = Some(e);
                    self.want_load = true;
                }
            }
            Done::Shot { id, result } => {
                self.shots.insert(id, match result {
                    Ok(b) => ShotState::Ready(Arc::new(b)),
                    Err(e) => ShotState::Failed(e),
                });
            }
            Done::Seen => self.seen_epoch += 1,
            Done::Figure { local, result } => match result {
                Ok(id) => {
                    self.queue.remove(&local);
                    self.figure_sends.insert(local, FigureSend::Sent(id));
                    self.want_load = true;
                }
                Err(e) => {
                    self.figure_sends.insert(local, FigureSend::Kept(e));
                }
            },
        }
    }

    fn set_tally(&mut self, id: i64, (up, down, mine): (i64, i64, i64)) {
        if let Some(r) = self.list.as_mut().and_then(|l| l.get_mut(id)) {
            r.up = up;
            r.down = down;
            r.my_vote = mine;
        }
    }

    // ---- reading ---------------------------------------------------------------------------------

    fn load(&mut self) {
        self.loading = true;
        let epoch = self.seen_epoch;
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Get, "/issues".into(), None, false).await;
                Done::Listed(epoch, r.and_then(|reply| if reply.ok() { ReportList::parse(&reply.json).ok_or_else(|| "The server sent reports the app does not understand.".to_string()) } else { Err(reply.problem()) }))
            })
        }));
    }

    /// The Reports page opened: read the list again, and the reader has now seen their reports' changes.
    pub fn open_page(&mut self) {
        self.want_load = true;
        self.mark_seen = true;
    }

    /// The page is open and the list is in: the reader has seen their reports' news.
    fn send_seen(&mut self) {
        if !self.mark_seen || self.list.is_none() {
            return;
        }
        self.mark_seen = false;
        if self.badge() > 0 {
            self.seen_local = true;
            self.spawn(Box::new(|b| {
                Box::pin(async move {
                    let _ = b.call(Method::Post, "/issues/seen".into(), Some(json!({})), false).await;
                    Done::Seen
                })
            }));
        }
    }

    /// "Refresh".
    pub fn refresh(&mut self) {
        self.want_load = true;
    }

    /// The Reports page's list: worst first (highest score, ties newest first), withdrawn ones only for
    /// their author, narrowed to the reader's own with "Yours".
    pub fn ranked(&self) -> Vec<&Report> {
        let Some(l) = &self.list else { return vec![] };
        let mut v: Vec<&Report> = l.reports.iter().filter(|r| (!r.withdrawn || r.mine) && (!self.only_mine || r.mine)).collect();
        v.sort_by(|a, b| b.score().cmp(&a.score()).then(b.created_at.cmp(&a.created_at)));
        v
    }

    pub fn mine_count(&self) -> usize {
        self.list.as_ref().map_or(0, |l| l.reports.iter().filter(|r| r.mine).count())
    }

    /// The triage list: the filters, the search (every word must match), the order.
    pub fn triaged(&self) -> Vec<&Report> {
        let Some(l) = &self.list else { return vec![] };
        let t = &self.triage;
        let terms: Vec<String> = t.query.to_lowercase().split_whitespace().map(str::to_string).collect();
        let mut v: Vec<&Report> = l
            .reports
            .iter()
            .filter(|r| t.status.is_none_or(|s| r.status == s) && t.kind.is_none_or(|k| r.kind == k))
            .filter(|r| {
                let hay = format!(
                    "#{} {} {} {} {} {} {} {}",
                    r.id,
                    r.title,
                    r.message.as_deref().unwrap_or(""),
                    r.reporter_email.as_deref().unwrap_or(""),
                    r.kind,
                    r.status,
                    r.resolution_note.as_deref().unwrap_or(""),
                    r.stem.as_deref().unwrap_or("")
                )
                .to_lowercase();
                terms.iter().all(|w| hay.contains(w))
            })
            .collect();
        let order = |s: &str| STATUSES.iter().position(|x| *x == s).unwrap_or(9);
        match t.sort {
            Sort::Votes => v.sort_by(|a, b| b.score().cmp(&a.score()).then(b.created_at.cmp(&a.created_at))),
            Sort::Newest => v.sort_by(|a, b| b.created_at.cmp(&a.created_at)),
            Sort::Oldest => v.sort_by(|a, b| a.created_at.cmp(&b.created_at)),
            Sort::Status => v.sort_by(|a, b| order(&a.status).cmp(&order(&b.status)).then(b.created_at.cmp(&a.created_at))),
        }
        v
    }

    /// How many reports have this status (the triage chips' counts).
    pub fn count(&self, status: &str) -> usize {
        self.list.as_ref().map_or(0, |l| l.reports.iter().filter(|r| r.status == status).count())
    }

    /// Fetches a report's screenshot (once) for its card.
    pub fn want_shot(&mut self, id: i64) {
        if self.shots.contains_key(&id) {
            return;
        }
        self.shots.insert(id, ShotState::Loading);
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Get, format!("/issues/{id}/screenshot"), None, true).await;
                Done::Shot { id, result: r.and_then(|reply| if reply.ok() && !reply.bytes.is_empty() { Ok(reply.bytes) } else { Err("The screenshot could not be loaded.".into()) }) }
            })
        }));
    }

    // ---- the report dialog -------------------------------------------------------------------------

    /// Starts the report dialog afresh.
    pub fn reset_draft(&mut self) {
        self.draft = Draft::default();
    }

    /// "Send report": first the check, then the report (seSHion's `submit`). `context` is what the app
    /// attaches by itself (screen, bank, question, version, computer).
    pub fn submit(&mut self, context: Value) {
        if !self.signed_in() || matches!(self.draft.stage, Stage::Checking | Stage::Sending) || !self.draft.ready() {
            return;
        }
        self.draft.error = None;
        self.pending_context = Some(context);
        let words = self.draft.words();
        if self.draft.checked_for.as_deref() != Some(&words) {
            self.draft.stage = Stage::Checking;
            let (kind, title, message) = (self.draft.kind_value().to_string(), self.draft.title.trim().to_string(), self.draft.message.trim().to_string());
            self.spawn(Box::new(move |b| {
                Box::pin(async move {
                    let r = b.call(Method::Post, "/issues/check".into(), Some(json!({ "kind": kind, "title": title, "message": message })), false).await;
                    // it never refuses a report: any trouble is "nothing known"
                    Done::Checked(words, r.ok().filter(Reply::ok).and_then(|reply| Known::parse(&reply.json)))
                })
            }));
            return;
        }
        self.file(None);
    }

    /// Files the report. `known`: sent anyway past a match (a hint for the admin).
    fn file(&mut self, known: Option<&Known>) {
        let mut context = self.pending_context.clone().unwrap_or_else(|| json!({}));
        if let (Some(k), Some(obj)) = (known, context.as_object_mut()) {
            obj.insert("possibleRepeatOf".into(), json!({ "id": k.id, "outcome": k.outcome, "title": k.title.chars().take(120).collect::<String>() }));
        }
        let d = &self.draft;
        let mut body = json!({
            "kind": d.kind_value(), "title": d.title.trim(), "message": d.message.trim(), "context": context,
            "notify": d.notify, "app_version": env!("CARGO_PKG_VERSION"),
        });
        if let Some(s) = &d.shot {
            body["screenshot"] = json!(crate::bankexport::b64_encode(&s.bytes));
        }
        self.draft.stage = Stage::Sending;
        self.draft.error = None;
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Post, "/issues".into(), Some(body), false).await;
                Done::Created(r.and_then(|reply| if reply.ok() { reply.json["id"].as_i64().ok_or_else(|| "The server sent a reply the app does not understand.".to_string()) } else { Err(reply.problem()) }))
            })
        }));
    }

    /// "Send mine anyway" / "Still broken? Send", past a match.
    pub fn send_anyway(&mut self) {
        if let Stage::Known(k) = self.draft.stage.clone() {
            self.file(Some(&k));
        }
    }

    /// "Add my vote": a thumbs up on the report it matched, instead of a second copy of it.
    pub fn vote_for_known(&mut self) {
        let Stage::Known(k) = self.draft.stage.clone() else { return };
        self.draft.stage = Stage::Sending;
        self.cast(k.id, 1, true);
    }

    /// "Back" from a match: the form again, the words as they were.
    pub fn back_to_form(&mut self) {
        if matches!(self.draft.stage, Stage::Known(_)) {
            self.draft.stage = Stage::Form;
        }
    }

    // ---- votes, withdraw ---------------------------------------------------------------------------

    /// A thumb pressed on a report (seSHion's `IssueVoteControl`): the pressed thumb again clears the vote.
    /// The count changes at once and is put right (or back) when the server answers.
    pub fn press_thumb(&mut self, id: i64, clicked: i64) {
        let Some(r) = self.list.as_ref().and_then(|l| l.get(id)) else { return };
        let target = if r.my_vote == clicked { 0 } else { clicked };
        self.action_error = None;
        self.cast(id, target, false);
    }

    fn cast(&mut self, id: i64, target: i64, from_dialog: bool) {
        let before = self.list.as_ref().and_then(|l| l.get(id)).map(|r| (r.up, r.down, r.my_vote)).unwrap_or((0, 0, 0));
        let (up, down, mine) = before;
        let optimistic = (up - (mine == 1) as i64 + (target == 1) as i64, down - (mine == -1) as i64 + (target == -1) as i64, target);
        self.set_tally(id, optimistic);
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Post, format!("/issues/{id}/vote"), Some(json!({ "vote": target })), false).await;
                let result = r.and_then(|reply| {
                    if reply.ok() {
                        let n = |k: &str| reply.json[k].as_i64().unwrap_or(0);
                        Ok((n("up"), n("down"), n("myVote")))
                    } else {
                        Err(reply.problem())
                    }
                });
                Done::Voted { id, before, result, from_dialog }
            })
        }));
    }

    /// "Withdraw" / "Restore" on the reader's own report (or any, for an admin).
    pub fn set_withdrawn(&mut self, id: i64, withdrawn: bool) {
        if let Some(r) = self.list.as_mut().and_then(|l| l.get_mut(id)) {
            r.withdrawn = withdrawn;
        }
        self.action_error = None;
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Post, format!("/issues/{id}/withdraw"), Some(json!({ "withdrawn": withdrawn })), false).await;
                Done::Acted(r.and_then(|reply| if reply.ok() { Ok(()) } else { Err(reply.problem()) }))
            })
        }));
    }

    // ---- triage (admins) ---------------------------------------------------------------------------

    /// The card's status menu: only the status (the reply stays as it is, seSHion's rule).
    pub fn set_status(&mut self, id: i64, status: &'static str) {
        self.status_call(id, status, None);
    }

    /// "Save reply": the reply with the report's current status (an empty reply clears it).
    pub fn save_reply(&mut self, id: i64) {
        let Some(status) = self.list.as_ref().and_then(|l| l.get(id)).map(|r| r.status.clone()) else { return };
        let note = self.triage.notes.get(&id).cloned().unwrap_or_default();
        let status = STATUSES.iter().find(|s| **s == status).copied().unwrap_or("open");
        self.status_call(id, status, Some(note));
    }

    fn status_call(&mut self, id: i64, status: &'static str, note: Option<String>) {
        if let Some(r) = self.list.as_mut().and_then(|l| l.get_mut(id)) {
            r.status = status.to_string();
            if let Some(n) = &note {
                let t = n.trim();
                r.resolution_note = (!t.is_empty()).then(|| t.to_string());
            }
        }
        if note.is_some() {
            self.triage.notes.remove(&id);
        }
        self.action_error = None;
        let mut body = json!({ "status": status });
        if let Some(n) = note {
            body["note"] = json!(n);
        }
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Post, format!("/issues/{id}/status"), Some(body), false).await;
                Done::Acted(r.and_then(|reply| if reply.ok() { Ok(()) } else { Err(reply.problem()) }))
            })
        }));
    }

    /// The reply as it reads in the box (the draft, or the saved one).
    pub fn note_text(&self, id: i64) -> String {
        self.triage.notes.get(&id).cloned().unwrap_or_else(|| self.list.as_ref().and_then(|l| l.get(id)).and_then(|r| r.resolution_note.clone()).unwrap_or_default())
    }

    /// "Show the screenshot to everyone" (never offered for a figure request).
    pub fn set_shared(&mut self, id: i64, shared: bool) {
        if let Some(r) = self.list.as_mut().and_then(|l| l.get_mut(id)) {
            r.screenshot_shared = shared;
        }
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Post, format!("/issues/{id}/share-screenshot"), Some(json!({ "shared": shared })), false).await;
                Done::Acted(r.and_then(|reply| if reply.ok() { Ok(()) } else { Err(reply.problem()) }))
            })
        }));
    }

    /// Deletes a report for good (the triage page asks first).
    pub fn delete(&mut self, id: i64) {
        if let Some(l) = self.list.as_mut() {
            l.reports.retain(|r| r.id != id);
        }
        self.triage.confirm_delete = None;
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Delete, format!("/issues/{id}"), None, false).await;
                Done::Acted(r.and_then(|reply| if reply.ok() { Ok(()) } else { Err(reply.problem()) }))
            })
        }));
    }

    // ---- figure requests ---------------------------------------------------------------------------

    /// Sends one figure request (kept in the queue under `local` until the server has it).
    pub fn send_figure(&mut self, local: Id, req: &FigureRequest) {
        if !self.signed_in() {
            self.figure_sends.insert(local, FigureSend::Kept("Sign in to send it.".into()));
            return;
        }
        let Some(picture) = self.queue.picture(&req.crop.file) else {
            self.figure_sends.insert(local, FigureSend::Kept("The picture is missing from this computer.".into()));
            return;
        };
        let body = json!({
            "kind": "figure_request", "title": FIGURE_TITLE, "message": req.note.trim(),
            "screenshot": crate::bankexport::b64_encode(&picture), "stem": req.stem.chars().take(3000).collect::<String>(),
            "question_id": req.question, "app_version": env!("CARGO_PKG_VERSION"), "context": { "screen": "Edit question" },
        });
        self.figure_sends.insert(local.clone(), FigureSend::Sending);
        self.spawn(Box::new(move |b| {
            Box::pin(async move {
                let r = b.call(Method::Post, "/issues".into(), Some(body), false).await;
                Done::Figure { local, result: r.and_then(|reply| if reply.ok() { reply.json["id"].as_i64().ok_or_else(|| "The server sent a reply the app does not understand.".to_string()) } else { Err(reply.problem()) }) }
            })
        }));
    }

    /// The figure requests queued on this computer before (signed out, or from before the panel existed)
    /// go to the server, once per sign-in; each one sent leaves the queue.
    fn flush_queue(&mut self) {
        for (id, req) in self.queue.load() {
            if self.figure_sends.contains_key(&id) {
                continue;
            }
            self.send_figure(id, &req);
        }
    }
}

#[cfg(test)]
#[path = "issues_tests.rs"]
mod tests;
