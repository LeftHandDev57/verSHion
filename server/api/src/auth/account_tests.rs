//! Tests for `account.rs`: me, export and delete over a real migrated database.
use super::*;
use crate::auth::config::AuthConfig;
use crate::auth::crypto::{derive_keys, sha256};
use crate::auth::device::issue_sudo;
use crate::auth::mail::Outbox;
use crate::auth::password::{Argon2Params, hash_password, params_json};
use crate::auth::session::login;
use crate::db;
use axum::http::{HeaderName, HeaderValue};
use std::path::Path;
use std::sync::Mutex;

const T0: i64 = 1_800_000_000_000;
const FAST: Argon2Params = Argon2Params { m: 8, t: 1, p: 1 };
const PW: &str = "violet-harbor-tractor";

struct World {
    db: Mutex<Connection>,
    cfg: AuthConfig,
    keys: super::super::crypto::Keys,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = db::open(&dir.path().join("t.db")).unwrap();
    db::migrate(&mut conn, &Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker/migrations")).unwrap();
    let mut cfg = AuthConfig::new(&"s".repeat(32), vec![]).unwrap();
    cfg.argon2 = FAST;
    World { db: Mutex::new(conn), keys: derive_keys(&cfg.secret), cfg, _dir: dir }
}

fn hdrs(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut m = HeaderMap::new();
    m.append(HeaderName::from_static("x-forwarded-for"), HeaderValue::from_static("10.0.0.1"));
    for (k, v) in pairs {
        m.append(HeaderName::from_bytes(k.as_bytes()).unwrap(), HeaderValue::from_str(v).unwrap());
    }
    m
}
fn native() -> ClientInfo {
    ClientInfo { mode: ClientMode::Native, origin: None }
}
fn obj(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}
fn bytes(r: Response) -> Value {
    serde_json::from_slice(&tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async { axum::body::to_bytes(r.into_body(), 1_000_000).await.unwrap() })).unwrap_or(Value::Null)
}
fn code(r: Result<Response, HttpError>) -> (u16, String) {
    let e = r.unwrap_err();
    (e.status, e.code)
}

impl World {
    fn ctx(&self) -> Ctx<'_> {
        Ctx { db: &self.db, cfg: &self.cfg, keys: &self.keys, now: T0 }
    }
    fn count(&self, sql: &str) -> i64 {
        self.db.lock().unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
    }
    /// Creates and signs in an account; returns (id, access token, device token).
    fn user(&self, email: &str, trust: &str) -> (String, String, String) {
        let id = uuid_v4();
        let phc = hash_password(PW, FAST).unwrap().phc;
        self.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO users (id, email, email_verified_at, pw_hash, pw_params, display_name, profile, trust, created_at) VALUES (?1, ?2, 1, ?3, ?4, 'Ms R', '{\"school\":\"PV\"}', ?5, 1)",
                params![id, email, phc, params_json(&FAST), trust],
            )
            .unwrap();
        let b = bytes(login(&self.ctx(), &hdrs(&[]), &native(), &obj(json!({ "email": email, "password": PW }))).unwrap());
        (id, b["access_token"].as_str().unwrap().into(), b["device_token"].as_str().unwrap().into())
    }
}

fn bearer(at: &str) -> String {
    format!("Bearer {at}")
}
fn nothing(_: &Transaction, _: &str, _: i64) -> rusqlite::Result<()> {
    Ok(())
}

#[test]
fn me_shows_the_account_and_its_standing() {
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    let b = bytes(me(&w.ctx(), &hdrs(&[("authorization", &bearer(&at))])).unwrap());
    assert_eq!((b["id"].as_str(), b["email"].as_str(), b["email_verified"].clone(), b["trust"].as_str()), (Some(id.as_str()), Some("a@x.org"), json!(true), Some("pending")));
    assert_eq!((b["display_name"].as_str(), b["profile"]["school"].as_str(), b["status"]["state"].as_str()), (Some("Ms R"), Some("PV"), Some("pending")));
    assert_eq!(code(me(&w.ctx(), &hdrs(&[]))).0, 401);
    // Whether a LeftHandDev identity is linked to this account (the Account screen offers "Link LeftHandDev" only when not).
    assert_eq!(b["linked"], json!(false));
    w.db.lock().unwrap().execute("INSERT INTO rauthy_identities (subject, user_id) VALUES ('s1', ?1)", [&id]).unwrap();
    assert_eq!(bytes(me(&w.ctx(), &hdrs(&[("authorization", &bearer(&at))])).unwrap())["linked"], json!(true));
    w.db.lock().unwrap().execute("DELETE FROM rauthy_identities", []).unwrap();
    w.db
        .lock()
        .unwrap()
        .execute_batch(&format!("INSERT INTO approval_requests (id, user_id, requested_at, decided_at, decision, reason) VALUES ('r1', '{id}', 1, 1000, 'rejected', 'no evidence')"))
        .unwrap();
    let b = bytes(me(&w.ctx(), &hdrs(&[("authorization", &bearer(&at))])).unwrap());
    assert_eq!((b["status"]["state"].as_str(), b["status"]["reason"].as_str(), b["status"]["can_reapply"].clone()), (Some("rejected"), Some("no evidence"), json!(true)));
    w.db.lock().unwrap().execute("UPDATE users SET trust = 'teacher'", []).unwrap();
    let b = bytes(me(&w.ctx(), &hdrs(&[("authorization", &bearer(&at))])).unwrap());
    assert_eq!(b["status"]["state"], "approved");
}

#[test]
fn export_lists_the_account_sessions_applications_and_the_apps_extra_section() {
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    w.db
        .lock()
        .unwrap()
        .execute_batch(&format!("INSERT INTO approval_requests (id, user_id, requested_at, note) VALUES ('r1', '{id}', 5, 'reviewer note')"))
        .unwrap();
    let extra = |_: &Connection, uid: &str| -> Map<String, Value> { obj(json!({ "items": [{ "owner": uid }] })) };
    let b = bytes(export(&w.ctx(), &hdrs(&[("authorization", &bearer(&at))]), &extra).unwrap());
    assert_eq!((b["account"]["email"].as_str(), b["account"]["profile"]["school"].as_str()), (Some("a@x.org"), Some("PV")));
    assert_eq!((b["sessions"].as_array().unwrap().len(), b["sessions"][0]["current"].clone()), (1, json!(true)));
    assert_eq!(b["approval"]["requested_at"], 5);
    assert!(!b.to_string().contains("reviewer note"), "never reviewer notes");
    assert_eq!(b["items"][0]["owner"].as_str(), Some(id.as_str()));
}

#[test]
fn delete_needs_the_password_tombstones_the_account_and_ends_everything() {
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    w.db
        .lock()
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO approval_requests (id, user_id, requested_at, note, display_name_snapshot) VALUES ('r1', '{id}', 5, 'pii', 'Ms R');
             INSERT INTO email_tokens (id, user_id, kind, token_hash, created_at, expires_at) VALUES ('t1', '{id}', 'reset', 'h', 1, 2);"
        ))
        .unwrap();
    let h = hdrs(&[("authorization", &bearer(&at))]);
    assert_eq!(code(delete_account(&w.ctx(), &h, &native(), &obj(json!({ "password": "wrong-password-here" })), &nothing, &mut Outbox::new())), (401, "invalid_credentials".into()));
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE deleted_at IS NULL"), 1);
    let called = std::cell::Cell::new(0);
    let hook = |_: &Transaction, uid: &str, _: i64| -> rusqlite::Result<()> {
        assert!(!uid.is_empty());
        called.set(called.get() + 1);
        Ok(())
    };
    let r = delete_account(&w.ctx(), &h, &native(), &obj(json!({ "password": PW })), &hook, &mut Outbox::new()).unwrap();
    assert_eq!(r.status(), 204);
    assert_eq!(called.get(), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE email IS NULL AND pw_hash IS NULL AND display_name IS NULL AND profile IS NULL AND deleted_at IS NOT NULL AND deleted_email_hmac IS NOT NULL"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM sessions") + w.count("SELECT COUNT(*) FROM email_tokens"), 0);
    assert_eq!(w.count("SELECT COUNT(*) FROM approval_requests WHERE note IS NULL AND display_name_snapshot IS NULL AND decision = 'account_deleted'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM auth_audit WHERE action = 'account_deleted' AND prev_trust = 'pending'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM rate_limits WHERE key LIKE 'a:%'"), 0, "the account's counters go with it");
    assert_eq!(code(me(&w.ctx(), &h)).0, 401, "the old access token is dead");
    assert_eq!(code(delete_account(&w.ctx(), &h, &native(), &obj(json!({ "password": PW })), &nothing, &mut Outbox::new())).0, 401);
}

#[test]
fn a_failing_cleanup_hook_rolls_the_whole_deletion_back() {
    let w = world();
    let (_, at, _) = w.user("a@x.org", "pending");
    let boom = |_: &Transaction, _: &str, _: i64| -> rusqlite::Result<()> { Err(rusqlite::Error::InvalidQuery) };
    assert_eq!(code(delete_account(&w.ctx(), &hdrs(&[("authorization", &bearer(&at))]), &native(), &obj(json!({ "password": PW })), &boom, &mut Outbox::new())).0, 500);
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE deleted_at IS NULL AND email = 'a@x.org'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM sessions WHERE revoked_at IS NULL"), 1);
}

#[test]
fn the_last_admin_cannot_delete_themselves_and_an_admin_needs_a_device_and_sudo() {
    let w = world();
    let (id, at, dev) = w.user("root@x.org", "admin");
    let auth = bearer(&at);
    let body = obj(json!({ "password": PW }));
    assert_eq!(code(delete_account(&w.ctx(), &hdrs(&[("authorization", &auth)]), &native(), &body, &nothing, &mut Outbox::new())), (403, "known_device_required".into()));
    assert_eq!(code(delete_account(&w.ctx(), &hdrs(&[("authorization", &auth), ("x-device-token", &dev)]), &native(), &body, &nothing, &mut Outbox::new())), (403, "sudo_required".into()));
    let fam: String = w.db.lock().unwrap().query_row("SELECT family_id FROM sessions", [], |r| r.get(0)).unwrap();
    let (sudo, _) = issue_sudo(&w.keys, &Principal { user_id: id.clone(), session_family: fam, trust: "admin".into() }, 0, T0);
    let full = hdrs(&[("authorization", &auth), ("x-device-token", &dev), ("x-sudo-token", &sudo)]);
    assert_eq!(code(delete_account(&w.ctx(), &full, &native(), &body, &nothing, &mut Outbox::new())), (409, "last_admin".into()));
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE deleted_at IS NULL"), 1);
    // With a second active admin the first can go.
    w.db.lock().unwrap().execute("INSERT INTO users (id, email, email_verified_at, trust, created_at) VALUES ('other', 'o@x.org', 1, 'admin', 1)", []).unwrap();
    let mut out = Outbox::new();
    assert_eq!(delete_account(&w.ctx(), &full, &native(), &body, &nothing, &mut out).unwrap().status(), 204);
    assert!(out.iter().any(|m| m.kind == crate::auth::mail::MailKind::AdminAlert && m.reason.as_deref() == Some("admin_account_deleted")), "deleting an admin account alerts the others");
    let _ = sha256("");
}

#[test]
fn deletion_attempts_are_limited_per_account() {
    let w = world();
    let (_, at, _) = w.user("a@x.org", "pending");
    let h = hdrs(&[("authorization", &bearer(&at))]);
    let mut stopped = false;
    for _ in 0..8 {
        stopped |= delete_account(&w.ctx(), &h, &native(), &obj(json!({ "password": "wrong-password-here" })), &nothing, &mut Outbox::new()).is_err_and(|e| e.status == 429);
    }
    assert!(stopped, "five an hour");
}

#[test]
fn a_rejected_applicant_reapplies_after_the_cooldown_with_a_new_row() {
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    let h = hdrs(&[("authorization", &bearer(&at))]);
    let profile = obj(json!({ "display_name": "Ms Rivera", "school": "New School", "staff_page": "https://newschool.example.org/staff/rivera", "adult_school_employee": true }));
    assert_eq!(code(reapply(&w.ctx(), &h, &profile)), (409, "not_eligible".into()), "nothing to reapply to");
    w.db.lock().unwrap().execute_batch(&format!("INSERT INTO approval_requests (id, user_id, requested_at, decided_at, decision) VALUES ('r1', '{id}', 1, {}, 'rejected')", T0 - 86_400_000)).unwrap();
    let e = reapply(&w.ctx(), &h, &profile).unwrap_err();
    assert_eq!((e.status, e.code.as_str(), e.extra.get("reapply_after")), (429, "cooldown", Some(&json!(T0 - 86_400_000 + 7 * 86_400_000))));
    assert!(e.headers.iter().any(|(k, v)| k == "Retry-After" && v == "518400"));
    w.db.lock().unwrap().execute("UPDATE approval_requests SET decided_at = 1000", []).unwrap();
    let r = reapply(&w.ctx(), &h, &profile).unwrap();
    assert_eq!(r.status(), 202);
    assert_eq!(w.count("SELECT COUNT(*) FROM approval_requests"), 2);
    assert_eq!(w.count("SELECT COUNT(*) FROM approval_requests WHERE decided_at IS NULL AND display_name_snapshot = 'Ms Rivera'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM auth_audit WHERE action = 'reapply' AND actor_kind = 'user'"), 1);
    assert_eq!(code(reapply(&w.ctx(), &h, &profile)), (409, "not_eligible".into()), "one open application at a time");
    assert_eq!(code(reapply(&w.ctx(), &h, &obj(json!({ "display_name": "x" })))).0, 400);
}

/// An applicant who signed in without school details (a first LeftHandDev sign-in) sends them once: same checks as signup,
/// written to their row and to the OPEN application, with the admins told then.
#[test]
fn a_pending_applicant_without_details_sends_them_once_and_the_open_application_carries_them() {
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    // The shape a first LeftHandDev sign-in leaves: no name, no profile, one open application with an empty snapshot.
    w.db.lock().unwrap().execute("UPDATE users SET display_name = NULL, profile = NULL", []).unwrap();
    w.db.lock().unwrap().execute_batch(&format!("INSERT INTO approval_requests (id, user_id, requested_at, email_domain) VALUES ('r1', '{id}', 1, 'x.org')")).unwrap();
    let h = hdrs(&[("authorization", &bearer(&at))]);
    let details = obj(json!({ "display_name": "Ms Rivera", "school": "Pleasant Valley HS", "staff_page": "https://pvhs.example.org/staff/rivera", "adult_school_employee": true }));
    let mut out = Outbox::new();
    let r = apply(&w.ctx(), &h, &details, &mut out).unwrap();
    assert_eq!(r.status(), 202);
    assert_eq!(bytes(r)["request_id"], json!("r1"));
    // The account and the OPEN application both carry the details; nothing else changed.
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE display_name = 'Ms Rivera' AND json_extract(profile, '$.school') = 'Pleasant Valley HS' AND json_extract(profile, '$.staff_page') = 'https://pvhs.example.org/staff/rivera' AND json_extract(profile, '$.adult_school_employee_at') IS NOT NULL AND trust = 'pending'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM approval_requests WHERE id = 'r1' AND decided_at IS NULL AND display_name_snapshot = 'Ms Rivera' AND json_extract(profile_snapshot, '$.school') = 'Pleasant Valley HS'"), 1);
    assert_eq!(w.count("SELECT COUNT(*) FROM approval_requests"), 1, "no new application row");
    assert_eq!(w.count("SELECT COUNT(*) FROM auth_audit WHERE action = 'apply' AND actor_kind = 'user'"), 1);
    let queued: Vec<_> = out.into_iter().collect();
    assert_eq!(queued.len(), 1, "the admins are told once");
    assert!(matches!(queued[0].kind, MailKind::NewApplication) && queued[0].to == id);
    // /me now shows them.
    let b = bytes(me(&w.ctx(), &h).unwrap());
    assert_eq!((b["display_name"].as_str(), b["profile"]["school"].as_str(), b["status"]["state"].as_str()), (Some("Ms Rivera"), Some("Pleasant Valley HS"), Some("pending")));
    // Once: the details are there now, so a second send is not an application (and tells nobody again).
    let mut again = Outbox::new();
    assert_eq!(code(apply(&w.ctx(), &h, &details, &mut again)), (409, "not_eligible".into()));
    assert_eq!(again.into_iter().count(), 0);
}

#[test]
fn applying_is_refused_unless_the_account_is_pending_without_details_and_has_an_open_application() {
    let details = obj(json!({ "display_name": "Ms Rivera", "school": "PV", "staff_page": "https://pvhs.example.org/staff/rivera", "adult_school_employee": true }));
    let no_details = |w: &World| w.db.lock().unwrap().execute("UPDATE users SET display_name = NULL, profile = NULL", []).unwrap();
    let open = |w: &World, id: &str| w.db.lock().unwrap().execute_batch(&format!("INSERT INTO approval_requests (id, user_id, requested_at) VALUES ('r1', '{id}', 1)")).unwrap();
    let refused = |w: &World, at: &str| code(apply(&w.ctx(), &hdrs(&[("authorization", &bearer(at))]), &details, &mut Outbox::new()));
    // Already has details (a normal signup): only `reapply` after a rejection.
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    open(&w, &id);
    assert_eq!(refused(&w, &at), (409, "not_eligible".into()));
    // No open application (the last one was decided).
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    no_details(&w);
    w.db.lock().unwrap().execute_batch(&format!("INSERT INTO approval_requests (id, user_id, requested_at, decided_at, decision) VALUES ('r1', '{id}', 1, 2, 'rejected')")).unwrap();
    assert_eq!(refused(&w, &at), (409, "not_eligible".into()));
    // Not pending: a teacher (approved) or an admin has nothing to apply for.
    for trust in ["teacher", "admin"] {
        let w = world();
        let (id, at, _) = w.user("a@x.org", trust);
        no_details(&w);
        open(&w, &id);
        assert_eq!(refused(&w, &at), (409, "not_eligible".into()), "{trust}");
    }
    // Suspended.
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    no_details(&w);
    open(&w, &id);
    w.db.lock().unwrap().execute("UPDATE users SET suspended_at = 5", []).unwrap();
    assert!(matches!(refused(&w, &at).0, 401 | 403 | 409), "a suspended account never applies");
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE profile IS NOT NULL"), 0);
}

#[test]
fn applying_needs_a_session_and_the_same_details_signup_asks_for() {
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    w.db.lock().unwrap().execute("UPDATE users SET display_name = NULL, profile = NULL", []).unwrap();
    w.db.lock().unwrap().execute_batch(&format!("INSERT INTO approval_requests (id, user_id, requested_at) VALUES ('r1', '{id}', 1)")).unwrap();
    let h = hdrs(&[("authorization", &bearer(&at))]);
    let good = json!({ "display_name": "Ms Rivera", "school": "PV", "staff_page": "https://pvhs.example.org/staff/rivera", "adult_school_employee": true });
    assert_eq!(code(apply(&w.ctx(), &hdrs(&[]), &obj(good.clone()), &mut Outbox::new())).0, 401, "no session");
    for (field, bad) in [("display_name", json!("")), ("school", json!("")), ("staff_page", json!("not a link")), ("staff_page", json!("https://user:pw@pvhs.example.org/")), ("adult_school_employee", json!(false))] {
        let mut body = good.clone();
        body[field] = bad;
        assert_eq!(code(apply(&w.ctx(), &h, &obj(body), &mut Outbox::new())).0, 400, "{field}");
    }
    let mut missing = good.clone();
    missing.as_object_mut().unwrap().remove("staff_page");
    assert_eq!(code(apply(&w.ctx(), &h, &obj(missing), &mut Outbox::new())).0, 400, "the staff page is required");
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE profile IS NOT NULL OR display_name IS NOT NULL"), 0, "nothing was written");
    assert_eq!(w.count("SELECT COUNT(*) FROM approval_requests WHERE profile_snapshot IS NOT NULL"), 0);
}

#[test]
fn sending_details_is_limited_per_account() {
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    w.db.lock().unwrap().execute("UPDATE users SET display_name = NULL, profile = '{\"school\":\"PV\"}'", []).unwrap();
    w.db.lock().unwrap().execute_batch(&format!("INSERT INTO approval_requests (id, user_id, requested_at) VALUES ('r1', '{id}', 1)")).unwrap();
    let h = hdrs(&[("authorization", &bearer(&at))]);
    let details = obj(json!({ "display_name": "Ms Rivera", "school": "PV", "staff_page": "https://pvhs.example.org/staff/rivera", "adult_school_employee": true }));
    let stopped = (0..12).any(|_| apply(&w.ctx(), &h, &details, &mut Outbox::new()).err().is_some_and(|e| e.status == 429));
    assert!(stopped, "ten a day");
}

fn sudo_for(w: &World, id: &str, epoch: i64) -> String {
    let fam: String = w.db.lock().unwrap().query_row("SELECT family_id FROM sessions WHERE user_id = ?1", [id], |r| r.get(0)).unwrap();
    issue_sudo(&w.keys, &Principal { user_id: id.into(), session_family: fam, trust: "pending".into() }, epoch, T0).0
}

#[test]
fn a_sudo_token_stands_in_for_the_password_for_everyone_even_an_account_that_has_none() {
    let w = world();
    let (id, at, _) = w.user("a@x.org", "pending");
    let sudo = sudo_for(&w, &id, 0);
    let plain = hdrs(&[("authorization", &bearer(&at))]);
    let with = hdrs(&[("authorization", &bearer(&at)), ("x-sudo-token", &sudo)]);
    // Passwords on, no proof at all: still asks for the password.
    assert_eq!(code(delete_account(&w.ctx(), &plain, &native(), &obj(json!({})), &nothing, &mut Outbox::new())), (400, "invalid_request".into()));
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE deleted_at IS NULL"), 1);
    // No password in the body, a valid sudo token: deleted.
    assert_eq!(delete_account(&w.ctx(), &with, &native(), &obj(json!({})), &nothing, &mut Outbox::new()).unwrap().status(), 204);
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE deleted_at IS NOT NULL AND pw_hash IS NULL"), 1);

    // An account that signed up through LeftHandDev has no password at all: a password cannot delete it, a sudo token can.
    let w = world();
    let (id, at, _) = w.user("b@x.org", "pending");
    w.db.lock().unwrap().execute("UPDATE users SET pw_hash = NULL, pw_params = NULL", []).unwrap();
    let sudo = sudo_for(&w, &id, 0);
    let plain = hdrs(&[("authorization", &bearer(&at))]);
    assert_eq!(code(delete_account(&w.ctx(), &plain, &native(), &obj(json!({ "password": PW })), &nothing, &mut Outbox::new())), (401, "invalid_credentials".into()));
    let with = hdrs(&[("authorization", &bearer(&at)), ("x-sudo-token", &sudo)]);
    assert_eq!(delete_account(&w.ctx(), &with, &native(), &obj(json!({})), &nothing, &mut Outbox::new()).unwrap().status(), 204);
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE deleted_at IS NULL"), 0);
}

#[test]
fn with_passwords_off_only_a_sudo_token_deletes_and_a_stale_one_does_not() {
    let mut w = world();
    w.cfg.password_login = false;
    let (id, at, _) = w.user("a@x.org", "pending");
    let plain = hdrs(&[("authorization", &bearer(&at))]);
    assert_eq!(code(delete_account(&w.ctx(), &plain, &native(), &obj(json!({ "password": PW })), &nothing, &mut Outbox::new())), (403, "sudo_required".into()), "the right password is not accepted");
    assert_eq!(code(delete_account(&w.ctx(), &plain, &native(), &obj(json!({})), &nothing, &mut Outbox::new())), (403, "sudo_required".into()));
    // A token made before the device epoch moved (a reset, a log-out-everywhere) is dead.
    let old = sudo_for(&w, &id, 0);
    w.db.lock().unwrap().execute("UPDATE users SET device_epoch = 1", []).unwrap();
    let stale = hdrs(&[("authorization", &bearer(&at)), ("x-sudo-token", &old)]);
    assert_eq!(code(delete_account(&w.ctx(), &stale, &native(), &obj(json!({})), &nothing, &mut Outbox::new())), (403, "sudo_required".into()));
    assert_eq!(w.count("SELECT COUNT(*) FROM users WHERE deleted_at IS NULL"), 1);
    let fresh = hdrs(&[("authorization", &bearer(&at)), ("x-sudo-token", &sudo_for(&w, &id, 1))]);
    assert_eq!(delete_account(&w.ctx(), &fresh, &native(), &obj(json!({})), &nothing, &mut Outbox::new()).unwrap().status(), 204);
}

#[test]
fn an_admin_with_no_known_device_deletes_with_a_sudo_token_only_while_passwords_are_off() {
    for off in [true, false] {
        let mut w = world();
        w.cfg.password_login = !off;
        let (id, at, _) = w.user("root@x.org", "admin");
        w.db.lock().unwrap().execute("INSERT INTO users (id, email, email_verified_at, trust, created_at) VALUES ('other', 'o@x.org', 1, 'admin', 1)", []).unwrap();
        let sudo = sudo_for(&w, &id, 0);
        let no_sudo = hdrs(&[("authorization", &bearer(&at))]);
        assert_eq!(code(delete_account(&w.ctx(), &no_sudo, &native(), &obj(json!({})), &nothing, &mut Outbox::new())), (403, if off { "sudo_required" } else { "known_device_required" }.into()), "off={off}");
        let with = hdrs(&[("authorization", &bearer(&at)), ("x-sudo-token", &sudo)]);
        let r = delete_account(&w.ctx(), &with, &native(), &obj(json!({})), &nothing, &mut Outbox::new());
        if off {
            assert_eq!(r.unwrap().status(), 204, "no device cookie needed, the sudo step is");
        } else {
            assert_eq!(code(r), (403, "known_device_required".into()), "unchanged while passwords are on");
        }
    }
}
