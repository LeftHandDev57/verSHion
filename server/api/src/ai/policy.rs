//! Who may call the relay and what it costs them (port of `principal`, `checkQuota`, `balance`,
//! `startService` and the session gate in worker/src/ai/index.ts). No HTTP here: every function returns an
//! `Outcome` (status, body, headers) that the route layer turns into a response, so the rules are tested alone.
use super::credits::{DAY_MS, FreeKind, HOUR_MS, Plan, Service, default_plans, describe_services, utc_day_start, utc_month_start, utc_next_month_start};
use super::request::error_body;
use super::store::{AiStore, ENTITLE_CHARGED_UNDECIDED, ENTITLE_NONE, ENTITLE_UNPAID_UNDECIDED, NewSession, Reported, Turn, TurnRefused, TurnTaken};
use serde_json::{Value, json};

pub struct Limits {
    pub max_image_bytes: usize,
    pub max_out_tokens: i64,
    /// Chat turns per principal per hour (callers without a credit session).
    pub chat_per_hour: i64,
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
    /// First-month credits a new account gets (owner, 2026-12-06: 40), for `trial_days` from its creation.
    pub trial_credits: i64,
    pub trial_days: i64,
    /// The paid monthly plans the balance offers (the same list billing sells).
    pub plans: Vec<Plan>,
    /// An import session's model calls per page, sized to a crop-only page (`import_budget`).
    pub import_calls_per_page: i64,
    /// Calls an import session gets beyond its pages (a retry for a short import).
    pub import_calls_extra: i64,
    /// An import session's tokens (in + out) per page, sized to a crop-only page.
    pub import_tokens_per_page: i64,
    /// What one stronger-model redraw session may cost in US dollars, as billed (owner, 2026-12-09). Sized to
    /// the 6 credits it is charged (20 to 24 cents), with the average session at 10 to 12 cents.
    pub figure_strong_usd: f64,
}

/// The defaults (2026-12-07), from the measured Haiku crop-only import runs. A page averages about 4 calls and
/// 59-62k tokens, but a single convert or scope call reaches about 21k, and a one-page worksheet with many figures
/// can need 5-6 calls of 15-21k, about 120k: 8 calls and 150k tokens a page let that page finish, with 2 calls
/// more per session for one retry. Still safe: a full figure redraw costs about 600k-1M tokens a page, so it runs
/// out, and 150k Haiku tokens at list price is about 1.5-2 cents, under the 4 cents a page is charged.
pub const IMPORT_CALLS_PER_PAGE: i64 = 8;
pub const IMPORT_CALLS_EXTRA: i64 = 2;
pub const IMPORT_TOKENS_PER_PAGE: i64 = 150_000;
/// The dollar cap on one stronger-model redraw session. Measured Sonnet redraws averaged 10 to 12 cents but
/// reached 42.5 cents; 25 cents keeps the usual session whole and cuts the tail, over the 20 to 24 cents a
/// session is charged (a session may overshoot by its last call).
pub const FIGURE_STRONG_USD: f64 = 0.25;

impl Limits {
    /// (model calls, tokens) an import session of `pages` pages may use.
    pub fn import_budget(&self, pages: i64) -> (i64, i64) {
        let pages = pages.max(1);
        (pages * self.import_calls_per_page + self.import_calls_extra, pages * self.import_tokens_per_page)
    }

    /// The calls and the token budget (None: none) a session of `service` gets.
    pub fn session_budget(&self, service: Service, pages: i64) -> (i64, Option<i64>) {
        match service {
            Service::Import => {
                let (calls, tokens) = self.import_budget(pages);
                (calls, Some(tokens))
            }
            other => (other.calls(pages), None),
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_image_bytes: 4 * 1024 * 1024, max_out_tokens: 8192, chat_per_hour: 120, import_per_day: 20, daily_usd: 5.0, max_pages: 20,
            free_import_pages_month: 20, free_redraws_month: 3, refunds_per_day: 5, trial_credits: 40, trial_days: 30, plans: default_plans(),
            import_calls_per_page: IMPORT_CALLS_PER_PAGE, import_calls_extra: IMPORT_CALLS_EXTRA, import_tokens_per_page: IMPORT_TOKENS_PER_PAGE,
            figure_strong_usd: FIGURE_STRONG_USD,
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

/// A teacher whose "Request this figure" shipped (an admin marked it fixed) redraws that figure free, at most
/// `FREE_REDRAWS_PER_REQUEST` times (owner, 2026-12-07). Nothing the client says decides it: the figure session is
/// charged as usual when it opens (or, with no credits left but a live entitlement, opened unpaid on the promise),
/// and each chat turn's pictures are fingerprinted by the server (`fingerprint`) and checked in the same step as
/// the call is taken (`AiStore::take_turn`): the first turn decides, a free session must keep showing the crop.
const NOT_SHIPPED: &str = "This picture is not one of your shipped figure requests, so its redraw needs credits.";
const REDRAW_BUDGET_USED: &str = "This stronger redraw has used its AI budget without a fit. A redraw that does not fit is not charged.";
const IMPORT_BUDGET_USED: &str ="This import's AI budget for these pages is used up. Convert any pages left in a new import.";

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

/// `GET /ai/credits`: every bucket the account may spend, in spending order, and the price lists.
pub fn balance(store: &mut AiStore, lim: &Limits, who: &Caller, now: i64) -> Outcome {
    if !who.credited {
        return Outcome::json(200, json!({ "unlimited": true, "services": describe_services() }));
    }
    let read = (|| -> rusqlite::Result<Outcome> {
        store.refund_expired(&who.user_id, now)?;
        store.ensure_trial(&who.user_id, lim.trial_credits, lim.trial_days)?;
        let b = buckets(store, &who.user_id, now)?;
        let sub = store.subscription(&who.user_id)?;
        let free_month = free_month(store, lim, &who.user_id, now)?;
        let plan = match (&b.plan, &sub) {
            (None, None) => Value::Null,
            (g, s) => json!({
                "id": g.as_ref().and_then(|g| g.plan.clone()).or_else(|| s.as_ref().and_then(|s| s.plan.clone())),
                "credits": g.as_ref().map(|g| g.credits).unwrap_or(0),
                "left": g.as_ref().map(|g| g.left).unwrap_or(0),
                "period_end": g.as_ref().map(|g| g.expires_at).or_else(|| s.as_ref().and_then(|s| s.period_end)),
                "status": s.as_ref().and_then(|s| s.status.clone()),
                "cancel_at_period_end": s.as_ref().is_some_and(|s| s.cancel_at_period_end),
                "payment_failed": s.as_ref().is_some_and(|s| s.payment_failed_at.is_some() && s.status.as_deref() != Some("active")),
            }),
        };
        let plans: Vec<Value> = lim.plans.iter().map(|p| json!({ "id": p.id, "usd": p.usd, "credits": p.credits })).collect();
        Ok(Outcome::json(
            200,
            json!({
                "free_month": free_month,
                "trial": b.trial.as_ref().map(|g| json!({ "credits": g.credits, "left": g.left, "expires_at": g.expires_at })),
                "plan": plan,
                "packs": b.packs,
                "purchased": b.packs,
                "total": b.total(),
                // the retired weekly allowance, as older apps read it
                "allowance": 0, "used": 0, "left": 0, "resets_at": utc_next_month_start(now),
                "plans": plans,
                "services": describe_services(),
            }),
        ))
    })();
    read.unwrap_or_else(|_| {
        tracing::error!("ai: credits unavailable");
        Outcome::not_ready()
    })
}

/// The buckets that pay for credits, in spending order (the monthly free tier is per service and
/// comes before all of them).
struct Buckets {
    trial: Option<super::store::Grant>,
    plan: Option<super::store::Grant>,
    /// The purchased packs' balance (negative after a refund took back spent credits).
    packs: i64,
}

impl Buckets {
    fn trial_left(&self) -> i64 {
        self.trial.as_ref().map(|g| g.left).unwrap_or(0)
    }
    fn plan_left(&self) -> i64 {
        self.plan.as_ref().map(|g| g.left).unwrap_or(0)
    }
    fn total(&self) -> i64 {
        self.trial_left() + self.plan_left() + self.packs.max(0)
    }
}

fn buckets(store: &mut AiStore, user: &str, now: i64) -> rusqlite::Result<Buckets> {
    Ok(Buckets { trial: store.trial(user, now)?, plan: store.active_plan(user, now)?, packs: store.purchased_balance(user)? })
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
            Reported::Free => Outcome::json(200, json!({ "recorded": true, "refunded": false, "free": true, "credits": 0 })),
            Reported::Refunded { credits, trial, plan, paid, free_units } => Outcome::json(
                200,
                json!({ "recorded": true, "refunded": true, "credits": credits, "trial": trial, "plan": plan, "paid": paid, "free_units": free_units, "purchased": store.purchased_balance(&who.user_id)? }),
            ),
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
    let month_start = utc_month_start(now);
    let (calls, tokens) = lim.session_budget(service, pages);
    let free_cap = service.free_kind().map(|k| lim.free_month(k)).unwrap_or(0);
    // A shipped figure request (an admin marked it fixed in the issues panel) may make this redraw free: decided by
    // the server from the picture at the first chat turn (`check_free_redraw`), never from the request body.
    let promised = service == Service::Figure && store.live_entitlement(&who.user_id).unwrap_or(false);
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
                let b=buckets(store,&who.user_id,now)?;
                existing["left"]=json!(b.total());
                existing["purchased"]=json!(b.packs);
                return Ok(Outcome::json(200,existing));
            }
        }
        if store.cost_since(utc_day_start(now))? >= lim.daily_usd {
            return Ok(Outcome::err(429, "quota_exhausted", "The AI allowance for today is used up.").with("Retry-After", until_midnight(now)));
        }
        store.refund_expired(&who.user_id, now)?;
        store.ensure_trial(&who.user_id, lim.trial_credits, lim.trial_days)?;
        // Spending order (owner, 2026-12-06): the monthly free tier (import pages, a redraw), then the
        // first-month credits, then the plan period, then the packs. A negative pack balance (a refund
        // took back credits already spent) covers nothing. One retry: a racing request can move any count.
        for _ in 0..2 {
            let b = buckets(store, &who.user_id, now)?;
            let purchased = b.packs.max(0);
            let month_left = if free_cap > 0 { (free_cap - store.free_units_used(&who.user_id, service.id(), month_start, now)?).max(0) } else { 0 };
            let free_units = service.free_units_wanted(pages).min(month_left);
            let credits = service.credits_after_free(pages, free_units);
            let trial = credits.min(b.trial_left());
            let plan = (credits - trial).min(b.plan_left());
            let paid = credits - trial - plan;
            // no credits for it, but a shipped figure request with free redraws left: open it unpaid on that promise
            // (its picture must be the shipped crop, or the first chat turn ends it)
            if paid > purchased && promised {
                let id = match &operation { Some(id) => id.clone(), None => store.new_id()? };
                let expires_at = now + service.ttl_ms();
                let s = NewSession {
                    id: &id, principal: &who.user_id, service: service.id(), credits: 0, paid: 0, trial: 0, plan: 0, plan_grant: None, calls_allowed: calls, tokens_allowed: tokens, pages, now, expires_at,
                    free_units: 0, month_start, free_cap, entitle_state: ENTITLE_UNPAID_UNDECIDED,
                };
                if store.start_session(&s)? {
                    return Ok(Outcome::json(
                        200,
                        json!({ "session": id, "credits": 0, "paid": 0, "trial": 0, "plan": 0, "left": b.total(), "purchased": purchased, "calls": calls, "tokens": tokens, "expires_at": expires_at,
                                "free_units": 0, "free_month_left": month_left, "refund_on_no_fit": service.reports_outcome(), "free_redraw_pending": true }),
                    ));
                }
            }
            if paid > purchased {
                let (t, p) = (b.trial_left(), b.plan_left());
                return Ok(Outcome::json(
                    402,
                    json!({
                        "error": { "code": "insufficient_credits", "message": format!("{} This needs {credits} credits; you have {t} first-month, {p} plan and {purchased} pack credits left.", vershion_ai_core::OUT_OF_CREDITS) },
                        "needed": credits, "missing": paid - purchased, "free_month_left": month_left, "trial_left": t, "plan_left": p, "packs": purchased,
                        "left": b.total(), "purchased": purchased,
                    }),
                ));
            }
            let id = match &operation { Some(id)=>id.clone(),None=>store.new_id()? };
            let expires_at = now + service.ttl_ms();
            let grant = b.plan.as_ref().filter(|_| plan > 0).map(|g| g.id.clone());
            let s = NewSession {
                id: &id, principal: &who.user_id, service: service.id(), credits, paid, trial, plan, plan_grant: grant.as_deref(), calls_allowed: calls, tokens_allowed: tokens, pages, now, expires_at,
                free_units, month_start, free_cap, entitle_state: if promised { ENTITLE_CHARGED_UNDECIDED } else { ENTITLE_NONE },
            };
            if store.start_session(&s)? {
                return Ok(Outcome::json(
                    200,
                    json!({ "session": id, "credits": credits, "paid": paid, "trial": trial, "plan": plan, "left": b.total() - credits, "purchased": purchased - paid, "calls": calls, "tokens": tokens, "expires_at": expires_at,
                            "free_units": free_units, "free_month_left": month_left - free_units, "refund_on_no_fit": service.reports_outcome(), "free_redraw_pending": false }),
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

/// The session a signed-in chat turn runs in: a 32-hex id from the body, with a call taken from its budget
/// (a turn with no picture and nothing to reserve; see [`take_turn`]).
pub fn take_session(store: &mut AiStore, user: &str, given: Option<&Value>, now: i64) -> Result<String, Outcome> {
    take_turn(store, user, given, &Turn::default(), now).map(|(id, _)| id)
}

/// One chat turn: the session's call, its import token reservation and its free-redraw check, in one step.
pub fn take_turn(store: &mut AiStore, user: &str, given: Option<&Value>, turn: &Turn, now: i64) -> Result<(String, TurnTaken), Outcome> {
    let id = given.and_then(Value::as_str).filter(|s| s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    let Some(id) = id else {
        return Err(Outcome::err(402, "session_required", "Start the service from the app first (credits)."));
    };
    match store.take_turn(id, user, turn, now) {
        Ok(Ok(taken)) => Ok((id.to_string(), taken)),
        Ok(Err(TurnRefused::ImportBudget)) => Err(Outcome::err(402, "import_budget_used", IMPORT_BUDGET_USED)),
        Ok(Err(TurnRefused::RedrawBudget)) => Err(Outcome::err(402, "redraw_budget_used", REDRAW_BUDGET_USED)),
        Ok(Err(TurnRefused::NotShipped)) => Err(Outcome::err(402, "insufficient_credits", &format!("{} {NOT_SHIPPED}", vershion_ai_core::OUT_OF_CREDITS))),
        Ok(Err(TurnRefused::Exhausted)) => Err(Outcome::err(402, "session_exhausted", "This AI session has ended or used its calls. Start the service again.")),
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
    fn lim() -> Limits {
        Limits::default()
    }
    /// A teacher whose account was made at `at`: 40 first-month credits until 30 days later.
    fn teacher(s: &mut AiStore, id: &str, at: i64) -> Caller {
        s.exec_for_test(&format!("INSERT INTO users (id, trust, created_at) VALUES ('{id}', 'teacher', {at})"));
        u(id)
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
        assert_eq!((&b.body["total"], &b.body["packs"], &b.body["trial"]), (&json!(2), &json!(2), &Value::Null), "no weekly allowance, no first month without an account row");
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
    fn redraws_cost_two_and_the_stronger_model_six_from_the_buckets() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        assert_eq!(svc(&mut s, &w, json!({ "service": "figure_strong" }), T).body["needed"], 6, "the stronger model is never free");
        buy(&mut s, "u1", 10);
        let o = svc(&mut s, &w, json!({ "service": "figure_strong" }), T);
        assert_eq!((&o.body["credits"], &o.body["paid"], &o.body["refund_on_no_fit"]), (&json!(6), &json!(6), &json!(true)));
        for _ in 0..3 {
            svc(&mut s, &w, json!({ "service": "figure" }), T);
        }
        let o = svc(&mut s, &w, json!({ "service": "figure" }), T);
        assert_eq!((&o.body["credits"], &o.body["paid"], &o.body["purchased"]), (&json!(2), &json!(2), &json!(2)));
        assert_eq!(balance(&mut s, &lim(), &w, T).body["packs"], 2);
    }

    /// Owner, 2026-12-09: a stronger-model redraw is charged 6 credits (20 to 24 cents) and its session stops
    /// once the upstream has billed its dollar cap, so a long retry loop cannot cost 40 cents against that.
    /// A plain redraw, or a turn that names no cap, is not stopped by it.
    #[test]
    fn a_stronger_redraw_stops_at_its_dollar_cap() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "u1", T);
        let capped = |s: &mut AiStore, id: &Value, at: i64| take_turn(s, "u1", Some(id), &Turn { input_tokens: 1_000, max_tokens: 1_000, cost_cap_usd: Some(0.25), ..Default::default() }, at);
        let bill = |s: &mut AiStore, id: &Value, usd: f64, at: i64| {
            s.record("u1", &super::super::store::Usage { kind: "chat", in_tokens: 1.0, out_tokens: 1.0, cost_usd: usd, session: id.as_str() }, at).unwrap();
        };
        let strong = svc(&mut s, &w, json!({ "service": "figure_strong" }), T).body["session"].clone();
        assert!(capped(&mut s, &strong, T + 1).is_ok());
        bill(&mut s, &strong, 0.12, T + 2);
        assert!(capped(&mut s, &strong, T + 3).is_ok(), "an average session (about 12 cents) is not touched");
        bill(&mut s, &strong, 0.14, T + 4);
        let refused = capped(&mut s, &strong, T + 5).unwrap_err();
        assert_eq!((refused.status, refused.body["error"]["code"].as_str()), (402, Some("redraw_budget_used")));
        // the same spend on a plain redraw, or with no cap named, does not stop a session
        let plain = svc(&mut s, &w, json!({ "service": "figure" }), T).body["session"].clone();
        bill(&mut s, &plain, 0.90, T + 6);
        assert!(capped(&mut s, &plain, T + 7).is_ok());
        let open = |s: &mut AiStore, id: &Value, cap: Option<f64>| take_turn(s, "u1", Some(id), &Turn { input_tokens: 1_000, max_tokens: 1_000, cost_cap_usd: cap, ..Default::default() }, T + 8);
        assert!(open(&mut s, &strong, None).is_ok() && open(&mut s, &strong, Some(0.0)).is_ok(), "no cap, no stop");
        // the limit is configurable and defaults to 25 cents
        assert_eq!(Limits::default().figure_strong_usd, 0.25);
    }

    /// Review finding 8: a refunded redraw paid partly from the first-month credits and partly from packs says the
    /// whole charge came back, and each part.
    #[test]
    fn a_refund_reports_every_part_of_the_charge() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "u1", MON);
        // spend the first-month credits down to 2, then a 6-credit stronger redraw takes 2 of them and 4 pack credits
        buy(&mut s, "u1", 4);
        s.exec_for_test(&format!("INSERT INTO ai_sessions (id, principal, service, credits, paid_credits, calls_allowed, created_at, expires_at, trial_credits, calls_ok) VALUES ('{}', 'u1', 'import', 38, 0, 1, {T}, {}, 38, 1)", "a".repeat(32), T + HOUR_MS));
        let o = svc(&mut s, &w, json!({ "service": "figure_strong" }), T);
        assert_eq!((&o.body["trial"], &o.body["paid"]), (&json!(2), &json!(4)), "{}", o.body);
        let r = report(&mut s, &w, &o.body["session"], "no_fit", T + 1);
        assert_eq!((&r.body["credits"], &r.body["trial"], &r.body["plan"], &r.body["paid"]), (&json!(6), &json!(2), &json!(0), &json!(4)), "{}", r.body);
        assert_eq!(s.trial("u1", T + 2).unwrap().unwrap().left, 2, "the first-month part is back too");
        assert_eq!(s.purchased_balance("u1").unwrap(), 4);
    }

    fn turn_of(pictures: &[&image::RgbImage]) -> Turn {
        use crate::ai::fingerprint::{fingerprint, tests::png};
        // as the app sends a crop: enlarged x3 with nearest-neighbour sampling, re-encoded
        let big = |img: &image::RgbImage| png(&image::imageops::resize(img, img.width() * 3, img.height() * 3, image::imageops::FilterType::Nearest));
        Turn { fingerprints: pictures.iter().map(|p| fingerprint(&big(p)).unwrap_or_else(|| "none".into())).collect(), input_tokens: 2000, max_tokens: 1000, ..Default::default() }
    }

    fn shipped_world(c: &mut Connection) -> AiStore<'_> {
        use crate::ai::fingerprint::{fingerprint, tests::{crop, png}};
        let mut s = AiStore::new(c);
        teacher(&mut s, "u1", MON - 60 * DAY_MS); // no first-month credits left
        s.exec_for_test(&format!("INSERT INTO figure_entitlements (principal, report, crop_fingerprint, granted_at) VALUES ('u1', 7, '{}', {T})", fingerprint(&png(&crop(0))).unwrap()));
        // the month's free redraws used, so a redraw costs 2
        for _ in 0..lim().free_month(FreeKind::Redraws) {
            assert_eq!(svc(&mut s, &u("u1"), json!({ "service": "figure" }), T).body["free_units"], 1);
        }
        s
    }

    fn turn(s: &mut AiStore, id: &Value, t: &Turn, at: i64) -> Result<(String, TurnTaken), Outcome> {
        take_turn(s, "u1", Some(id), t, at)
    }

    /// Review 1 finding 2 and review 2 findings 1, 2 and 8. A shipped figure request gives at most 3 free redraws,
    /// matched by the server's fingerprints of the turn's pictures, decided by the FIRST turn: every picture of it
    /// must be the shipped crop. A free session must show the crop on every later turn; a charged one whose first
    /// turn does not match stays charged for good; an unpaid one refuses every turn after a mismatch.
    #[test]
    fn a_shipped_request_gives_three_free_redraws_decided_by_the_first_turns_pictures() {
        use crate::ai::fingerprint::tests::crop;
        let (shipped, other, render) = (crop(0), crop(1), crop(1));
        let mut c = conn();
        let mut s = shipped_world(&mut c);
        let w = u("u1");

        // no credits: opened unpaid on the promise; a first turn showing only the shipped crop makes it free
        let o = svc(&mut s, &w, json!({ "service": "figure", "question": "anything", "crop_sha256": "0".repeat(64) }), T + 1);
        assert_eq!((o.status, &o.body["free_redraw_pending"], &o.body["credits"]), (200, &json!(true), &json!(0)), "{}", o.body);
        let id = o.body["session"].clone();
        assert!(turn(&mut s, &id, &turn_of(&[&shipped]), T + 2).is_ok());
        assert_eq!(s.entitlement_uses("u1", 7).unwrap(), Some(1));
        // later turns: the crop again beside the agent's own render passes; a turn without the crop is refused
        assert!(turn(&mut s, &id, &turn_of(&[&shipped, &render]), T + 3).is_ok());
        let refused = turn(&mut s, &id, &turn_of(&[&render]), T + 4).unwrap_err();
        assert!(refused.body["error"]["message"].as_str().unwrap().starts_with(vershion_ai_core::OUT_OF_CREDITS));
        assert!(turn(&mut s, &id, &Turn::default(), T + 4).is_err(), "nor a turn with no picture");
        // a free redraw's outcome records without a refund or a refund slot (review 2, finding 8)
        let r = report(&mut s, &w, &id, "no_fit", T + 5);
        assert_eq!((&r.body["free"], &r.body["refunded"]), (&json!(true), &json!(false)));
        assert_eq!(s.refunds_since("u1", MON).unwrap(), 0);
        assert_eq!(s.entitlement_uses("u1", 7).unwrap(), Some(1));

        // unpaid, and the first turn bundles the crop with another picture: refused, and every later turn too
        let o = svc(&mut s, &w, json!({ "service": "figure" }), T + 6);
        let id = o.body["session"].clone();
        assert_eq!(turn(&mut s, &id, &turn_of(&[&shipped, &other]), T + 7).unwrap_err().status, 402, "every picture must match");
        assert!(turn(&mut s, &id, &turn_of(&[&shipped]), T + 8).is_err(), "refused for good");
        assert_eq!(s.entitlement_uses("u1", 7).unwrap(), Some(1), "a refused session uses nothing");

        // with credits: a first turn without a picture makes it charged for good; a later match refunds nothing
        buy(&mut s, "u1", 10);
        let o = svc(&mut s, &w, json!({ "service": "figure" }), T + 9);
        assert_eq!((&o.body["paid"], &o.body["free_redraw_pending"]), (&json!(2), &json!(false)));
        assert!(turn(&mut s, &o.body["session"], &Turn::default(), T + 10).is_ok());
        assert!(turn(&mut s, &o.body["session"], &turn_of(&[&shipped]), T + 11).is_ok());
        assert_eq!(s.purchased_balance("u1").unwrap(), 8, "charged for good");
        // a charged session whose first turn is the shipped crop: given back, outside the refund limit
        let o = svc(&mut s, &w, json!({ "service": "figure" }), T + 12);
        assert!(turn(&mut s, &o.body["session"], &turn_of(&[&shipped]), T + 13).is_ok());
        assert_eq!(s.purchased_balance("u1").unwrap(), 8, "the second charge came back");
        assert_eq!(s.refunds_since("u1", MON).unwrap(), 0);
        // the third and last free redraw, then the shipped crop is charged normally
        let o = svc(&mut s, &w, json!({ "service": "figure" }), T + 14);
        assert!(turn(&mut s, &o.body["session"], &turn_of(&[&shipped]), T + 15).is_ok());
        assert_eq!((s.entitlement_uses("u1", 7).unwrap(), s.purchased_balance("u1").unwrap()), (Some(3), 8));
        let o = svc(&mut s, &w, json!({ "service": "figure" }), T + 16);
        assert!(turn(&mut s, &o.body["session"], &turn_of(&[&shipped]), T + 17).is_ok());
        assert_eq!((s.entitlement_uses("u1", 7).unwrap(), s.purchased_balance("u1").unwrap()), (Some(3), 6), "after 3 uses, charged");
        assert!(!s.live_entitlement("u1").unwrap());
    }

    /// Review 2, finding 1: parallel turns of an unpaid session cannot slip a model call past the picture check.
    /// Many turns race on one session from their own connections; only a turn whose pictures were verified passes.
    #[test]
    fn parallel_turns_of_an_unpaid_session_never_pass_unverified() {
        use crate::ai::fingerprint::tests::crop;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let mut c = db::open(&path).unwrap();
        db::migrate(&mut c, &Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker/migrations")).unwrap();
        let mut s = shipped_world(&mut c);
        for round in 0..6 {
            let o = svc(&mut s, &u("u1"), json!({ "service": "figure" }), T + round);
            assert_eq!(o.body["free_redraw_pending"], true, "{}", o.body);
            let id = o.body["session"].as_str().unwrap().to_string();
            let (good, bad) = (turn_of(&[&crop(0)]), turn_of(&[&crop(1)]));
            let handles: Vec<_> = (0..8)
                .map(|i| {
                    let (path, id) = (path.clone(), id.clone());
                    let t = if i == 3 { good.clone() } else { bad.clone() };
                    std::thread::spawn(move || {
                        let mut c = db::open(&path).unwrap();
                        let mut s = AiStore::new(&mut c);
                        (i == 3, take_turn(&mut s, "u1", Some(&json!(id)), &t, T + round + 1).is_ok())
                    })
                })
                .collect();
            for (verified, passed) in handles.into_iter().map(|h| h.join().unwrap()) {
                assert!(!passed || verified, "an unverified turn of an unpaid session called the model");
            }
            // whichever turn went first decided: after it, an unverified turn is refused whatever the state
            assert!(take_turn(&mut s, "u1", Some(&json!(id)), &turn_of(&[&crop(1)]), T + round + 2).is_err());
        }
    }

    /// Review 2, finding 10: replaying an idempotent service start answers what the start answered.
    #[test]
    fn a_replayed_start_answers_the_same_tokens_and_promise() {
        let mut c = conn();
        let mut s = shipped_world(&mut c);
        let w = u("u1");
        let op = "ab".repeat(16);
        let first = svc(&mut s, &w, json!({ "service": "figure", "operation": op }), T + 1);
        let again = svc(&mut s, &w, json!({ "service": "figure", "operation": op }), T + 2);
        for k in ["session", "credits", "paid", "trial", "plan", "calls", "tokens", "free_redraw_pending", "expires_at", "free_units"] {
            assert_eq!(first.body[k], again.body[k], "{k}: {} / {}", first.body, again.body);
        }
        assert_eq!(again.body["free_redraw_pending"], true);
        let imp = svc(&mut s, &w, json!({ "service": "import", "pages": 2, "operation": "cd".repeat(16) }), T + 1);
        let imp2 = svc(&mut s, &w, json!({ "service": "import", "pages": 2, "operation": "cd".repeat(16) }), T + 2);
        assert_eq!((&imp.body["tokens"], &imp2.body["tokens"]), (&json!(300_000), &json!(300_000)));
    }

    /// Deploy blocker 2: an import session's calls and tokens are capped on the server, sized to a crop-only page
    /// and scaled by its pages, so an old desktop build or a web client cannot run full figure redraws inside a
    /// 1-credit-a-page import. Past the budget, a call is refused with its own message.
    #[test]
    fn an_import_session_has_a_crop_only_budget_of_calls_and_tokens() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "u1", T);
        let o = svc(&mut s, &w, json!({ "service": "import", "pages": 2 }), T);
        assert_eq!((&o.body["calls"], &o.body["tokens"]), (&json!(2 * 8 + 2), &json!(2 * 150_000)), "{}", o.body);
        let imp = |s: &mut AiStore| svc(s, &w, json!({ "service": "import", "pages": 1 }), T).body["session"].clone();
        // a heavy one-page worksheet with many figures: 6 calls of 15-21k, about 120k tokens, finishes
        let id = imp(&mut s);
        for used in [21_000, 20_000, 19_000, 21_000, 18_000, 21_000] {
            let (sid, taken) = take_turn(&mut s, "u1", Some(&id), &Turn { input_tokens: used - 2_000, max_tokens: 4_000, ..Default::default() }, T + 1).unwrap();
            s.call_answered_with(&sid, used, taken.reserved).unwrap();
        }
        // one huge call (a figure redraw's turns run 600k-1M tokens a page) is refused before it runs
        let refused = take_turn(&mut s, "u1", Some(&id), &Turn { input_tokens: 600_000, max_tokens: 8_000, ..Default::default() }, T + 2).unwrap_err();
        assert_eq!((refused.status, refused.body["error"]["code"].as_str()), (402, Some("import_budget_used")));
        assert_eq!(refused.body["error"]["message"], "This import's AI budget for these pages is used up. Convert any pages left in a new import.");
        // the reply's ceiling is clamped to what is left: 30k left, a 25k input gets at most 5k out
        let (_, taken) = take_turn(&mut s, "u1", Some(&id), &Turn { input_tokens: 25_000, max_tokens: 8_000, ..Default::default() }, T + 3).unwrap();
        assert_eq!((taken.reserved, taken.max_tokens), (30_000, 5_000));
        // a reply with no usage block counts as its reservation: nothing is left
        s.call_answered_with(id.as_str().unwrap(), taken.reserved, taken.reserved).unwrap();
        assert_eq!(take_turn(&mut s, "u1", Some(&id), &Turn { input_tokens: 10, max_tokens: 10, ..Default::default() }, T + 4).unwrap_err().body["error"]["code"], "import_budget_used");
        // a call that failed gives its reservation back
        let id = imp(&mut s);
        let (sid, taken) = take_turn(&mut s, "u1", Some(&id), &Turn { input_tokens: 100_000, max_tokens: 8_000, ..Default::default() }, T + 5).unwrap();
        s.call_failed(&sid, taken.reserved).unwrap();
        assert!(take_turn(&mut s, "u1", Some(&id), &Turn { input_tokens: 100_000, max_tokens: 8_000, ..Default::default() }, T + 6).is_ok());
        // and the calls: a 1-page import gets 8 + 2
        let one = imp(&mut s);
        for _ in 0..10 {
            assert!(take_session(&mut s, "u1", Some(&one), T + 4).is_ok());
        }
        assert_eq!(take_session(&mut s, "u1", Some(&one), T + 5).unwrap_err().body["error"]["code"], "import_budget_used");
        // an expired import says so as before; a redraw has no token budget
        assert_eq!(take_session(&mut s, "u1", Some(&one), T + Service::Import.ttl_ms() + 1).unwrap_err().body["error"]["code"], "session_exhausted");
        let fig = svc(&mut s, &w, json!({ "service": "figure" }), T);
        assert_eq!((&fig.body["calls"], &fig.body["tokens"]), (&json!(40), &Value::Null));
        let (f, t) = take_turn(&mut s, "u1", Some(&fig.body["session"]), &Turn { input_tokens: 900_000, max_tokens: 8_000, ..Default::default() }, T + 6).unwrap();
        assert_eq!((t.reserved, t.max_tokens), (0, 8_000), "no token cap on a redraw");
        s.call_answered_with(&f, 1_000_000, 0).unwrap();
    }

    /// Review 2, finding 4: parallel calls cannot overrun a 1-page import's token budget: each reserves its input
    /// estimate and its reply's ceiling in the same step as the call is taken.
    #[test]
    fn parallel_calls_cannot_overrun_an_import_token_budget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let mut c = db::open(&path).unwrap();
        db::migrate(&mut c, &Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker/migrations")).unwrap();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "u1", T);
        let id = svc(&mut s, &w, json!({ "service": "import", "pages": 1 }), T).body["session"].as_str().unwrap().to_string();
        let handles: Vec<_> = (0..10)
            .map(|_| {
                let (path, id) = (path.clone(), id.clone());
                std::thread::spawn(move || {
                    let mut c = db::open(&path).unwrap();
                    let mut s = AiStore::new(&mut c);
                    take_turn(&mut s, "u1", Some(&json!(id)), &Turn { input_tokens: 30_000, max_tokens: 8_000, ..Default::default() }, T + 1).ok().map(|(_, t)| t.reserved)
                })
            })
            .collect();
        let reserved: Vec<i64> = handles.into_iter().filter_map(|h| h.join().unwrap()).collect();
        assert!(reserved.iter().sum::<i64>() <= 150_000, "{reserved:?}");
        assert_eq!(reserved.len(), 4, "38k, 38k, 38k, then 36k with its reply clamped; the rest refused: {reserved:?}");
    }

    #[test]
    fn a_no_fit_gives_the_redraw_back_once_for_that_session_and_a_fit_keeps_it() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        buy(&mut s, "u1", 8);
        let strong = svc(&mut s, &w, json!({ "service": "figure_strong" }), T).body["session"].clone();
        assert_eq!(s.purchased_balance("u1").unwrap(), 2);
        let r = report(&mut s, &w, &strong, "no_fit", T + 1);
        assert_eq!((&r.body["refunded"], &r.body["credits"], &r.body["purchased"]), (&json!(true), &json!(6), &json!(8)));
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
        assert_eq!(s.purchased_balance("u1").unwrap(), 2);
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
        assert_eq!(s.purchased_balance("u1").unwrap(), 100 - 6, "the third no fit was charged");
        let id = start_service(&mut s, &l, &json!({ "service": "figure_strong" }), &w, true, T + DAY_MS).body["session"].clone();
        assert_eq!(report_outcome(&mut s, &l, &json!({ "session": id, "outcome": "no_fit" }), &w, T + DAY_MS + 1).body["refunded"], true, "a new day");
    }

    #[test]
    fn service_creation_is_idempotent_and_bound_to_account_and_inputs() {
        let mut c=conn(); let mut s=AiStore::new(&mut c);
        let body=json!({"service":"import","pages":3,"operation":"0123456789abcdef0123456789abcdef"});
        let first=svc(&mut s,&u("u1"),body.clone(),T);
        let again=svc(&mut s,&u("u1"),body.clone(),T+1);
        assert_eq!(first.status,200); assert_eq!(again.status,200);
        assert_eq!(first.body["session"],again.body["session"]);
        assert_eq!(s.free_units_used("u1","import",MON,T+1).unwrap(),3, "the retried operation used its free pages once");
        let other=svc(&mut s,&u("u2"),body.clone(),T+1);
        assert_ne!(first.body["session"],other.body["session"]);
        let mut changed=body.clone(); changed["pages"]=json!(4);
        assert_eq!(svc(&mut s,&u("u1"),changed,T+1).status,409);
        assert_eq!(svc(&mut s,&u("u1"),body,T+3*HOUR_MS).body["error"]["code"],"operation_expired");
    }

    #[test]
    fn handwriting_is_a_credit_per_page_and_bad_requests_are_refused() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        buy(&mut s, "u1", 3);
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 3 }), T).body["credits"], 3);
        assert_eq!(svc(&mut s, &w, json!({ "service": "import", "pages": 21 }), T).body["error"]["code"], "too_many_pages");
        assert_eq!(svc(&mut s, &w, json!({ "service": "import" }), T).status, 400);
        assert_eq!(svc(&mut s, &w, json!({ "service": "nope", "pages": 1 }), T).status, 400);
        assert_eq!(svc(&mut s, &w, json!({ "service": "constructor", "pages": 1 }), T).status, 400);
    }

    #[test]
    fn an_unused_session_gives_the_purchased_part_back_once() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = u("u1");
        s.ledger("u1", 2, "purchase", "cs_1", MON, None).unwrap();
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T).status, 200);
        assert_eq!(s.purchased_balance("u1").unwrap(), 0, "spent while open");
        let later = T + Service::Handwriting.ttl_ms() + 1;
        assert_eq!(balance(&mut s, &lim(), &w, later).body["purchased"], 2);
        assert_eq!(balance(&mut s, &lim(), &w, later).body["purchased"], 2, "a second look does not refund twice");
    }

    #[test]
    fn the_spending_order_is_free_tier_first_month_plan_then_packs() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "t1", T);
        assert!(s.grant_plan("t1", "in_1", "a", 125, T, T + 30 * DAY_MS, None).unwrap());
        buy(&mut s, "t1", 50);
        // 25 import pages: 20 free, the other 5 from the first month
        let o = svc(&mut s, &w, json!({ "service": "import", "pages": 20 }), T);
        assert_eq!((&o.body["free_units"], &o.body["credits"]), (&json!(20), &json!(0)));
        let o = svc(&mut s, &w, json!({ "service": "import", "pages": 5 }), T);
        assert_eq!([&o.body["credits"], &o.body["trial"], &o.body["plan"], &o.body["paid"]], [&json!(5), &json!(5), &json!(0), &json!(0)]);
        // 35 first-month credits left: 20 pages, then 15 + 5 from the plan
        let o = svc(&mut s, &w, json!({ "service": "handwriting", "pages": 20 }), T);
        assert_eq!([&o.body["trial"], &o.body["plan"]], [&json!(20), &json!(0)]);
        let o = svc(&mut s, &w, json!({ "service": "handwriting", "pages": 20 }), T);
        assert_eq!([&o.body["trial"], &o.body["plan"], &o.body["paid"]], [&json!(15), &json!(5), &json!(0)]);
        // the plan's other 120, then the packs
        for _ in 0..6 {
            assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 20 }), T).body["plan"], 20);
        }
        let o = svc(&mut s, &w, json!({ "service": "handwriting", "pages": 20 }), T);
        assert_eq!([&o.body["trial"], &o.body["plan"], &o.body["paid"], &o.body["purchased"]], [&json!(0), &json!(0), &json!(20), &json!(30)]);
        let b = balance(&mut s, &lim(), &w, T);
        assert_eq!((&b.body["trial"]["left"], &b.body["plan"]["left"], &b.body["packs"], &b.body["total"]), (&json!(0), &json!(0), &json!(30), &json!(30)));
    }

    #[test]
    fn the_first_month_ends_thirty_days_after_the_account_was_made() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "t1", T);
        let b = balance(&mut s, &lim(), &w, T + 1);
        assert_eq!((&b.body["trial"]["credits"], &b.body["trial"]["left"], &b.body["trial"]["expires_at"]), (&json!(40), &json!(40), &json!(T + 30 * DAY_MS)));
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T + 30 * DAY_MS - 1).body["trial"], 2, "the last moment of the month");
        let late = svc(&mut s, &w, json!({ "service": "handwriting", "pages": 2 }), T + 30 * DAY_MS);
        assert_eq!((late.status, &late.body["trial_left"]), (402, &json!(0)), "gone after 30 days, whatever was left");
        assert_eq!(balance(&mut s, &lim(), &w, T + 30 * DAY_MS).body["trial"], Value::Null);
    }

    #[test]
    fn out_of_credits_names_what_is_missing_and_charges_nothing() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "t1", T);
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 20 }), T).status, 200);
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 19 }), T).status, 200); // 1 first-month credit left
        buy(&mut s, "t1", 1);
        let r = svc(&mut s, &w, json!({ "service": "handwriting", "pages": 5 }), T);
        assert_eq!(r.status, 402);
        assert!(r.body["error"]["message"].as_str().unwrap().starts_with(vershion_ai_core::OUT_OF_CREDITS));
        assert_eq!((&r.body["error"]["code"], &r.body["needed"], &r.body["missing"]), (&json!("insufficient_credits"), &json!(5), &json!(3)));
        assert_eq!((&r.body["trial_left"], &r.body["plan_left"], &r.body["packs"]), (&json!(1), &json!(0), &json!(1)));
        // an import says what the free tier still covers
        svc(&mut s, &w, json!({ "service": "import", "pages": 17 }), T);
        let r = svc(&mut s, &w, json!({ "service": "import", "pages": 8 }), T);
        assert_eq!((r.status, &r.body["free_month_left"], &r.body["needed"], &r.body["missing"]), (402, &json!(3), &json!(5), &json!(3)));
        assert_eq!((s.purchased_balance("t1").unwrap(), s.trial("t1", T).unwrap().unwrap().left), (1, 1), "nothing was charged");
    }

    #[test]
    fn an_overdrawn_pack_balance_blocks_packs_but_not_the_first_month() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "t1", T);
        assert!(s.ledger("t1", -4, "reversal", "re_1", MON, None).unwrap());
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 20 }), T).body["trial"], 20);
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 20 }), T).body["trial"], 20);
        assert_eq!(svc(&mut s, &w, json!({ "service": "handwriting", "pages": 1 }), T).status, 402);
        assert_eq!(balance(&mut s, &lim(), &w, T).body["packs"], -4);
    }

    #[test]
    fn the_balance_shows_every_bucket_the_plan_status_and_the_plans_on_offer() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let w = teacher(&mut s, "t1", T);
        assert!(s.grant_plan("t1", "in_1", "b", 350, T, T + 30 * DAY_MS, None).unwrap());
        s.save_subscription("t1", &super::super::store::Subscription { customer: Some("cus_1".into()), plan: Some("b".into()), status: Some("active".into()), period_end: Some(T + 30 * DAY_MS), cancel_at_period_end: true, ..Default::default() }, T).unwrap();
        buy(&mut s, "t1", 125);
        let b = balance(&mut s, &lim(), &w, T + 1).body;
        assert_eq!(b["plan"], json!({ "id": "b", "credits": 350, "left": 350, "period_end": T + 30 * DAY_MS, "status": "active", "cancel_at_period_end": true, "payment_failed": false }));
        assert_eq!((&b["trial"]["left"], &b["packs"], &b["total"]), (&json!(40), &json!(125), &json!(515)));
        assert_eq!(b["plans"], json!([{ "id": "a", "usd": 5, "credits": 125 }, { "id": "b", "usd": 12, "credits": 350 }]));
        assert_eq!((&b["free_month"]["import_pages"]["left"], &b["free_month"]["redraws"]["left"]), (&json!(20), &json!(3)));
        assert_eq!((&b["allowance"], &b["left"]), (&json!(0), &json!(0)), "the weekly allowance is gone");
    }

    #[test]
    fn the_migration_gives_each_existing_account_forty_credits_for_thirty_days_once() {
        // the database as it was before 0124, with two live accounts and a deleted one
        let all = Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker/migrations");
        let before = tempfile::tempdir().unwrap();
        for e in std::fs::read_dir(&all).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if name.ends_with(".sql") && name.as_str() < "0124" {
                std::fs::copy(&p, before.path().join(&name)).unwrap();
            }
        }
        let mut c = Connection::open_in_memory().unwrap();
        db::migrate(&mut c, before.path()).unwrap();
        c.execute_batch("INSERT INTO users (id, trust, created_at) VALUES ('old', 'teacher', 1), ('older', 'teacher', 2); INSERT INTO users (id, trust, created_at, deleted_at) VALUES ('gone', 'teacher', 1, 5);").unwrap();
        let ran = db::migrate(&mut c, &all).unwrap();
        assert!(ran.iter().any(|n| n.starts_with("0124")), "{ran:?}");
        let rows: Vec<(String, i64, i64, i64)> = c.prepare("SELECT principal, credits, starts_at, expires_at FROM credit_grants WHERE kind = 'trial' ORDER BY principal").unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(rows.iter().map(|r| (r.0.as_str(), r.1, r.3 - r.2)).collect::<Vec<_>>(), [("old", 40, 30 * DAY_MS), ("older", 40, 30 * DAY_MS)], "live accounts only");
        let mut s = AiStore::new(&mut c);
        s.ensure_trial("old", 40, 30).unwrap();
        let now = rows[0].2 + 1;
        assert_eq!(s.trial("old", now).unwrap().unwrap().left, 40, "the migration's grant stands, from the migration");
        assert_eq!(svc(&mut s, &u("old"), json!({ "service": "handwriting", "pages": 3 }), now).body["trial"], 3);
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
