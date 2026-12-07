//! In-app issue reports and figure requests (owner, 2026-12-06), in seSHion's report style
//! (`functions/_shared/issue-reports.ts`, `functions/api/issue-reports/*`): a teacher reports a bug, a quirk
//! or an improvement (kind, title, description, optional screenshot, auto-captured context), everyone else
//! gives it a thumbs up or down, and an admin triages it (open -> in-progress -> fixed | deferred) with a
//! reply the reporter reads beside the status. Nothing goes to the public GitHub repository.
//!
//! seSHion's roles map to verSHion's: every signed-in account is a teacher, which is seSHion's *student*
//! side (files, votes, withdraws its own); seSHion's *staff* is a verSHion admin, checked by the same guard
//! as the other admin screens (`auth::admin::guard_admin`: admin trust on a known device).
//!
//! Routes, all signed in:
//! - `GET    /issues`                    the queue. Admins: everything, newest first, with who filed it
//!   (`?format=md` is the markdown handoff file). Everyone else: the public queue worst-first by score,
//!   the caller's own reports in full. `?status=` and `?kind=` filter either.
//! - `POST   /issues`                    file a report (open-report cap, hourly cap, size limits)
//! - `POST   /issues/check`              "is this already known?" (word overlap, never refuses)
//! - `POST   /issues/seen`               the caller has seen its reports' changes (clears the app's badge)
//! - `POST   /issues/{id}/vote`          `{vote: 1 | -1 | 0}`
//! - `POST   /issues/{id}/withdraw`      `{withdrawn}`: the reporter or an admin
//! - `GET    /issues/{id}/screenshot`    the reporter, an admin, or anyone once shared (never a figure request)
//! - `POST   /issues/{id}/status`        admins: `{status, note?}`; `note` is only touched when present
//! - `POST   /issues/{id}/share-screenshot` admins: `{shared}`
//! - `DELETE /issues/{id}`               admins: the report, its votes and its screenshot
//!
//! Privacy: public rows are built by naming each allowed field (never by spreading a row). A figure
//! request shows only its kind, title, status and votes to anyone but its reporter and admins: never the
//! crop, the stem, the description or the reply (which can quote the stem). A figure request marked fixed
//! records an entitlement: its reporter redraws that figure free up to 3 times (`ai::policy::check_free_redraw`),
//! matched by a fingerprint the server takes of the request's own crop here and of each redraw's picture there.
// A refusal is the finished response, built once where it is decided (as billing's handlers do).
#![allow(clippy::result_large_err)]
use crate::ai::policy::Outcome;
use crate::ai::routes::Authenticator;
use crate::blobs::BlobStore;
use crate::body::read_bounded;
use crate::pool::routes::PoolAdminGuard;
use crate::ratelimit::{self, Rule};
use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::any,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[path = "issues_check.rs"]
pub mod check;

pub const ISSUES_PATH: &str = "/issues";
pub const KINDS: [&str; 4] = ["bug", "quirk", "enhancement", "figure_request"];
pub const STATUSES: [&str; 4] = ["open", "in-progress", "fixed", "deferred"];
const MAX_TITLE: usize = 120;
const MAX_MESSAGE: usize = 4000;
const MAX_CONTEXT: usize = 16000;
const MAX_NOTE: usize = 2000;
const MAX_STEM: usize = 3000;
const MAX_OPEN_PER_REPORTER: i64 = 20;
pub const IMAGE_MAX: usize = 4 * 1024 * 1024;
const CREATE_BODY_MAX: usize = IMAGE_MAX * 4 / 3 + 64 * 1024;
const SMALL_BODY_MAX: usize = 16 * 1024;
/// The newest reports only, for the check (seSHion's MAX_REPORTS).
const CHECK_MAX_REPORTS: i64 = 400;

/// One mail to send after the answer: to the admins (`to: None`) or to an address.
#[derive(Clone, Debug, PartialEq)]
pub struct Mail {
    pub to: Option<String>,
    pub subject: String,
    pub text: String,
    /// File name, bytes, MIME type.
    pub attachment: Option<(String, Vec<u8>, String)>,
}

pub type Deliver = Box<dyn Fn(Vec<Mail>) + Send + Sync>;

pub struct IssuesState {
    pub conn: Mutex<Connection>,
    pub auth: Box<dyn Authenticator>,
    /// The admin screens' guard (admin trust on a known device). None: nobody is an admin here.
    pub admin: Option<Box<dyn PoolAdminGuard>>,
    /// Where screenshots live (`issues/<id>`); without it a report keeps no picture.
    pub blobs: Option<BlobStore>,
    /// Sends the mails a request queued (production: off the request thread).
    pub deliver: Deliver,
    pub clock: Box<dyn Fn() -> i64 + Send + Sync>,
    pub creates_per_hour: i64,
    pub votes_per_hour: i64,
    pub checks_per_hour: i64,
}

impl IssuesState {
    pub fn new(conn: Connection, auth: Box<dyn Authenticator>, admin: Option<Box<dyn PoolAdminGuard>>, blobs: Option<BlobStore>, deliver: Deliver, clock: Box<dyn Fn() -> i64 + Send + Sync>) -> Self {
        Self { conn: Mutex::new(conn), auth, admin, blobs, deliver, clock, creates_per_hour: 10, votes_per_hour: 300, checks_per_hour: 60 }
    }
    fn now(&self) -> i64 {
        (self.clock)()
    }
    fn with_conn<R>(&self, f: impl FnOnce(&mut Connection) -> R) -> R {
        f(&mut self.conn.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

/// The production mailer: each mail through the server's SMTP settings (`MAIL_FROM` is the sender,
/// `ADMIN_EMAIL` the admins), on a blocking thread so a slow mail server never holds a request.
pub fn smtp_deliver(env: Option<crate::auth::smtp::MailEnv>) -> Deliver {
    Box::new(move |mails: Vec<Mail>| {
        let Some(env) = env.clone() else {
            tracing::warn!("issues: mail is not configured, {} notice(s) not sent", mails.len());
            return;
        };
        let send = move || {
            for m in mails {
                let to: Vec<String> = match &m.to {
                    Some(t) => vec![t.clone()],
                    None => env.admin_emails.clone(),
                };
                for addr in to {
                    let a = m.attachment.as_ref().map(|(n, b, t)| (n.as_str(), b.as_slice(), t.as_str()));
                    if let Err(e) = crate::auth::smtp::send_with(&env, &addr, &m.subject, &m.text, a) {
                        tracing::error!("issues: a notice was not sent ({e})");
                    }
                }
            }
        };
        match tokio::runtime::Handle::try_current() {
            Ok(h) => drop(h.spawn_blocking(send)),
            Err(_) => send(),
        }
    })
}

fn respond(o: Outcome) -> Response {
    let mut res = (StatusCode::from_u16(o.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), axum::Json(o.body)).into_response();
    res.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
    for (name, value) in o.headers {
        if let Ok(v) = HeaderValue::from_str(&value) {
            res.headers_mut().insert(name, v);
        }
    }
    res
}

fn err(status: u16, code: &str, message: &str) -> Response {
    respond(Outcome::err(status, code, message))
}

fn unavailable() -> Response {
    err(503, "unavailable", "Reports are not available right now.")
}

fn ok(status: u16, body: Value) -> Response {
    respond(Outcome::json(status, body))
}

/// Standard base64 (with or without padding); None for anything else.
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let body = clean.strip_suffix(b"==").or_else(|| clean.strip_suffix(b"=")).unwrap_or(&clean);
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= val(*c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// The picture's MIME type by its first bytes (PNG, JPEG, WebP, GIF), or None.
fn image_type(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn short_text(v: &Value, key: &str, max: usize) -> Result<Option<String>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.chars().count() > max {
                return Err(format!("{key} is longer than {max} characters."));
            }
            Ok((!t.is_empty()).then(|| t.to_string()))
        }
        _ => Err(format!("{key} must be text.")),
    }
}

const COLUMNS: &str = "id, reporter, kind, title, message, status, triaged_by, triaged_at, context_json, screenshot_key, screenshot_type, image_sha256, \
    screenshot_shared, withdrawn_at, resolution_note, stem, question_id, app_version, notify, created_at, status_changed_at, seen_at";

/// One `issue_reports` row (seSHion's `ReportRow`, plus the verSHion columns).
#[derive(Debug, Clone)]
pub struct Row {
    pub id: i64,
    pub reporter: String,
    pub kind: String,
    pub title: String,
    pub message: String,
    pub status: String,
    pub triaged_by: Option<String>,
    pub triaged_at: Option<i64>,
    pub context_json: Option<String>,
    pub screenshot_key: Option<String>,
    pub screenshot_type: Option<String>,
    pub image_sha256: Option<String>,
    pub screenshot_shared: bool,
    pub withdrawn_at: Option<i64>,
    pub resolution_note: Option<String>,
    pub stem: Option<String>,
    pub question_id: Option<String>,
    pub app_version: Option<String>,
    pub notify: bool,
    pub created_at: i64,
    pub status_changed_at: Option<i64>,
    pub seen_at: Option<i64>,
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        reporter: r.get(1)?,
        kind: r.get(2)?,
        title: r.get(3)?,
        message: r.get(4)?,
        status: r.get(5)?,
        triaged_by: r.get(6)?,
        triaged_at: r.get(7)?,
        context_json: r.get(8)?,
        screenshot_key: r.get(9)?,
        screenshot_type: r.get(10)?,
        image_sha256: r.get(11)?,
        screenshot_shared: r.get::<_, i64>(12)? != 0,
        withdrawn_at: r.get(13)?,
        resolution_note: r.get(14)?,
        stem: r.get(15)?,
        question_id: r.get(16)?,
        app_version: r.get(17)?,
        notify: r.get::<_, i64>(18)? != 0,
        created_at: r.get(19)?,
        status_changed_at: r.get(20)?,
        seen_at: r.get(21)?,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub up: i64,
    pub down: i64,
    pub my_vote: i64,
}

/// seSHion's `tallyVotes`: only report ids with votes get an entry; `voter == viewer` decides "mine".
pub fn tally_votes(rows: &[(i64, String, i64)], viewer: &str) -> HashMap<i64, Tally> {
    let mut out: HashMap<i64, Tally> = HashMap::new();
    for (report, voter, vote) in rows {
        let t = out.entry(*report).or_default();
        match vote {
            1 => t.up += 1,
            -1 => t.down += 1,
            _ => {}
        }
        if voter == viewer {
            t.my_vote = if *vote == 1 { 1 } else { -1 };
        }
    }
    out
}

fn parse_context(raw: &Option<String>) -> Value {
    match raw {
        None => Value::Null,
        Some(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({ "unparsable": s })),
    }
}

/// Only the screen name survives out of the auto-captured context into the public queue (seSHion keeps
/// `path` and `lessonId`); the bank and question names, the app version and the computer are the
/// reporter's business.
fn public_context(raw: &Option<String>) -> Value {
    let screen = raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.get("screen").and_then(Value::as_str).map(|s| s.chars().take(80).collect::<String>()));
    match screen {
        Some(s) => json!({ "screen": s }),
        None => Value::Null,
    }
}

impl Row {
    fn changed(&self) -> bool {
        self.status_changed_at.is_some_and(|c| self.seen_at.is_none_or(|s| s < c))
    }

    /// What anyone signed in may see of someone else's report, named field by field so a later column
    /// never leaks by default. A figure request keeps only its kind, title, status and votes.
    pub fn public(&self, t: Tally, viewer: &str) -> Value {
        let figure = self.kind == "figure_request";
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("kind".into(), json!(self.kind));
        m.insert("title".into(), json!(self.title));
        m.insert("status".into(), json!(self.status));
        m.insert("created_at".into(), json!(self.created_at));
        m.insert("mine".into(), json!(self.reporter == viewer));
        m.insert("withdrawn".into(), json!(self.withdrawn_at.is_some()));
        // seSHion shows the description, the reply and a shared screenshot to everyone; a figure request's
        // are its worksheet's content, so they stay with its reporter and the admins
        m.insert("message".into(), if figure { Value::Null } else { json!(self.message) });
        m.insert("resolution_note".into(), if figure { Value::Null } else { json!(self.resolution_note) });
        m.insert("context".into(), if figure { Value::Null } else { public_context(&self.context_json) });
        m.insert("has_screenshot".into(), json!(!figure && self.screenshot_shared && self.screenshot_key.is_some()));
        m.insert("up".into(), json!(t.up));
        m.insert("down".into(), json!(t.down));
        m.insert("score".into(), json!(t.up - t.down));
        m.insert("myVote".into(), json!(t.my_vote));
        Value::Object(m)
    }

    /// The reporter's own report: everything they sent and the reply, never who triaged it.
    pub fn own(&self, t: Tally) -> Value {
        let mut v = self.public(t, &self.reporter);
        let m = v.as_object_mut().expect("an object");
        m.insert("message".into(), json!(self.message));
        m.insert("resolution_note".into(), json!(self.resolution_note));
        m.insert("context".into(), parse_context(&self.context_json));
        m.insert("has_screenshot".into(), json!(self.screenshot_key.is_some()));
        m.insert("screenshot_shared".into(), json!(self.screenshot_shared));
        m.insert("stem".into(), json!(self.stem));
        m.insert("question_id".into(), json!(self.question_id));
        m.insert("image_sha256".into(), json!(self.image_sha256));
        m.insert("app_version".into(), json!(self.app_version));
        m.insert("notify".into(), json!(self.notify));
        m.insert("changed".into(), json!(self.changed()));
        v
    }

    /// An admin's view: everything, with who filed and who triaged it.
    pub fn staff(&self, t: Tally, viewer: &str, reporter_email: Option<String>, triager_email: Option<String>) -> Value {
        let mut v = self.own(t);
        let m = v.as_object_mut().expect("an object");
        m.insert("mine".into(), json!(self.reporter == viewer));
        m.insert("changed".into(), json!(self.reporter == viewer && self.changed()));
        m.insert("reporter_email".into(), json!(reporter_email));
        m.insert("triaged_by".into(), json!(triager_email));
        m.insert("triaged_at".into(), json!(self.triaged_at));
        m.insert("withdrawn_at".into(), json!(self.withdrawn_at));
        v
    }
}

fn email_of(c: &Connection, user: &str) -> rusqlite::Result<Option<String>> {
    Ok(c.query_row("SELECT email FROM users WHERE id = ?1", [user], |r| r.get::<_, Option<String>>(0)).optional()?.flatten())
}

fn trust_of(c: &Connection, user: &str) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT trust FROM users WHERE id = ?1 AND deleted_at IS NULL", [user], |r| r.get(0)).optional()
}

fn all_votes(c: &Connection) -> rusqlite::Result<Vec<(i64, String, i64)>> {
    c.prepare("SELECT report_id, voter, vote FROM issue_report_votes")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
}

fn tally_of(c: &Connection, id: i64, viewer: &str) -> rusqlite::Result<Tally> {
    c.query_row(
        "SELECT COALESCE(SUM(vote = 1), 0), COALESCE(SUM(vote = -1), 0), COALESCE(MAX(CASE WHEN voter = ?2 THEN vote END), 0) FROM issue_report_votes WHERE report_id = ?1",
        params![id, viewer],
        |r| Ok(Tally { up: r.get(0)?, down: r.get(1)?, my_vote: r.get(2)? }),
    )
}

fn kind_label(k: &str) -> &str {
    match k {
        "figure_request" => "Figure request",
        "bug" => "Bug",
        "quirk" => "Quirk",
        "enhancement" => "Improve",
        _ => k,
    }
}

fn status_label(s: &str) -> &str {
    match s {
        "open" => "Open",
        "in-progress" => "In progress",
        "fixed" => "Fixed",
        "deferred" => "Deferred",
        other => other,
    }
}

fn query_param(uri: &Uri, key: &str) -> Option<String> {
    serde_urlencoded::from_str::<Vec<(String, String)>>(uri.query().unwrap_or("")).ok()?.into_iter().find(|(k, _)| k == key).map(|(_, v)| v).filter(|v| !v.is_empty())
}

/// `YYYY-MM-DD` (UTC) of a millisecond time, without a date crate (civil-from-days).
pub fn day_of(ms: i64) -> String {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// The markdown handoff file (seSHion's `renderMarkdown`): a summary table, then one section per report.
pub fn render_markdown(rows: &[Row], emails: &HashMap<String, String>, now_ms: i64) -> String {
    let count = |s: &str| rows.iter().filter(|r| r.status == s).count();
    let cell = |t: &str| t.replace('|', "\u{2758}");
    let who = |r: &Row| emails.get(&r.reporter).cloned().unwrap_or_else(|| r.reporter.clone());
    let mut out = vec![
        format!("# Issue reports — {}", day_of(now_ms)),
        String::new(),
        format!("Exported from verSHion. {} open, {} in progress, {} fixed, {} deferred ({} total).", count("open"), count("in-progress"), count("fixed"), count("deferred"), rows.len()),
        String::new(),
        "| # | Title | Kind | Status | Reporter | When |".into(),
        "| --- | --- | --- | --- | --- | --- |".into(),
    ];
    for r in rows {
        out.push(format!("| {} | {} | {} | {} | {} | {} |", r.id, cell(&r.title), r.kind, status_label(&r.status), who(r), day_of(r.created_at)));
    }
    out.push(String::new());
    for r in rows {
        out.push(format!("## #{} — [{}] {}", r.id, r.kind.to_uppercase(), r.title));
        out.push(String::new());
        out.push(format!("- **Kind:** {}", r.kind));
        out.push(format!("- **Status:** {}", r.status));
        out.push(format!("- **Reporter:** {}", who(r)));
        out.push(format!("- **Filed:** {}", day_of(r.created_at)));
        if let Some(n) = &r.resolution_note {
            out.push(format!("- **Reply:** {n}"));
        }
        out.extend([String::new(), "### Report".into(), String::new(), r.message.clone()]);
        if let Some(s) = &r.stem {
            out.extend([String::new(), "### Question".into(), String::new(), s.clone()]);
        }
        if r.screenshot_key.is_some() {
            out.extend([String::new(), "### Screenshot".into(), String::new(), format!("/issues/{}/screenshot", r.id)]);
        }
        let ctx = parse_context(&r.context_json);
        if !ctx.is_null() {
            out.extend([String::new(), "### Auto-captured context".into(), String::new(), "```json".into(), serde_json::to_string_pretty(&ctx).unwrap_or_default(), "```".into()]);
        }
        out.extend([String::new(), "---".into(), String::new()]);
    }
    out.join("\n")
}

impl IssuesState {
    fn limited(&self, key: &str, limit: i64, message: &str) -> Option<Response> {
        let now = self.now();
        match self.with_conn(|c| ratelimit::hit(c, key, Rule { limit, window_seconds: 3600 }, now)) {
            Ok(v) if !v.allowed => {
                let mut o = Outcome::err(429, "rate_limited", message);
                o.headers.push(("retry-after", v.retry_after.to_string()));
                Some(respond(o))
            }
            Ok(_) => None,
            Err(_) => Some(unavailable()),
        }
    }

    fn admin_trust(&self, user: &str) -> bool {
        matches!(self.with_conn(|c| trust_of(c, user)), Ok(Some(t)) if crate::auth::account::is_admin_level(&t))
    }

    /// Whether the caller is an admin, by the admin screens' guard. Only an account with admin trust is
    /// put to the guard, so a teacher's requests never count against the admin rate limit.
    fn is_admin(&self, headers: &HeaderMap, user: &str) -> bool {
        let Some(guard) = &self.admin else { return false };
        self.admin_trust(user) && guard.admin(headers, false).is_ok_and(|id| id == user)
    }

    /// The admin guard's own refusal comes back (a device it does not know answers `known_device_required`).
    fn require_admin(&self, headers: &HeaderMap, user: &str) -> Result<(), Response> {
        let refused = || err(403, "forbidden", "Admins only.");
        let Some(guard) = &self.admin else { return Err(refused()) };
        if !self.admin_trust(user) {
            return Err(refused());
        }
        match guard.admin(headers, false) {
            Ok(id) if id == user => Ok(()),
            Ok(_) => Err(refused()),
            Err(e) if e.code == "known_device_required" => Err(err(e.status, &e.code, "Sign in on this computer with your password first.")),
            Err(e) if e.status == 429 => Err(err(429, &e.code, "Too many admin requests at once. Wait a minute, then try again.")),
            Err(e) => Err(err(e.status, &e.code, "Admins only.")),
        }
    }

    async fn json_body(&self, headers: &HeaderMap, body: Body, max: usize) -> Result<Value, Response> {
        let bytes = read_bounded(headers, body, max, false).await.map_err(respond)?;
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(v @ Value::Object(_)) => Ok(v),
            _ => Err(err(400, "bad_request", "Invalid JSON body")),
        }
    }

    fn find(&self, id: i64) -> Result<Option<Row>, Response> {
        self.with_conn(|c| c.query_row(&format!("SELECT {COLUMNS} FROM issue_reports WHERE id = ?1"), [id], row).optional()).map_err(|_| unavailable())
    }

    fn found(&self, id: i64) -> Result<Row, Response> {
        self.find(id)?.ok_or_else(|| err(404, "not_found", "Report not found"))
    }

    // ---- GET /issues ---------------------------------------------------------------------------

    fn list(&self, headers: &HeaderMap, uri: &Uri, user: &str) -> Response {
        let admin = self.is_admin(headers, user);
        let format_md = query_param(uri, "format").as_deref() == Some("md");
        if format_md && !admin {
            return err(403, "forbidden", "Admins only.");
        }
        let (status, kind) = (query_param(uri, "status"), query_param(uri, "kind"));
        let now = self.now();
        let read = self.with_conn(|c| -> rusqlite::Result<Response> {
            let rows: Vec<Row> = c
                .prepare(&format!("SELECT {COLUMNS} FROM issue_reports WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR kind = ?2) ORDER BY created_at DESC, id DESC"))?
                .query_map(params![status, kind], row)?
                .collect::<Result<_, _>>()?;
            let mut emails: HashMap<String, Option<String>> = HashMap::new();
            let mut email = |c: &Connection, who: &str| -> rusqlite::Result<Option<String>> {
                if !emails.contains_key(who) {
                    emails.insert(who.to_string(), email_of(c, who)?);
                }
                Ok(emails[who].clone())
            };
            if format_md {
                let mut known = HashMap::new();
                for r in &rows {
                    if let Some(e) = email(c, &r.reporter)? {
                        known.insert(r.reporter.clone(), e);
                    }
                }
                let mut res = (StatusCode::OK, render_markdown(&rows, &known, now)).into_response();
                res.headers_mut().insert("content-type", HeaderValue::from_static("text/markdown; charset=utf-8"));
                if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"issue-reports-{}.md\"", day_of(now))) {
                    res.headers_mut().insert("content-disposition", v);
                }
                res.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
                return Ok(res);
            }
            let tallies = tally_votes(&all_votes(c)?, user);
            let t = |id: i64| tallies.get(&id).copied().unwrap_or_default();
            let changed = rows.iter().filter(|r| r.reporter == user && r.changed()).count();
            let reports: Vec<Value> = if admin {
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    let triager = match &r.triaged_by {
                        Some(w) => email(c, w)?,
                        None => None,
                    };
                    out.push(r.staff(t(r.id), user, email(c, &r.reporter)?, triager));
                }
                out
            } else {
                let mut out: Vec<(i64, i64, Value)> = rows
                    .iter()
                    // a withdrawn report leaves the public queue, but its author keeps seeing it (to restore it)
                    .filter(|r| r.withdrawn_at.is_none() || r.reporter == user)
                    .map(|r| {
                        let tl = t(r.id);
                        (tl.up - tl.down, r.created_at, if r.reporter == user { r.own(tl) } else { r.public(tl, user) })
                    })
                    .collect();
                // worst first: highest score, ties newest first (seSHion's rankReports)
                out.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
                out.into_iter().map(|(_, _, v)| v).collect()
            };
            Ok(ok(200, json!({ "reports": reports, "changed": changed, "admin": admin })))
        });
        read.unwrap_or_else(|_| unavailable())
    }

    // ---- POST /issues --------------------------------------------------------------------------

    async fn create(&self, headers: &HeaderMap, body: Body, user: &str) -> Response {
        let v = match self.json_body(headers, body, CREATE_BODY_MAX).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        let Some(kind) = v.get("kind").and_then(Value::as_str).filter(|k| KINDS.contains(k)) else {
            return err(400, "bad_request", "kind must be one of: bug, quirk, enhancement, figure_request");
        };
        let figure = kind == "figure_request";
        let title = v.get("title").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if title.chars().count() < 3 {
            return err(400, "bad_request", "Please give this a short title (at least 3 characters).");
        }
        if title.chars().count() > MAX_TITLE {
            return err(413, "too_long", &format!("That title is too long. The limit is {MAX_TITLE} characters."));
        }
        let message = v.get("message").and_then(Value::as_str).unwrap_or("").trim().to_string();
        // a figure request's picture is its description; the note the teacher adds is optional
        if !figure && message.chars().count() < 3 {
            return err(400, "bad_request", "Please describe the issue (at least 3 characters).");
        }
        if message.chars().count() > MAX_MESSAGE {
            return err(413, "too_long", &format!("That message is too long. The limit is {MAX_MESSAGE} characters."));
        }
        let extra = (|| -> Result<_, String> { Ok((short_text(&v, "stem", MAX_STEM)?, short_text(&v, "question_id", 128)?, short_text(&v, "app_version", 64)?)) })();
        let (stem, question_id, app_version) = match extra {
            Ok(x) => x,
            Err(e) => return err(400, "bad_request", &e),
        };
        // client-captured and untrusted: kept for the admin's eyes, dropped whole above the cap so it always parses
        let context_json = v.get("context").filter(|c| !c.is_null()).and_then(|c| serde_json::to_string(c).ok()).filter(|s| s.len() <= MAX_CONTEXT);
        let image = match v.get("screenshot").and_then(Value::as_str) {
            None => None,
            Some(s) => match b64_decode(s) {
                Some(b) if b.len() > IMAGE_MAX => return err(413, "image_too_large", "That image is over 4 MB. Try a smaller screenshot."),
                Some(b) => match image_type(&b) {
                    Some(t) => Some((b, t)),
                    None => return err(400, "bad_image", "Screenshots must be images (PNG, JPEG, GIF, or WebP)."),
                },
                None => return err(400, "bad_image", "The screenshot is not valid base64."),
            },
        };
        if figure && image.is_none() {
            return err(400, "bad_request", "A figure request needs the picture of the figure.");
        }
        // flood guard (seSHion's): open and in-progress reports count, resolved ones do not
        let open = self.with_conn(|c| c.query_row("SELECT COUNT(*) FROM issue_reports WHERE reporter = ?1 AND status IN ('open', 'in-progress')", [user], |r| r.get::<_, i64>(0)));
        match open {
            Ok(n) if n >= MAX_OPEN_PER_REPORTER => return err(429, "too_many_open", "You have a lot of open reports already. They will be triaged soon — try again later."),
            Ok(_) => {}
            Err(_) => return unavailable(),
        }
        if let Some(r) = self.limited(&format!("issues:create:{user}"), self.creates_per_hour, "That is a lot of reports this hour. Try again later.") {
            return r;
        }
        let now = self.now();
        let notify = figure || v.get("notify").and_then(Value::as_bool).unwrap_or(false);
        let image_sha = image.as_ref().map(|(b, _)| hex(&Sha256::digest(b)));
        let inserted = self.with_conn(|c| -> rusqlite::Result<(i64, Option<String>)> {
            c.execute(
                "INSERT INTO issue_reports (reporter, kind, title, message, status, context_json, image_sha256, stem, question_id, app_version, notify, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'open', ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![user, kind, title, message, context_json, image_sha, stem, question_id, app_version, notify as i64, now],
            )?;
            Ok((c.last_insert_rowid(), email_of(c, user)?))
        });
        let Ok((id, reporter_email)) = inserted else { return unavailable() };
        // the picture goes in after the row (its key is the row's id); a failed write keeps the report without it
        if let (Some((b, t)), Some(blobs)) = (&image, &self.blobs) {
            let key = format!("issues/{id}");
            match blobs.put(&key, b) {
                Ok(()) => {
                    let _ = self.with_conn(|c| c.execute("UPDATE issue_reports SET screenshot_key = ?2, screenshot_type = ?3 WHERE id = ?1", params![id, key, t]));
                }
                Err(e) => tracing::error!("issues: screenshot for #{id} not kept ({e})"),
            }
        }
        let who = reporter_email.as_deref().unwrap_or(user);
        let mut text = format!("{} #{id}: {title}\nFrom: {who}\n\n{message}\n", kind_label(kind));
        if let Some(s) = &stem {
            text.push_str(&format!("\nQuestion: {s}\n"));
        }
        if let Some(ctx) = &context_json {
            text.push_str(&format!("\nContext: {ctx}\n"));
        }
        text.push_str(&format!("\nApp: {}\nTriage it in verSHion: Account, Reports, Triage.\n", app_version.as_deref().unwrap_or("?")));
        let attachment = image.map(|(b, t)| (format!("report-{id}.{}", t.trim_start_matches("image/")), b, t.to_string()));
        (self.deliver)(vec![Mail { to: None, subject: format!("[verSHion report #{id}] {}: {title}", kind_label(kind)), text, attachment }]);
        ok(201, json!({ "id": id, "ok": true }))
    }

    // ---- POST /issues/check --------------------------------------------------------------------

    async fn check(&self, headers: &HeaderMap, body: Body, user: &str) -> Response {
        let none = |checked: bool| ok(200, json!({ "match": null, "checked": checked }));
        let Ok(v) = self.json_body(headers, body, SMALL_BODY_MAX).await else { return none(false) };
        let title: String = v.get("title").and_then(Value::as_str).unwrap_or("").trim().chars().take(MAX_TITLE).collect();
        let message: String = v.get("message").and_then(Value::as_str).unwrap_or("").trim().chars().take(MAX_MESSAGE).collect();
        if title.chars().count() < 3 || message.chars().count() < 3 {
            return none(false);
        }
        if self.limited(&format!("issues:check:{user}"), self.checks_per_hour, "").is_some() {
            return ok(200, json!({ "match": null, "checked": false, "limited": true }));
        }
        // what the check may name is only what the public queue already shows: never a withdrawn report or a figure request
        let read = self.with_conn(|c| -> rusqlite::Result<Vec<Row>> {
            c.prepare(&format!("SELECT {COLUMNS} FROM issue_reports WHERE withdrawn_at IS NULL AND kind != 'figure_request' ORDER BY created_at DESC LIMIT {CHECK_MAX_REPORTS}"))?
                .query_map([], row)?
                .collect()
        });
        let Ok(rows) = read else { return none(false) };
        let cands: Vec<check::Candidate> = rows.iter().map(|r| check::Candidate { id: r.id, title: r.title.clone(), text: r.message.clone() }).collect();
        let Some((hit, _)) = check::best_match(&title, &message, &cands) else { return none(true) };
        let Some(r) = rows.iter().find(|r| r.id == hit.id) else { return none(true) };
        ok(200, json!({ "match": { "source": "report", "id": r.id, "title": r.title, "outcome": r.status, "detail": r.resolution_note, "mine": r.reporter == user, "by": "words" }, "checked": true }))
    }

    // ---- POST /issues/seen ---------------------------------------------------------------------

    fn seen(&self, user: &str) -> Response {
        let now = self.now();
        match self.with_conn(|c| c.execute("UPDATE issue_reports SET seen_at = ?2 WHERE reporter = ?1", params![user, now])) {
            Ok(_) => ok(200, json!({ "ok": true })),
            Err(_) => unavailable(),
        }
    }

    // ---- POST /issues/{id}/vote ----------------------------------------------------------------

    async fn vote(&self, headers: &HeaderMap, body: Body, id: i64, user: &str) -> Response {
        let v = match self.json_body(headers, body, SMALL_BODY_MAX).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        let vote = match v.get("vote").and_then(Value::as_i64) {
            Some(n @ (-1..=1)) => n,
            _ => return err(400, "bad_request", "vote must be one of: 1, -1, 0"),
        };
        if let Err(r) = self.found(id) {
            return r;
        }
        if let Some(r) = self.limited(&format!("issues:vote:{user}"), self.votes_per_hour, "That is a lot of votes this hour. Try again later.") {
            return r;
        }
        let now = self.now();
        // the voter is always the signed-in account, never the body: a body-supplied identity would let anyone vote as anyone
        let done = self.with_conn(|c| -> rusqlite::Result<Tally> {
            if vote == 0 {
                c.execute("DELETE FROM issue_report_votes WHERE report_id = ?1 AND voter = ?2", params![id, user])?;
            } else {
                c.execute(
                    "INSERT INTO issue_report_votes (report_id, voter, vote, created_at) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (report_id, voter) DO UPDATE SET vote = excluded.vote, created_at = excluded.created_at",
                    params![id, user, vote, now],
                )?;
            }
            tally_of(c, id, user)
        });
        match done {
            Ok(t) => ok(200, json!({ "ok": true, "id": id, "up": t.up, "down": t.down, "score": t.up - t.down, "myVote": vote })),
            Err(_) => unavailable(),
        }
    }

    // ---- POST /issues/{id}/withdraw ------------------------------------------------------------

    async fn withdraw(&self, headers: &HeaderMap, body: Body, id: i64, user: &str) -> Response {
        let v = match self.json_body(headers, body, SMALL_BODY_MAX).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        let Some(withdrawn) = v.get("withdrawn").and_then(Value::as_bool) else { return err(400, "bad_request", "withdrawn must be a boolean") };
        let report = match self.found(id) {
            Ok(r) => r,
            Err(r) => return r,
        };
        if report.reporter != user && !self.is_admin(headers, user) {
            return err(403, "forbidden", "Not your report");
        }
        let at = withdrawn.then(|| self.now());
        match self.with_conn(|c| c.execute("UPDATE issue_reports SET withdrawn_at = ?2 WHERE id = ?1", params![id, at])) {
            Ok(_) => ok(200, json!({ "ok": true, "id": id, "withdrawn": withdrawn })),
            Err(_) => unavailable(),
        }
    }

    // ---- GET /issues/{id}/screenshot -----------------------------------------------------------

    fn screenshot(&self, headers: &HeaderMap, id: i64, user: &str) -> Response {
        let missing = || err(404, "not_found", "There is no such screenshot.");
        let report = match self.find(id) {
            Ok(Some(r)) => r,
            Ok(None) => return missing(),
            Err(r) => return r,
        };
        let Some(key) = &report.screenshot_key else { return missing() };
        // shared screenshots are an admin's opt-in, and a figure request's crop is never one
        let public = report.screenshot_shared && report.kind != "figure_request";
        // the same 404 for a picture the caller may not see as for one that does not exist
        if report.reporter != user && !public && !self.is_admin(headers, user) {
            return missing();
        }
        match self.blobs.as_ref().map(|b| b.get(key)) {
            Some(Ok(Some(bytes))) => {
                let mut res = (StatusCode::OK, bytes).into_response();
                let mime = report.screenshot_type.as_deref().and_then(|m| HeaderValue::from_str(m).ok()).unwrap_or(HeaderValue::from_static("application/octet-stream"));
                res.headers_mut().insert("content-type", mime);
                res.headers_mut().insert("cache-control", HeaderValue::from_static("private, no-store"));
                res
            }
            _ => missing(),
        }
    }

    // ---- POST /issues/{id}/status (admins) -----------------------------------------------------

    async fn set_status(&self, headers: &HeaderMap, body: Body, id: i64, user: &str) -> Response {
        if let Err(r) = self.require_admin(headers, user) {
            return r;
        }
        let v = match self.json_body(headers, body, SMALL_BODY_MAX).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        let Some(status) = v.get("status").and_then(Value::as_str).filter(|s| STATUSES.contains(s)).map(str::to_string) else {
            return err(400, "bad_request", "status must be one of: open, in-progress, fixed, deferred");
        };
        // the key's presence, not its value, decides whether the reply is touched: a plain status flip
        // (the card's dropdown) sends no `note` and must leave the reply that is there alone
        let has_note = v.as_object().is_some_and(|m| m.contains_key("note"));
        let mut note: Option<String> = None;
        if has_note {
            match &v["note"] {
                Value::Null => {}
                Value::String(s) => {
                    let t = s.trim();
                    if t.chars().count() > MAX_NOTE {
                        return err(413, "too_long", &format!("That reply is too long. The limit is {MAX_NOTE} characters."));
                    }
                    note = (!t.is_empty()).then(|| t.to_string());
                }
                _ => return err(400, "bad_request", "note must be a string or null"),
            }
        }
        let old = match self.found(id) {
            Ok(r) => r,
            Err(r) => return r,
        };
        let now = self.now();
        let new_note = if has_note { note.clone() } else { old.resolution_note.clone() };
        // the server's own fingerprint of the request's crop, for its free redraws (never the client's claim)
        let fingerprint = (old.kind == "figure_request" && status == "fixed")
            .then(|| old.screenshot_key.as_ref().and_then(|k| self.blobs.as_ref().and_then(|b| b.get(k).ok().flatten())))
            .flatten()
            .and_then(|bytes| crate::ai::fingerprint::fingerprint(&bytes));
        let moved = old.status != status || old.resolution_note != new_note;
        let done = self.with_conn(|c| -> rusqlite::Result<Option<String>> {
            let tx = c.transaction()?;
            tx.execute(
                "UPDATE issue_reports SET status = ?2, triaged_by = ?3, triaged_at = ?4, resolution_note = ?5,
                    status_changed_at = CASE WHEN ?6 THEN ?4 ELSE status_changed_at END WHERE id = ?1",
                params![id, status, user, now, new_note, moved],
            )?;
            // the figure shipped: its reporter redraws it free from now on (it stays granted if the status moves again)
            if old.kind == "figure_request" && status == "fixed" {
                // a request marked fixed again (or shipped before fingerprints existed) gets its fingerprint now
                tx.execute(
                    "INSERT INTO figure_entitlements (principal, report, question_id, crop_sha256, crop_fingerprint, granted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT (principal, report) DO UPDATE SET crop_fingerprint = COALESCE(crop_fingerprint, excluded.crop_fingerprint)",
                    params![old.reporter, id, old.question_id, old.image_sha256, fingerprint, now],
                )?;
            }
            tx.commit()?;
            email_of(c, &old.reporter)
        });
        let Ok(email) = done else { return unavailable() };
        // the reporter hears of a new status or reply: figure requests always, other reports when they asked
        if moved
            && (old.notify || old.kind == "figure_request")
            && let Some(to) = email
        {
            let mut t = format!("Your verSHion report #{id}, \"{}\", is now {}.\n", old.title, status_label(&status).to_lowercase());
            if let Some(n) = &new_note {
                t.push_str(&format!("\nReply: {n}\n"));
            }
            if old.kind == "figure_request" && status == "fixed" {
                if fingerprint.is_some() {
                    t.push_str("\nThe figure is in the catalog now: Make editable with AI redraws this picture for you free, up to 3 times.\n");
                } else {
                    // no fingerprint of its crop, so no free redraw can be matched: say only that it shipped
                    tracing::warn!("issues: figure request #{id} shipped without a fingerprintable crop, no free redraws");
                    t.push_str("\nThe figure is in the catalog now.\n");
                }
            }
            t.push_str("\nSee all your reports in verSHion: Account, Reports.\n");
            (self.deliver)(vec![Mail { to: Some(to), subject: format!("Your verSHion report #{id}: {}", status_label(&status)), text: t, attachment: None }]);
        }
        if has_note {
            ok(200, json!({ "ok": true, "id": id, "status": status, "resolution_note": note }))
        } else {
            ok(200, json!({ "ok": true, "id": id, "status": status }))
        }
    }

    // ---- POST /issues/{id}/share-screenshot (admins) -------------------------------------------

    async fn share_screenshot(&self, headers: &HeaderMap, body: Body, id: i64, user: &str) -> Response {
        if let Err(r) = self.require_admin(headers, user) {
            return r;
        }
        let v = match self.json_body(headers, body, SMALL_BODY_MAX).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        let Some(shared) = v.get("shared").and_then(Value::as_bool) else { return err(400, "bad_request", "shared must be a boolean") };
        let report = match self.found(id) {
            Ok(r) => r,
            Err(r) => return r,
        };
        if report.kind == "figure_request" {
            return err(400, "bad_request", "A figure request's crop stays private.");
        }
        if report.screenshot_key.is_none() {
            return err(400, "bad_request", "This report has no screenshot to share.");
        }
        match self.with_conn(|c| c.execute("UPDATE issue_reports SET screenshot_shared = ?2 WHERE id = ?1", params![id, shared as i64])) {
            Ok(_) => ok(200, json!({ "ok": true, "id": id, "shared": shared })),
            Err(_) => unavailable(),
        }
    }

    /// Fingerprints the crops of shipped figure requests that have none yet (shipped before fingerprints existed,
    /// or whose crop could not be read then), from their screenshot blobs. Run once at start: the chat turn that
    /// matches a free redraw reads only the database, so the fingerprints must be there beforehand. Idempotent.
    /// Returns how many were filled.
    pub fn backfill_fingerprints(&self) -> usize {
        let Some(blobs) = &self.blobs else { return 0 };
        let todo = self.with_conn(|c| -> rusqlite::Result<Vec<(String, i64, String)>> {
            c.prepare(
                "SELECT e.principal, e.report, r.screenshot_key FROM figure_entitlements e JOIN issue_reports r ON r.id = e.report
                 WHERE e.crop_fingerprint IS NULL AND r.screenshot_key IS NOT NULL",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect()
        });
        let mut filled = 0;
        for (principal, report, key) in todo.unwrap_or_default() {
            match blobs.get(&key).ok().flatten().and_then(|b| crate::ai::fingerprint::fingerprint(&b)) {
                Some(f) => {
                    if self.with_conn(|c| c.execute("UPDATE figure_entitlements SET crop_fingerprint = ?3 WHERE principal = ?1 AND report = ?2 AND crop_fingerprint IS NULL", params![principal, report, f])).is_ok_and(|n| n == 1) {
                        filled += 1;
                    }
                }
                None => tracing::warn!("issues: figure request #{report}'s crop cannot be fingerprinted, its free redraws cannot be matched"),
            }
        }
        filled
    }

    // ---- DELETE /issues/{id} (admins) ----------------------------------------------------------

    fn delete(&self, headers: &HeaderMap, id: i64, user: &str) -> Response {
        if let Err(r) = self.require_admin(headers, user) {
            return r;
        }
        let report = match self.found(id) {
            Ok(r) => r,
            Err(r) => return r,
        };
        let gone = self.with_conn(|c| -> rusqlite::Result<usize> {
            let tx = c.transaction()?;
            let n = tx.execute("DELETE FROM issue_reports WHERE id = ?1", [id])?;
            tx.execute("DELETE FROM issue_report_votes WHERE report_id = ?1", [id])?;
            tx.commit()?;
            Ok(n)
        });
        match gone {
            Ok(0) => return err(404, "not_found", "Report not found"),
            Ok(_) => {}
            Err(_) => return unavailable(),
        }
        // the report is gone either way; a failed picture delete leaves an invisible orphan, never a 500
        let mut screenshot_deleted = false;
        if let (Some(key), Some(blobs)) = (&report.screenshot_key, &self.blobs) {
            screenshot_deleted = blobs.delete(key).is_ok();
        }
        ok(200, json!({ "deleted": id, "screenshotDeleted": screenshot_deleted }))
    }

    async fn handle(&self, method: Method, uri: &Uri, headers: HeaderMap, body: Body) -> Response {
        if method == Method::OPTIONS {
            return StatusCode::NO_CONTENT.into_response();
        }
        let Some(user) = self.auth.user(&headers) else { return err(401, "unauthenticated", "Sign in to send or see reports.") };
        let path = uri.path().trim_end_matches('/');
        let parts: Vec<&str> = path.split('/').skip(2).collect();
        let m = method.as_str();
        match parts.as_slice() {
            [] => match m {
                "GET" => self.list(&headers, uri, &user),
                "POST" => self.create(&headers, body, &user).await,
                _ => err(405, "method_not_allowed", "Use GET or POST /issues."),
            },
            ["check"] if m == "POST" => self.check(&headers, body, &user).await,
            ["seen"] if m == "POST" => self.seen(&user),
            ["check" | "seen"] => err(405, "method_not_allowed", "Use POST."),
            [id, rest @ ..] => {
                let Some(id) = id.parse::<i64>().ok().filter(|n| *n > 0) else { return err(400, "bad_request", "Invalid report id") };
                match (m, rest) {
                    ("DELETE", []) => self.delete(&headers, id, &user),
                    ("POST", ["vote"]) => self.vote(&headers, body, id, &user).await,
                    ("POST", ["withdraw"]) => self.withdraw(&headers, body, id, &user).await,
                    ("POST", ["status"]) => self.set_status(&headers, body, id, &user).await,
                    ("POST", ["share-screenshot"]) => self.share_screenshot(&headers, body, id, &user).await,
                    ("GET", ["screenshot"]) => self.screenshot(&headers, id, &user),
                    (_, [] | ["vote" | "withdraw" | "status" | "share-screenshot" | "screenshot"]) => err(405, "method_not_allowed", "Wrong method for this route."),
                    _ => err(404, "not_found", "Not found."),
                }
            }
        }
    }
}

async fn serve(State(st): State<Arc<IssuesState>>, method: Method, uri: Uri, headers: HeaderMap, body: Body) -> Response {
    st.handle(method, &uri, headers, body).await
}

pub fn router(state: Arc<IssuesState>) -> Router {
    Router::new().route(ISSUES_PATH, any(serve)).route("/issues/{*rest}", any(serve)).with_state(state)
}

#[cfg(test)]
#[path = "issues_tests.rs"]
mod tests;
