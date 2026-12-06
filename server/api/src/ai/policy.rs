//! Who may call the relay and what it costs them (port of `principal`, `checkQuota`, `balance`,
//! `startService` and the session gate in worker/src/ai/index.ts). No HTTP here: every function returns an
//! `Outcome` (status, body, headers) that the route layer turns into a response, so the rules are tested alone.
use super::credits::{DAY_MS, FreeKind, HOUR_MS, Service, WEEK_MS, describe_services, utc_day_start, utc_month_start, utc_next_month_start, utc_week_start};
use super::request::error_body;
use super::store::{AiStore, NewSession, Reported};
use serde_json::{Value, json};

pub struct Limits {
    pub max_image_bytes: usize,
    pub max_out_tokens: i64,
    /// Chat turns per principal per hour (callers without a credit session).
    pub chat_per_hour: i64,
    /// Credits a signed-in user gets each UTC week (Monday 00:00).
    pub weekly_credits: i64,
    pub import_per_day: i64,
    /// US dollars the upstream may bill in a UTC day: the budget guard for the whole key.
    pub daily_usd: f64,
    pub max_pages: i64,
    /// Import pages free each UTC calendar month (owner, 2026-12-04: 20).
    pub free_import_pages_month: i64,
    /// AI redraws ("Make editable with AI", the `figure` service) free each month (owner: 3).
    pub free_redraws_month: i64,
    /// Redraw sessions a no fit or failure may give back per account per UTC day: the bound on a
    /// client that reports a fit as a no fit to redraw for free.
    pub refunds_per_day: i64,
    /// Whether the weekly allowance also pays for import and the redraws once their monthly free
    /// tier is used. The owner priced them on the free tier and purchased credits only: false.
    pub weekly_pays_tiered: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_image_bytes: 4 * 1024 * 1024, max_out_tokens: 8192, chat_per_hour: 120, weekly_credits: 40, import_per_day: 20, daily_usd: 5.0, max_pages: 20,
            free_import_pages_month: 20, free_redraws_month: 3, refunds_per_day: 5, weekly_pays_tiered: false,
        }
    }
}

impl Limits {
    pub fn free_month(&self, k: FreeKind) -> i64 {
        match k {
            FreeKind::ImportPages => self.free_import_pages_month,
            FreeKind::Redraws => self.free_redraws_month,
        }
    }
}

/// How long after a redraw session opens its outcome may still be reported (its lifetime plus a
/// little for the app to send it).
pub const OUTCOME_WINDOW_MS: i64 = 45 * 60_000;

/// TODO(figure-requests): a teacher whose "Request this figure" ships may redraw that figure free.
/// When the issues panel records shipped requests, look the entitlement up here (by account and
/// the request id the app sends with the `figure` service) and return true to make the session a
/// free redraw outside the monthly count. Always false until then.
pub fn shipped_request_entitles(_store: &mut AiStore, _user: &str, _body: &Value) -> bool {
    false
}

#[derive(Debug, PartialEq)]
pub struct Outcome {
    pub status: u16,
    pub body: Value,
    pub headers: Vec<(&'static str, String)>,
}

impl Outcome {
    pub fn json(status: u16, body: Value) -> Self {
        Self { status, body, headers: vec![] }
    }
    pub fn err(status: u16, code: &str, message: &str) -> Self {
        Self::json(status, error_body(code, message))
    }
    fn with(mut self, name: &'static str, value: String) -> Self {
        self.headers.push((name, value));
        self
    }
    fn not_ready() -> Self {
        Self::err(503, "quota_unavailable", "The AI service is not ready. Try again later.")
    }
}

#[derive(Debug, PartialEq)]
pub struct Caller {
    pub user_id: String,
    /// Only a signed-in account is on credits: the relay key and a keyless native client have no identity to count against.
    pub credited: bool,
}

/// Constant-time comparison, so a wrong relay key cannot be found one byte at a time.
pub fn same_secret(a: &str, b: &str) -> bool {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    if x.len() != y.len() {
        return false;
    }
    x.iter().zip(y).fold(0u8, |d, (p, q)| d | (p ^ q)) == 0
}

/// The token of an `Authorization: Bearer <token>` header (`^Bearer\s+(\S+)$`, case-insensitive scheme).
pub fn bearer_token(header: Option<&str>) -> Option<&str> {
    let h = header?;
    let (scheme, rest) = h.split_at_checked(6)?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = rest.trim_start_matches(|c: char| c.is_whitespace());
    (token.len() < rest.len() && !token.is_empty() && !token.contains(char::is_whitespace)).then_some(token)
}

pub struct CallerInput<'a> {
    /// The user id when a valid pool session token was presented.
    pub signed_in: Option<&'a str>,
    pub bearer: Option<&'a str>,
    pub origin: Option<&'a str>,
    pub allowed_origins: &'a [String],
    pub relay_key: Option<&'a str>,
}

/// The caller: a pool user, the relay key, or (keyless deployment, no Origin) the native app.
pub fn resolve_caller(i: &CallerInput) -> Result<Caller, Outcome> {
    // Same origin rule as the pool: a browser may only call from the app's own origins.
    if let Some(o) = i.origin {
        if !i.allowed_origins.iter().any(|a| a == o) {
            return Err(Outcome::err(403, "origin_not_allowed", "This origin may not call the relay."));
        }
    }
    if let Some(u) = i.signed_in {
        return Ok(Caller { user_id: u.into(), credited: true });
    }
    if let (Some(key), Some(token)) = (i.relay_key, i.bearer) {
        if same_secret(token, key) {
            return Ok(Caller { user_id: "relay".into(), credited: false });
        }
    }
    // With no relay key the native app (no Origin) may use the relay: such a deployment must stay unreachable.
    if i.relay_key.is_some() || i.origin.is_some() {
        return Err(Outcome::err(401, "unauthenticated", "Sign in first, or use the relay key."));
    }
    Ok(Caller { user_id: "native".into(), credited: false })
}

fn until_midnight(now: i64) -> String {
    // Whole seconds, rounded up.
    ((utc_day_start(now) + DAY_MS - now + 999) / 1000).to_string()
}

/// The account's daily dollar cap and this caller's hourly turn cap; None when both have room. Counted from
/// usage rows, so two requests racing at the line can both pass: a budget guard, not an exact meter. Fails
/// closed: a quota that cannot be read must not become an open relay.
pub fn check_quota(store: &mut AiStore, lim: &Limits, user: &str, on_session: bool, now: i64) -> Option<Outcome> {
    let read = (|| -> rusqlite::Result<Option<Outcome>> {
        if store.cost_since(utc_day_start(now))? >= lim.daily_usd {
            return Ok(Some(Outcome::err(429, "quota_exhausted", "The AI allowance for today is used up.").with("Retry-After", until_midnight(now))));
        }
        // A credit session has its own call budget; the per-hour turn cap is for callers without one.
        if !on_session && store.chat_turns_since(user, now - HOUR_MS)? >= lim.chat_per_hour {
            return Ok(Some(Outcome::err(429, "rate_limited", "Too many requests this hour. Try again later.").with("Retry-After", "600".into())));
        }
        Ok(None)
    })();
    read.unwrap_or_else(|_| {
        tracing::error!("ai: quota unavailable");
        Some(Outcome::not_ready())
    })
}

/// `GET /ai/credits`: the weekly balance and the price list.
pub fn balance(store: &mut AiStore, lim: &Limits, who: &Caller, now: i64) -> Outcome {
    if !who.credited {
        return Outcome::json(200, json!({ "unlimited": true, "services": describe_services() }));
    }
    let week_start = utc_week_start(now);
    let read = (|| -> rusqlite::Result<Outcome> {
        store.refund_expired(&who.user_id, now)?;
        let used = store.credits_spent(&who.user_id, week_start, now)?;
        let purchased = store.purchased_balance(&who.user_id)?;
        let free_month = free_month(store, lim, &who.user_id, now)?;
        Ok(Outcome::json(
            200,
            json!({ "allowance": lim.weekly_credits, "used": used, "left": (lim.weekly_credits - used).max(0), "purchased": purchased, "resets_at": week_start + WEEK_MS, "free_month": free_month, "services": describe_services() }),
        ))
    })();
    read.unwrap_or_else(|_| {
        tracing::error!("ai: credits unavailable");
        Outcome::not_ready()
    })
}

/// The monthly free tier: each counter's allowance, use and what is left, and when it comes back.
fn free_month(store: &mut AiStore, lim: &Limits, user: &str, now: i64) -> rusqlite::Result<Value> {
    let month = utc_month_start(now);
    let counter = |store: &mut AiStore, service: Service, cap: i64| -> rusqlite::Result<Value> {
        let used = store.free_units_used(user, service.id(), month, now)?;
        Ok(json!({ "allowance": cap, "used": used, "left": (cap - used).max(0) }))
    };
    Ok(json!({
        "import_pages": counter(store, Service::Import, lim.free_import_pages_month)?,
        "redraws": counter(store, Service::Figure, lim.free_redraws_month)?,
        "resets_at": utc_next_month_start(now),
    }))
}

/// `POST /ai/outcome`: the app says how a redraw session ended. `fit` keeps the charge; `no_fit` or
/// `failed` gives it back (purchased part refunded once, free units returned), at most
/// `refunds_per_day` sessions a day per account; past that the outcome is recorded and kept.
/// Either way the session is closed. The report is the client's word: the bounds are one report
/// per session, the account's own redraw sessions only, a short window, the session closing, and
/// the daily refund limit.
pub fn report_outcome(store: &mut AiStore, lim: &Limits, body: &Value, who: &Caller, now: i64) -> Outcome {
    if !who.credited {
        return Outcome::json(200, json!({ "recorded": false, "refunded": false, "unlimited": true }));
    }
    let id = body.get("session").and_then(Value::as_str).filter(|s| s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    let Some(id) = id else { return Outcome::err(400, "bad_request", "A session id is required.") };
    let outcome = match body.get("outcome").and_then(Value::as_str) {
        Some(o @ ("fit" | "no_fit" | "failed")) => o,
        _ => return Outcome::err(400, "bad_request", "outcome must be fit, no_fit or failed."),
    };
    let run = (|| -> rusqlite::Result<Outcome> {
        let under_limit = store.refunds_since(&who.user_id, utc_day_start(now))? < lim.refunds_per_day;
        let give_back = outcome != "fit" && under_limit;
        Ok(match store.report_outcome(id, &who.user_id, outcome, give_back, now, OUTCOME_WINDOW_MS)? {
            Reported::Refused => Outcome::err(409, "outcome_refused", "This session's outcome was already reported, has expired, or is not a redraw."),
            Reported::Kept => Outcome::json(200, json!({ "recorded": true, "refunded": false, "limited": outcome != "fit" })),
            Reported::Refunded { credits } => Outcome::json(200, json!({ "recorded": true, "refunded": true, "credits": credits, "purchased": store.purchased_balance(&who.user_id)? })),
        })
    })();
    run.unwrap_or_else(|_| {
        tracing::error!("ai: could not record a redraw outcome");
        Outcome::not_ready()
    })
}

/// `POST /ai/service`: prices a service, charges its credits and opens a session with a call budget. The client
/// names the service and the page count; the price, the call budget and the lifetime are the server's.
pub fn start_service(store: &mut AiStore, lim: &Limits, body: &Value, who: &Caller, credits_on: bool, now: i64) -> Outcome {
    let Some(service) = body.get("service").and_then(Value::as_str).and_then(Service::parse) else {
        return Outcome::err(400, "bad_request", "Unknown service.");
    };
    let mut pages = 0;
    if service.takes_pages() {
        pages = body.get("pages").and_then(Value::as_f64).map(|p| p.floor() as i64).unwrap_or(0);
        if pages < 1 {
            return Outcome::err(400, "bad_request", "pages must be a positive whole number.");
        }
        if pages > service.max_pages() {
            return Outcome::err(400, "too_many_pages", &format!("At most {} pages for this service.", service.max_pages()));
        }
    }
    // No identity to count credits against: no charge, no session.
    if !who.credited || !credits_on {
        return Outcome::json(200, json!({ "session": null, "credits": 0, "unlimited": true }));
    }
    // Derive an account-scoped session id. Keeping the operation mapping in the session
    // row gives it exactly the same erasure and retention policy, without another table.
    let operation = match body.get("operation") {
        None => None,
        Some(v) => match v.as_str().filter(|s| s.len()==32 && s.bytes().all(|b|b.is_ascii_hexdigit() && !b.is_ascii_uppercase())) {
            Some(id) => {
                use sha2::{Digest,Sha256};
                let mut hash=Sha256::new(); hash.update(b"vershion-ai-operation-v1\0"); hash.update(who.user_id.as_bytes()); hash.update([0]); hash.update(id.as_bytes());
                Some(hash.finalize()[..16].iter().map(|b|format!("{b:02x}")).collect::<String>())
            },
            None => return Outcome::err(400,"bad_request","Invalid operation id."),
        }
    };
    let week_start = utc_week_start(now);
    let month_start = utc_month_start(now);
    let free_cap = service.free_kind().map(|k| lim.free_month(k)).unwrap_or(0);
    // A shipped figure request redraws free, outside the monthly count (see the TODO there).
    let entitled = service == Service::Figure && shipped_request_entitles(store, &who.user_id, body);
    let run = (|| -> rusqlite::Result<Outcome> {
        if let Some(id)=&operation {
            if let Some(mut existing)=store.operation_session(id,&who.user_id)? {
                if existing["service"]!=service.id() || existing["pages"]!=pages {
                    return Ok(Outcome::err(409,"operation_conflict","This operation was already started with different inputs."));
                }
                if existing["expires_at"].as_i64().unwrap_or(0)<=now {
                    return Ok(Outcome::err(409,"operation_expired","This operation has expired. Start a new operation."));
                }
                existing["session"]=json!(id);
                existing["left"]=json!((lim.weekly_credits-store.credits_spent(&who.user_id,week_start,now)?).max(0));
                existing["purchased"]=json!(store.purchased_balance(&who.user_id)?);
                existing["resets_at"]=json!(week_start+WEEK_MS);
                return Ok(Outcome::json(200,existing));
            }
        }
        if store.cost_since(utc_day_start(now))? >= lim.daily_usd {
            return Ok(Outcome::err(429, "quota_exhausted", "The AI allowance for today is used up.").with("Retry-After", until_midnight(now)));
        }
        store.refund_expired(&who.user_id, now)?;
        // The monthly free tier pays first (import pages, a redraw); then the weekly allowance (for the
        // services it pays for); then the purchased balance. A negative balance (a refund took back
        // credits already spent) covers nothing. One retry: a racing request can move any count.
        for _ in 0..2 {
            let used = store.credits_spent(&who.user_id, week_start, now)?;
            let purchased = store.purchased_balance(&who.user_id)?.max(0);
            let month_left = if free_cap > 0 { (free_cap - store.free_units_used(&who.user_id, service.id(), month_start, now)?).max(0) } else { 0 };
            let free_units = if entitled { 0 } else { service.free_units_wanted(pages).min(month_left) };
            let credits = if entitled { 0 } else { service.credits_after_free(pages, free_units) };
            let weekly_left = (lim.weekly_credits - used).max(0);
            let free_left = if service.tiered() && !lim.weekly_pays_tiered { 0 } else { weekly_left };
            let paid = (credits - free_left).max(0);
            if paid > purchased {
                return Ok(Outcome::json(
                    402,
                    json!({
                        "error": { "code": "insufficient_credits", "message": format!("This needs {credits} credits and you have {free_left} free and {purchased} purchased.") },
                        "needed": credits, "left": weekly_left, "purchased": purchased, "free_month_left": month_left, "resets_at": week_start + WEEK_MS,
                    }),
                ));
            }
            let id = match &operation { Some(id)=>id.clone(),None=>store.new_id()? };
            let expires_at = now + service.ttl_ms();
            let s = NewSession {
                id: &id, principal: &who.user_id, service: service.id(), credits, paid, calls_allowed: service.calls(pages), pages, now, expires_at, week_start, allowance: lim.weekly_credits,
                free_units, month_start, free_cap,
            };
            if store.start_session(&s)? {
                return Ok(Outcome::json(
                    200,
                    json!({ "session": id, "credits": credits, "paid": paid, "left": weekly_left - (credits - paid), "purchased": purchased - paid, "calls": service.calls(pages), "expires_at": expires_at, "resets_at": week_start + WEEK_MS,
                            "free_units": free_units, "free_month_left": month_left - free_units, "refund_on_no_fit": service.reports_outcome() }),
                ));
            }
        }
        Ok(Outcome::err(429, "busy", "Another request is using your credits. Try again."))
    })();
    run.unwrap_or_else(|_| {
        tracing::error!("ai: could not start a service session");
        Outcome::not_ready()
    })
}

/// The session a signed-in chat turn runs in: a 32-hex id from the body, with a call taken from its budget.
pub fn take_session(store: &mut AiStore, user: &str, given: Option<&Value>, now: i64) -> Result<String, Outcome> {
    let id = given.and_then(Value::as_str).filter(|s| s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    let Some(id) = id else {
        return Err(Outcome::err(402, "session_required", "Start the service from the app first (credits)."));
    };
    match store.take_call(id, user, now) {
        Ok(true) => Ok(id.to_string()),
        Ok(false) => Err(Outcome::err(402, "session_exhausted", "This AI session has ended or used its calls. Start the service again.")),
        Err(_) => {
            tracing::error!("ai: session store unavailable");
            Err(Outcome::not_ready())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use rusqlite::Connection;
    use std::path::Path;

    const MON: i64 = 1_792_972_800_000; // 2026-10-26, as in worker/test/ai-credits.test.ts
    const T: i64 = MON + 9 * HOUR_MS;

    fn conn() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        db::migrate(&mut c, &Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker/migrations")).unwrap();
        c
    }
    /// The Worker's `world()`: ten free credits a week.
    fn lim() -> Limits {
        Limits { weekly_credits: 10, ..Limits::default() }
    }
    fn u(id: &str) -> Caller {
        Caller { user_id: id.into(), credited: true }
    }
    fn svc(s: &mut AiStore, who: &Caller, body: Value, now: i64) -> Outcome {
        start_service(s, &lim(), &body, who, true, now)
    }
    fn report(s: &mut AiStore, who: &Caller, session: &Value, outcome: &str, now: i64) -> Outcome {
        report_outcome(s, &lim(), &json!({ "session": session, "outcome": outcome }), who, now)
    }
    fn buy(s: &mut AiStore, user: &str, n: i64) {
        assert!(s.ledger(user, n, "purchase", &format!("cs_{user}_{n}"), MON, None).unwrap());
    }

    #[test]
    fn import_is_free_for_twenty_pages_a_month_then_a_credit_a_page_from_purchased() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        let o = svc(&mut s, &w, json!({ "service": "import", "pages": 15 }), T);
        assert_eq!((o.status, &o.body["credits"], &o.body["free_units"], &o.body["free_month_left"]), (200, &json!(0), &json!(15), &json!(5)));
        // 5 free pages left: an 8-page import uses them and 3 credits, which the week does NOT pay
        let o = svc(&mut s, &w, json!({ "service": "import", "pages": 8 }), T);
        assert_eq!((o.status, &o.body["needed"], &o.body["free_month_left"]), (402, &json!(3), &json!(5)), "no purchased credits");
        assert_eq!(s.free_units_used("u1", "import", MON, T).unwrap(), 15, "a refused session uses no free pages");
        buy(&mut s, "u1", 5);
        let o = svc(&mut s, &w, json!({ "service": "import", "pages": 8 }), T);
        assert_eq!([&o.body["credits"], &o.body["paid"], &o.body["free_units"], &o.body["purchased"]], [&json!(3), &json!(3), &json!(5), &json!(2)]);
        let b = balance(&mut s, &lim(), &w, T);
        assert_eq!((&b.body["used"], &b.body["left"]), (&json!(0), &json!(10)), "the weekly allowance is untouched");
        assert_eq!(b.body["free_month"]["import_pages"], json!({ "allowance": 20, "used": 20, "left": 0 }));
        assert_eq!(b.body["free_month"]["resets_at"], json!(1_793_491_200_000i64), "Date.UTC(2026, 10, 1)");
    }

    #[test]
    fn the_free_tier_comes_back_on_the_first_of_the_month() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        assert_eq!(svc(&mut s, &w, json!({ "service": "import", "pages": 20 }), T).body["free_units"], 20);
        for _ in 0..3 {
            assert_eq!(svc(&mut s, &w, json!({ "service": "figure" }), T).body["free_units"], 1);
        }
        assert_eq!(svc(&mut s, &w, json!({ "service": "figure" }), T).status, 402, "a fourth redraw needs 2 purchased credits");
        let nov = 1_793_491_200_000; // 2026-11-01
        assert_eq!(svc(&mut s, &w, json!({ "service": "import", "pages": 20 }), nov).body["free_units"], 20, "a new month");
        assert_eq!(svc(&mut s, &w, json!({ "service": "figure" }), nov).body["credits"], 0);
        assert_eq!(svc(&mut s, &w, json!({ "service": "import", "pages": 1 }), nov - 1).status, 402, "still October one ms before");
    }

    #[test]
    fn redraws_cost_two_and_the_stronger_model_four_from_purchased_never_the_week() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        assert_eq!(svc(&mut s, &w, json!({ "service": "figure_strong" }), T).body["needed"], 4, "the stronger model is never free");
        buy(&mut s, "u1", 10);
        let o = svc(&mut s, &w, json!({ "service": "figure_strong" }), T);
        assert_eq!((&o.body["credits"], &o.body["paid"], &o.body["refund_on_no_fit"]), (&json!(4), &json!(4), &json!(true)));
        for _ in 0..3 {
            svc(&mut s, &w, json!({ "service": "figure" }), T);
        }
        let o = svc(&mut s, &w, json!({ "service": "figure" }), T);
        assert_eq!((&o.body["credits"], &o.body["paid"], &o.body["purchased"]), (&json!(2), &json!(2), &json!(4)));
        assert_eq!(balance(&mut s, &lim(), &w, T).body["left"], 10, "the week pays none of it");
        // the deployment can let the weekly allowance pay after the free tier
        let both = Limits { weekly_pays_tiered: true, ..lim() };
        let o = start_service(&mut s, &both, &json!({ "service": "figure" }), &w, true, T);
        assert_eq!((&o.body["credits"], &o.body["paid"]), (&json!(2), &json!(0)));
    }

    #[test]
    fn a_no_fit_gives_the_redraw_back_once_for_that_session_and_a_fit_keeps_it() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        buy(&mut s, "u1", 8);
        let strong = svc(&mut s, &w, json!({ "service": "figure_strong" }), T).body["session"].clone();
        assert_eq!(s.purchased_balance("u1").unwrap(), 4);
        let r = report(&mut s, &w, &strong, "no_fit", T + 1);
        assert_eq!((&r.body["refunded"], &r.body["credits"], &r.body["purchased"]), (&json!(true), &json!(4), &json!(8)));
        assert_eq!(report(&mut s, &w, &strong, "no_fit", T + 2).status, 409, "at most once");
        assert_eq!(report(&mut s, &w, &strong, "fit", T + 2).status, 409, "and not changed afterwards");
        assert_eq!(s.purchased_balance("u1").unwrap(), 8);
        // a free redraw's no fit returns the free redraw
        let free = svc(&mut s, &w, json!({ "service": "figure" }), T).body["session"].clone();
        assert_eq!(s.free_units_used("u1", "figure", MON, T).unwrap(), 1);
        assert_eq!(report(&mut s, &w, &free, "failed", T + 3).body["refunded"], true);
        assert_eq!(s.free_units_used("u1", "figure", MON, T).unwrap(), 0);
        // a fit is kept
        let fit = svc(&mut s, &w, json!({ "service": "figure_strong" }), T).body["session"].clone();
        let r = report(&mut s, &w, &fit, "fit", T + 4);
        assert_eq!((&r.body["recorded"], &r.body["refunded"]), (&json!(true), &json!(false)));
        assert_eq!(s.purchased_balance("u1").unwrap(), 4);
        // only that session, only its owner, only redraws, only in time, only known outcomes
        let other = svc(&mut s, &u("u2"), json!({ "service": "figure" }), T).body["session"].clone();
        assert_eq!(report(&mut s, &w, &other, "no_fit", T + 5).status, 409, "another account's session");
        let imp = svc(&mut s, &w, json!({ "service": "import", "pages": 1 }), T).body["session"].clone();
        assert_eq!(report(&mut s, &w, &imp, "no_fit", T + 5).status, 409, "an import");
        let late = svc(&mut s, &w, json!({ "service": "figure" }), T).body["session"].clone();
        assert_eq!(report(&mut s, &w, &late, "no_fit", T + OUTCOME_WINDOW_MS + 1).status, 409, "too late");
        assert_eq!(report(&mut s, &w, &late, "maybe", T + 5).status, 400);
        assert_eq!(report(&mut s, &w, &json!("nothex"), "no_fit", T + 5).status, 400);
    }

    #[test]
    fn refunds_are_limited_per_day_and_over_the_limit_the_charge_stands() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        buy(&mut s, "u1", 100);
        let l = Limits { refunds_per_day: 2, ..lim() };
        let mut results = Vec::new();
        for i in 0..3 {
            let id = start_service(&mut s, &l, &json!({ "service": "figure_strong" }), &w, true, T + i).body["session"].clone();
            results.push(report_outcome(&mut s, &l, &json!({ "session": id, "outcome": "no_fit" }), &w, T + 10 + i).body);
        }
        assert_eq!(results.iter().map(|b| b["refunded"].clone()).collect::<Vec<_>>(), [json!(true), json!(true), json!(false)]);
        assert_eq!(results[2]["limited"], true);
        assert_eq!(s.purchased_balance("u1").unwrap(), 100 - 4, "the third no fit was charged");
        let id = start_service(&mut s, &l, &json!({ "service": "figure_strong" }), &w, true, T + DAY_MS).body["session"].clone();
        assert_eq!(report_outcome(&mut s, &l, &json!({ "session": id, "outcome": "no_fit" }), &w, T + DAY_MS + 1).body["refunded"], true, "a new day");
    }
    fn burn_week(s: &mut AiStore, who: &Caller) {
        for _ in 0..5 {
            assert_eq!(svc(s, who, json!({ "service": "handwriting", "pages": 2 }), T).status, 200);
        }
    }

    #[test]
    fn service_creation_is_idempotent_and_bound_to_account_and_inputs() {
        let mut c=conn(); let mut s=AiStore::new(&mut c);
        let body=json!({"service":"import","pages":3,"operation":"0123456789abcdef0123456789abcdef"});
        let first=svc(&mut s,&u("u1"),body.clone(),T);
        let again=svc(&mut s,&u("u1"),body.clone(),T+1);
        assert_eq!(first.status,200); assert_eq!(again.status,200);
        assert_eq!(first.body["session"],again.body["session"]);
        assert_eq!(s.credits_spent("u1",MON,T+1).unwrap(),0, "import is on the monthly free tier, not the week");
        assert_eq!(s.free_units_used("u1","import",MON,T+1).unwrap(),3, "the retried operation used its free pages once");
        let other=svc(&mut s,&u("u2"),body.clone(),T+1);
        assert_ne!(first.body["session"],other.body["session"]);
        let mut changed=body.clone(); changed["pages"]=json!(4);
        assert_eq!(svc(&mut s,&u("u1"),changed,T+1).status,409);
        assert_eq!(svc(&mut s,&u("u1"),body,T+3*HOUR_MS).body["error"]["code"],"operation_expired");
    }

    #[test]
    fn starting_a_service_charges_the_servers_price_and_the_balance_shows_it() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let o = svc(&mut s, &u("u1"), json!({ "service": "handwriting", "pages": 2, "credits": 0 }), T);
        assert_eq!((o.status, &o.body["credits"], &o.body["left"]), (200, &json!(2), &json!(8)), "the client cannot set the price");
        assert_eq!(o.body["session"].as_str().unwrap().len(), 32);
        let b = balance(&mut s, &lim(), &u("u1"), T);
        assert_eq!((&b.body["allowance"], &b.body["used"], &b.body["left"], &b.body["resets_at"]), (&json!(10), &json!(2), &json!(8), &json!(MON + WEEK_MS)));
        assert_eq!(b.body["services"]["import"]["credits"], 1);
        assert_eq!(b.body["services"]["import"]["per_page"], true);
    }

    #[test]
    fn handwriting_is_a_credit_per_page_and_bad_requests_are_refused() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 3 }), T).body["credits"], 3);
        assert_eq!(svc(&mut s, &w, json!({ "service": "import", "pages": 21 }), T).body["error"]["code"], "too_many_pages");
        assert_eq!(svc(&mut s, &w, json!({ "service": "import" }), T).status, 400);
        assert_eq!(svc(&mut s, &w, json!({ "service": "nope", "pages": 1 }), T).status, 400);
        assert_eq!(svc(&mut s, &w, json!({ "service": "constructor", "pages": 1 }), T).status, 400);
    }

    #[test]
    fn credits_run_out_name_what_is_needed_and_come_back_next_monday_per_account() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        burn_week(&mut s, &u("u1"));
        let r = svc(&mut s, &u("u1"), json!({ "service": "handwriting", "pages": 2 }), T);
        assert_eq!((r.status, &r.body["error"]["code"], &r.body["needed"], &r.body["left"]), (402, &json!("insufficient_credits"), &json!(2), &json!(0)));
        assert_eq!(svc(&mut s, &u("u2"), json!({ "service": "handwriting", "pages": 2 }), T).status, 200, "credits are per account");
        assert_eq!(svc(&mut s, &u("u1"), json!({ "service": "handwriting", "pages": 2 }), MON + WEEK_MS).status, 200);
    }

    #[test]
    fn purchased_credits_cover_the_shortfall_and_the_allowance_pays_first() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        burn_week(&mut s, &w);
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T).status, 402);
        assert!(s.ledger("u1", 5, "purchase", "cs_1", MON, None).unwrap());
        let o = svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T);
        assert_eq!([&o.body["credits"], &o.body["paid"], &o.body["left"], &o.body["purchased"]], [&json!(2), &json!(2), &json!(0), &json!(3)]);
        let b = balance(&mut s, &lim(), &w, T);
        assert_eq!((&b.body["left"], &b.body["purchased"]), (&json!(0), &json!(3)));

        let mut c2 = conn();
        let mut s2 = AiStore::new(&mut c2);
        for _ in 0..4 {
            svc(&mut s2, &w, json!({ "service": "handwriting", "pages": 2 }), T); // 8 of 10 used
        }
        s2.ledger("u1", 5, "purchase", "cs_1", MON, None).unwrap();
        let o = svc(&mut s2, &w, json!({ "service": "handwriting", "pages": 3 }), T); // 2 free + 1 paid
        assert_eq!([&o.body["credits"], &o.body["paid"], &o.body["left"], &o.body["purchased"]], [&json!(3), &json!(1), &json!(0), &json!(4)]);
    }

    #[test]
    fn an_insufficient_balance_names_both_buckets_and_charges_nothing() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        burn_week(&mut s, &w);
        s.ledger("u1", 1, "purchase", "cs_1", MON, None).unwrap();
        let r = svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T);
        assert_eq!((r.status, &r.body["needed"], &r.body["left"], &r.body["purchased"]), (402, &json!(2), &json!(0), &json!(1)));
        assert_eq!(s.purchased_balance("u1").unwrap(), 1);
    }

    #[test]
    fn an_overdrawn_balance_blocks_purchased_spending_but_not_the_free_week() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        burn_week(&mut s, &w);
        s.ledger("u1", 4, "purchase", "cs_1", MON, None).unwrap();
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T).status, 200); // 2 spent, 2 left
        assert!(s.ledger("u1", -4, "reversal", "re_1", MON, None).unwrap());
        assert_eq!(s.purchased_balance("u1").unwrap(), -2);
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T).status, 402);
        assert_eq!(balance(&mut s, &lim(), &w, T).body["purchased"], -2);
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), MON + WEEK_MS).status, 200, "the new week's free credits still work");
    }

    #[test]
    fn an_unused_session_gives_the_purchased_part_back_once() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        burn_week(&mut s, &w);
        s.ledger("u1", 2, "purchase", "cs_1", MON, None).unwrap();
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T).status, 200);
        assert_eq!(s.purchased_balance("u1").unwrap(), 0, "spent while open");
        let later = T + Service::Handwriting.ttl_ms() + 1;
        assert_eq!(balance(&mut s, &lim(), &w, later).body["purchased"], 2);
        assert_eq!(balance(&mut s, &lim(), &w, later).body["purchased"], 2, "a second look does not refund twice");
    }

    #[test]
    fn the_relay_key_and_an_anonymous_client_are_not_on_credits() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let relay = Caller { user_id: "relay".into(), credited: false };
        let o = start_service(&mut s, &lim(), &json!({ "service": "handwriting", "pages": 2 }), &relay, true, T);
        assert_eq!(o.body, json!({ "session": null, "credits": 0, "unlimited": true }));
        assert_eq!(balance(&mut s, &lim(), &relay, T).body["unlimited"], true);
        let o = start_service(&mut s, &lim(), &json!({ "service": "handwriting", "pages": 2 }), &u("u1"), false, T);
        assert_eq!(o.body["unlimited"], true, "credits switched off");
    }

    #[test]
    fn a_signed_in_chat_needs_a_session_of_its_own_with_calls_left() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let code = |r: Result<String, Outcome>| r.unwrap_err().body["error"]["code"].as_str().unwrap().to_string();
        assert_eq!(code(take_session(&mut s, "u1", None, T)), "session_required");
        assert_eq!(code(take_session(&mut s, "u1", Some(&json!("not-hex")), T)), "session_required");
        assert_eq!(code(take_session(&mut s, "u1", Some(&json!("0".repeat(32))), T)), "session_exhausted");
        let id = svc(&mut s, &u("u1"), json!({ "service": "figure" }), T).body["session"].as_str().unwrap().to_string();
        assert_eq!(code(take_session(&mut s, "u2", Some(&json!(id)), T)), "session_exhausted", "a session belongs to its account");
        for _ in 0..40 {
            assert_eq!(take_session(&mut s, "u1", Some(&json!(id)), T).unwrap(), id);
        }
        assert_eq!(code(take_session(&mut s, "u1", Some(&json!(id)), T)), "session_exhausted", "the 40-call budget is used up");
        let id2 = svc(&mut s, &u("u1"), json!({ "service": "figure" }), T).body["session"].as_str().unwrap().to_string();
        assert_eq!(code(take_session(&mut s, "u1", Some(&json!(id2)), T + Service::Figure.ttl_ms())), "session_exhausted", "expired");
    }

    #[test]
    fn the_daily_dollar_cap_and_the_hourly_turn_cap_with_fail_closed() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let l = Limits { daily_usd: 0.5, chat_per_hour: 2, ..lim() };
        assert_eq!(check_quota(&mut s, &l, "u1", false, T), None);
        for _ in 0..2 {
            s.record("u1", &super::super::store::Usage { kind: "chat", in_tokens: 1.0, out_tokens: 1.0, cost_usd: 0.1, session: None }, T - 1).unwrap();
        }
        let o = check_quota(&mut s, &l, "u1", false, T).unwrap();
        assert_eq!((o.status, &o.body["error"]["code"], o.headers.clone()), (429, &json!("rate_limited"), vec![("Retry-After", "600".to_string())]));
        assert_eq!(check_quota(&mut s, &l, "u1", true, T), None, "a session has its own budget");
        assert_eq!(check_quota(&mut s, &l, "u2", false, T), None, "another principal is not affected");
        assert_eq!(check_quota(&mut s, &l, "u1", false, T + HOUR_MS + 1), None, "an hour later the window has moved");
        s.record("u2", &super::super::store::Usage { kind: "chat", in_tokens: 1.0, out_tokens: 1.0, cost_usd: 0.4, session: None }, T - 1).unwrap();
        let o = check_quota(&mut s, &l, "u3", false, T).unwrap();
        assert_eq!((o.status, &o.body["error"]["code"]), (429, &json!("quota_exhausted")));
        assert_eq!(o.headers, vec![("Retry-After", (utc_day_start(T) + DAY_MS - T).div_euclid(1000).to_string())]);
        // Fail closed: with the usage table gone the quota cannot be read, and the answer is 503, not "go ahead".
        s_drop_usage(&mut s);
        let o = check_quota(&mut s, &l, "u1", false, T).unwrap();
        assert_eq!((o.status, &o.body["error"]["code"]), (503, &json!("quota_unavailable")));
    }

    fn s_drop_usage(s: &mut AiStore) {
        s.exec_for_test("DROP TABLE ai_usage");
    }

    #[test]
    fn callers_the_origin_rule_the_relay_key_and_the_keyless_native_app() {
        let allowed = vec!["https://app.example.org".to_string()];
        let key = "k".repeat(32);
        let who = |signed_in, bearer, origin, relay_key| {
            resolve_caller(&CallerInput { signed_in, bearer, origin, allowed_origins: &allowed, relay_key })
        };
        let code = |r: Result<Caller, Outcome>| r.unwrap_err().body["error"]["code"].as_str().unwrap().to_string();
        assert_eq!(who(Some("u1"), None, None, Some(&key)).unwrap(), Caller { user_id: "u1".into(), credited: true });
        assert_eq!(who(None, Some(&key), None, Some(&key)).unwrap(), Caller { user_id: "relay".into(), credited: false });
        assert_eq!(code(who(None, Some(&key[1..]), None, Some(&key))), "unauthenticated");
        assert_eq!(code(who(None, None, None, Some(&key))), "unauthenticated", "a configured key is required");
        assert_eq!(who(None, None, None, None).unwrap(), Caller { user_id: "native".into(), credited: false });
        assert_eq!(code(who(None, None, Some("https://app.example.org"), None)), "unauthenticated", "a browser needs a session or a key");
        assert_eq!(code(who(Some("u1"), None, Some("https://evil.example"), None)), "origin_not_allowed");
        assert_eq!(who(Some("u1"), None, Some("https://app.example.org"), None).unwrap().user_id, "u1");
    }

    #[test]
    fn bearer_tokens_and_secret_comparison() {
        assert_eq!(bearer_token(Some("Bearer abc")), Some("abc"));
        assert_eq!(bearer_token(Some("bearer   abc")), Some("abc"));
        for bad in [None, Some(""), Some("Bearer"), Some("Bearer "), Some("Bearer a b"), Some("Basic abc"), Some("Bearerabc")] {
            assert_eq!(bearer_token(bad), None, "{bad:?}");
        }
        assert!(same_secret("abc", "abc") && !same_secret("abc", "abd") && !same_secret("abc", "ab"));
    }
}
