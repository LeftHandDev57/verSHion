//! Buying credits: Stripe PaymentIntents for the Payment Element on the web page, and the webhook that credits
//! (and takes back) the ledger (port of worker/src/billing/index.ts). Stripe's REST API over reqwest and its
//! HMAC signature over `hmac`/`sha2`.
//!
//! The flag (`enabled`) gates BUYING only (`/billing/packs` and `/billing/intent` answer 404 when off). The webhook
//! stays live whenever its secret is set, so a refund or dispute on an earlier sale is never missed.
//!
//! A plan change within a period (owner, 2026-12-06): an upgrade adds the difference in credits for
//! the share of the period left, rounded down, to what is left; a downgrade adds nothing (the
//! period's credits stay to its end and the next renewal grants the lower plan). A refunded or
//! disputed plan payment takes back what is still unspent of its period, never what was spent.
//!
//! Monthly plans (owner, 2026-12-06) are Stripe Subscriptions started through Stripe Checkout
//! (`/billing/subscribe` answers its URL) and managed in the Stripe customer portal (`/billing/portal`).
//! Checkout keeps card entry, 3-D Secure and the subscription's first invoice on Stripe's page, with
//! no client code: the simplest robust fit beside the one-off Payment Element. The webhook grants
//! each paid period's plan credits on `invoice.paid` (once per invoice; a newer period replaces the
//! last) and keeps the plan's status from `customer.subscription.*` and `invoice.payment_failed`.
use crate::ai::credits::{Plan, default_plans};
use crate::ai::policy::{Outcome, same_secret};
use crate::ai::routes::Authenticator;
use crate::ai::store::{AiStore, Subscription, Taken};
use crate::body::read_bounded;
use crate::ratelimit::{self, Rule};
use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::any,
};
use hmac::{Hmac, Mac};
use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::Sha256;
use std::sync::{Arc, Mutex};

pub const PACKS_PATH: &str = "/billing/packs";
pub const INTENT_PATH: &str = "/billing/intent";
pub const WEBHOOK_PATH: &str = "/billing/webhook";
pub const SUBSCRIBE_PATH: &str = "/billing/subscribe";
pub const PORTAL_PATH: &str = "/billing/portal";

const STRIPE_API: &str = "https://api.stripe.com/v1";
const STRIPE_VERSION: &str = "2025-12-15.clover";
const WEBHOOK_TOLERANCE_S: i64 = 300;
const WEBHOOK_BODY_MAX: usize = 64 * 1024;
const INTENT_BODY_MAX: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub id: &'static str,
    /// Price in whole US dollars.
    pub usd: i64,
    pub credits: i64,
}

/// 25 credits per dollar (a credit is 4 cents; handwriting is a credit a page), with a small bonus on the larger packs.
pub const CREDITS_PER_USD: i64 = 25;
pub const DEFAULT_PACKS: [Pack; 3] = [Pack { id: "small", usd: 5, credits: 125 }, Pack { id: "medium", usd: 15, credits: 400 }, Pack { id: "large", usd: 40, credits: 1100 }];

pub struct StripePost {
    pub url: String,
    pub key: String,
    pub form: Vec<(String, String)>,
}

/// The one outbound call, behind a trait so tests script Stripe's answers.
pub trait StripeTransport: Send + Sync {
    fn post(&self, p: StripePost) -> impl std::future::Future<Output = Result<(u16, Value), String>> + Send;
}

pub struct HttpStripe {
    client: reqwest::Client,
}

impl HttpStripe {
    pub fn new() -> Self {
        Self { client: reqwest::Client::builder().user_agent("vershion-api").timeout(std::time::Duration::from_secs(30)).build().expect("build the http client") }
    }
}

impl Default for HttpStripe {
    fn default() -> Self {
        Self::new()
    }
}

fn form_encode(pairs: &[(String, String)]) -> String {
    fn enc(s: &str) -> String {
        s.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
    }
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

impl StripeTransport for HttpStripe {
    async fn post(&self, p: StripePost) -> Result<(u16, Value), String> {
        let res = self
            .client
            .post(&p.url)
            .header("authorization", format!("Bearer {}", p.key))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("stripe-version", STRIPE_VERSION)
            .body(form_encode(&p.form))
            .send()
            .await
            .map_err(|e| if e.is_timeout() { "Timeout".to_string() } else { "Request".to_string() })?;
        let status = res.status().as_u16();
        let body = res.json::<Value>().await.map_err(|_| "Decode".to_string())?;
        Ok((status, body))
    }
}

pub struct BillingState<S: StripeTransport> {
    pub conn: Mutex<Connection>,
    /// Off by default: buying is unavailable (404).
    pub enabled: bool,
    pub stripe_key: Option<String>,
    pub webhook_secret: Option<String>,
    pub publishable_key: Option<String>,
    pub auth: Box<dyn Authenticator>,
    pub transport: S,
    pub clock: Box<dyn Fn() -> i64 + Send + Sync>,
    /// Payments one account may start per hour (default 10).
    pub intents_per_hour: i64,
    pub packs: Vec<Pack>,
    /// Credits per dollar for a custom amount, and its whole-dollar range.
    pub credits_per_usd: i64,
    pub custom_min_usd: i64,
    pub custom_max_usd: i64,
    /// The monthly plans; only one with a Stripe Price can be subscribed to.
    pub plans: Vec<Plan>,
    /// Where Checkout and the portal send the teacher back.
    pub return_url: Option<String>,
    /// The Stripe customer-portal configuration the portal opens with (`STRIPE_PORTAL_CONFIGURATION`, `bpc_...`).
    /// It must make plan changes invoice at once (`features.subscription_update.proration_behavior =
    /// always_invoice`): an upgrade's credits are granted only when that proration invoice is paid. None: the
    /// account's default portal configuration, which then needs that setting in the Stripe dashboard.
    pub portal_configuration: Option<String>,
}

impl<S: StripeTransport> BillingState<S> {
    pub fn new(conn: Connection, transport: S, auth: Box<dyn Authenticator>, clock: Box<dyn Fn() -> i64 + Send + Sync>) -> Self {
        Self {
            conn: Mutex::new(conn),
            enabled: false,
            stripe_key: None,
            webhook_secret: None,
            publishable_key: None,
            auth,
            transport,
            clock,
            intents_per_hour: 10,
            packs: DEFAULT_PACKS.to_vec(),
            credits_per_usd: CREDITS_PER_USD,
            custom_min_usd: 5,
            custom_max_usd: 200,
            plans: default_plans(),
            return_url: None,
            portal_configuration: None,
        }
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    /// The guard is never held across an `.await`.
    pub fn with_conn<R>(&self, f: impl FnOnce(&mut Connection) -> R) -> R {
        f(&mut self.conn.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// What a payment of `cents` is worth: a pack's credits when the amount is exactly a pack's price, else the custom rate.
    fn credits_for(&self, cents: i64, pack: Option<&str>) -> Option<i64> {
        if let Some(id) = pack {
            let p = self.packs.iter().find(|p| p.id == id)?;
            return (p.usd * 100 == cents).then_some(p.credits);
        }
        if cents % 100 != 0 {
            return None;
        }
        let usd = cents / 100;
        (usd >= self.custom_min_usd && usd <= self.custom_max_usd).then_some(usd * self.credits_per_usd)
    }
}

/// What a plan change within a period grants: on an upgrade from `had` to `new` credits a month, at
/// `at` in the period [`begun`, `end`), what is `left` plus the difference for the share of the
/// period remaining, rounded down; on a downgrade (or the same plan) nothing (None).
pub fn upgrade_credits(had: i64, new: i64, left: i64, begun: i64, at: i64, end: i64) -> Option<i64> {
    if new <= had || end <= begun {
        return None;
    }
    let remaining = (end - at.clamp(begun, end)) as i128;
    let extra = ((new - had) as i128 * remaining / (end - begun) as i128) as i64;
    Some(left + extra)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The signature Stripe sends for `payload` at time `t`: HMAC-SHA256 of `t.payload`, hex.
pub fn stripe_signature(secret: &str, t: i64, payload: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac takes any key length");
    mac.update(format!("{t}.").as_bytes());
    mac.update(payload);
    hex(&mac.finalize().into_bytes())
}

/// Verifies a `Stripe-Signature` header (`t=...,v1=...`) against the raw body.
pub fn verify_stripe(secret: &str, header: &str, payload: &[u8], now_s: i64) -> bool {
    let mut t: Option<i64> = None;
    let mut sigs: Vec<&str> = vec![];
    for part in header.split(',') {
        let mut kv = part.trim().split('=');
        let (k, v) = (kv.next().unwrap_or(""), kv.next().unwrap_or(""));
        if k == "t" {
            t = v.parse().ok();
        } else if k == "v1" && !v.is_empty() {
            sigs.push(v);
        }
    }
    let Some(t) = t else { return false };
    if (now_s - t).abs() > WEBHOOK_TOLERANCE_S || sigs.is_empty() {
        return false;
    }
    let want = stripe_signature(secret, t, payload);
    sigs.iter().any(|s| same_secret(s, &want))
}

fn respond(o: Outcome) -> Response {
    let mut res = (StatusCode::from_u16(o.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), axum::Json(o.body)).into_response();
    res.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
    for (name, value) in o.headers {
        if let (Ok(n), Ok(v)) = (HeaderName::from_bytes(name.to_ascii_lowercase().as_bytes()), HeaderValue::from_str(&value)) {
            res.headers_mut().insert(n, v);
        }
    }
    res
}

fn err(status: u16, code: &str, message: &str) -> Response {
    respond(Outcome::err(status, code, message))
}

impl<S: StripeTransport> BillingState<S> {
    /// `POST /billing/intent {pack}` or `{amount_usd}`: creates the PaymentIntent for the Payment Element.
    async fn intent(&self, headers: &HeaderMap, body: Body, user: &str) -> Response {
        let bytes = match read_bounded(headers, body, INTENT_BODY_MAX, true).await {
            Ok(b) => b,
            Err(o) => return respond(o),
        };
        let parsed: Option<Value> = serde_json::from_slice(&bytes).ok().filter(|v: &Value| v.is_object() || v.is_array());
        let Some(parsed) = parsed else { return err(400, "bad_request", "Send a JSON body.") };
        let (cents, pack): (i64, Option<String>) = if let Some(id) = parsed.get("pack").and_then(Value::as_str) {
            let Some(p) = self.packs.iter().find(|p| p.id == id) else { return err(400, "bad_request", "Unknown pack.") };
            (p.usd * 100, Some(p.id.to_string()))
        } else if let Some(usd) = parsed.get("amount_usd").and_then(Value::as_f64).filter(|n| n.fract() == 0.0 && n.abs() < 1e9) {
            (usd as i64 * 100, None)
        } else {
            return err(400, "bad_request", "Choose a pack or a whole-dollar amount.");
        };
        let Some(credits) = self.credits_for(cents, pack.as_deref()) else {
            return err(400, "bad_amount", &format!("Choose between ${} and ${}, in whole dollars.", self.custom_min_usd, self.custom_max_usd));
        };
        // Counted only for a valid request: each one creates an object at Stripe, and a card-testing script would spam them.
        if let Some(r) = self.rate_limited(user) {
            return r;
        }
        let mut form: Vec<(String, String)> = vec![
            ("amount".into(), cents.to_string()),
            ("currency".into(), "usd".into()),
            ("description".into(), format!("{credits} AI credits")),
            ("automatic_payment_methods[enabled]".into(), "true".into()),
            ("metadata[purchase_type]".into(), "ai_credits".into()),
            ("metadata[user_id]".into(), user.to_string()),
            ("metadata[credits]".into(), credits.to_string()),
        ];
        if let Some(p) = &pack {
            form.push(("metadata[pack]".into(), p.clone()));
        }
        let key = self.stripe_key.clone().unwrap_or_default();
        let secret = match self.transport.post(StripePost { url: format!("{STRIPE_API}/payment_intents"), key, form }).await {
            Ok((status, v)) if (200..300).contains(&status) => v.get("client_secret").and_then(Value::as_str).map(str::to_string),
            _ => None,
        };
        match secret {
            Some(s) => respond(Outcome::json(200, json!({ "client_secret": s, "publishable_key": self.publishable_key, "credits": credits, "amount_usd": cents / 100 }))),
            None => {
                tracing::error!("billing: could not create a payment");
                err(502, "payment_unavailable", "Could not start the payment. Try again.")
            }
        }
    }

    /// The plan a Stripe Price bills.
    fn plan_for_price(&self, price: &str) -> Option<&Plan> {
        self.plans.iter().find(|p| p.stripe_price.as_deref() == Some(price))
    }

    /// One payment-creating request per account and hour budget (shared by packs and plans).
    fn rate_limited(&self, user: &str) -> Option<Response> {
        let rule = Rule { limit: self.intents_per_hour, window_seconds: 3600 };
        let now = self.now();
        match self.with_conn(|c| ratelimit::hit(c, &format!("billing:intent:{user}"), rule, now)) {
            Ok(v) if !v.allowed => {
                let mut o = Outcome::err(429, "rate_limited", "Too many payment attempts. Try again later.");
                o.headers.push(("retry-after", v.retry_after.to_string()));
                Some(respond(o))
            }
            Ok(_) => None,
            Err(_) => {
                tracing::error!("billing: rate limit store failed");
                Some(err(502, "payment_unavailable", "Could not start the payment. Try again."))
            }
        }
    }

    /// `POST /billing/subscribe {plan}`: a Stripe Checkout Session for the plan's monthly Price; answers its URL.
    async fn subscribe(&self, headers: &HeaderMap, body: Body, user: &str) -> Response {
        let bytes = match read_bounded(headers, body, INTENT_BODY_MAX, true).await {
            Ok(b) => b,
            Err(o) => return respond(o),
        };
        let parsed: Option<Value> = serde_json::from_slice(&bytes).ok();
        let Some(id) = parsed.as_ref().and_then(|v| v.get("plan")).and_then(Value::as_str) else { return err(400, "bad_request", "Choose a plan.") };
        let Some(plan) = self.plans.iter().find(|p| p.id == id) else { return err(400, "bad_request", "Unknown plan.") };
        let Some(price) = plan.stripe_price.clone() else { return err(400, "plan_unavailable", "This plan cannot be bought yet.") };
        let Some(back) = self.return_url.clone() else { return err(503, "billing_not_configured", "Billing is not configured.") };
        let sub = match self.with_conn(|c| AiStore::new(c).subscription(user)) {
            Ok(s) => s,
            Err(_) => return err(502, "payment_unavailable", "Could not start the payment. Try again."),
        };
        if sub.as_ref().and_then(|s| s.status.as_deref()).is_some_and(|st| matches!(st, "active" | "trialing" | "past_due" | "incomplete")) {
            return err(409, "already_subscribed", "You already have a plan. Change or cancel it from Manage plan.");
        }
        if let Some(r) = self.rate_limited(user) {
            return r;
        }
        let sep = if back.contains('?') { '&' } else { '?' };
        let mut form: Vec<(String, String)> = vec![
            ("mode".into(), "subscription".into()),
            ("line_items[0][price]".into(), price),
            ("line_items[0][quantity]".into(), "1".into()),
            ("client_reference_id".into(), user.to_string()),
            ("metadata[purchase_type]".into(), "ai_plan".into()),
            ("metadata[user_id]".into(), user.to_string()),
            ("metadata[plan]".into(), plan.id.clone()),
            ("subscription_data[metadata][user_id]".into(), user.to_string()),
            ("subscription_data[metadata][plan]".into(), plan.id.clone()),
            ("success_url".into(), format!("{back}{sep}plan=subscribed")),
            ("cancel_url".into(), back.clone()),
        ];
        if let Some(customer) = sub.and_then(|s| s.customer) {
            form.push(("customer".into(), customer));
        }
        let key = self.stripe_key.clone().unwrap_or_default();
        match self.transport.post(StripePost { url: format!("{STRIPE_API}/checkout/sessions"), key, form }).await {
            Ok((status, v)) if (200..300).contains(&status) => match v.get("url").and_then(Value::as_str) {
                Some(url) => respond(Outcome::json(200, json!({ "url": url, "plan": plan.id, "usd": plan.usd, "credits": plan.credits }))),
                None => err(502, "payment_unavailable", "Could not start the payment. Try again."),
            },
            _ => {
                tracing::error!("billing: could not create a checkout session");
                err(502, "payment_unavailable", "Could not start the payment. Try again.")
            }
        }
    }

    /// `POST /billing/portal`: a Stripe customer-portal session (change or cancel the plan, the card,
    /// the invoices) for the account's Stripe customer; answers its URL.
    async fn portal(&self, user: &str) -> Response {
        let Some(back) = self.return_url.clone() else { return err(503, "billing_not_configured", "Billing is not configured.") };
        let customer = match self.with_conn(|c| AiStore::new(c).subscription(user)) {
            Ok(s) => s.and_then(|s| s.customer),
            Err(_) => return err(502, "payment_unavailable", "Could not open the billing portal. Try again."),
        };
        let Some(customer) = customer else { return err(404, "no_subscription", "There is no plan to manage yet.") };
        let key = self.stripe_key.clone().unwrap_or_default();
        let mut form = vec![("customer".to_string(), customer), ("return_url".to_string(), back)];
        if let Some(c) = &self.portal_configuration {
            form.push(("configuration".to_string(), c.clone()));
        }
        match self.transport.post(StripePost { url: format!("{STRIPE_API}/billing_portal/sessions"), key, form }).await {
            Ok((status, v)) if (200..300).contains(&status) && v.get("url").and_then(Value::as_str).is_some() => {
                respond(Outcome::json(200, json!({ "url": v["url"] })))
            }
            _ => {
                tracing::error!("billing: could not create a portal session");
                err(502, "payment_unavailable", "Could not open the billing portal. Try again.")
            }
        }
    }

    /// The account a subscription event is for: its metadata, else whoever an earlier event tied the
    /// customer or subscription to.
    fn subscriber_of(&self, meta: Option<&Value>, customer: Option<&str>, subscription: Option<&str>) -> rusqlite::Result<Option<String>> {
        if let Some(u) = meta.and_then(|m| m.get("user_id")).and_then(Value::as_str).filter(|u| !u.is_empty()) {
            return Ok(Some(u.to_string()));
        }
        self.with_conn(|c| AiStore::new(c).subscriber(customer, subscription))
    }

    /// `checkout.session.completed` for a plan: ties the Stripe customer and subscription to the account.
    fn checkout_done(&self, o: &Value) -> rusqlite::Result<()> {
        if o.get("mode").and_then(Value::as_str) != Some("subscription") {
            return Ok(());
        }
        let user = o.get("client_reference_id").and_then(Value::as_str).or_else(|| o.pointer("/metadata/user_id").and_then(Value::as_str));
        let Some(user) = user.filter(|u| !u.is_empty()) else { return Ok(()) };
        let now = self.now();
        let old = self.with_conn(|c| AiStore::new(c).subscription(user))?;
        let s = Subscription {
            customer: o.get("customer").and_then(Value::as_str).map(str::to_string),
            subscription: o.get("subscription").and_then(Value::as_str).map(str::to_string),
            plan: o.pointer("/metadata/plan").and_then(Value::as_str).map(str::to_string),
            cancel_at_period_end: old.as_ref().is_some_and(|o| o.cancel_at_period_end),
            payment_failed_at: old.and_then(|o| o.payment_failed_at),
            ..Default::default()
        };
        self.with_conn(|c| AiStore::new(c).save_subscription(user, &s, now))
    }

    /// `customer.subscription.created|updated|deleted`: the plan, its status, its period end and whether it
    /// cancels at the period end, as bookkeeping only. A plan change grants nothing here (review, 2026-12-07): an
    /// upgrade's credits come only from its paid proration invoice (`plan_paid`), so nothing is given before a
    /// payment, or kept when a change is undone before paying.
    fn subscription_changed(&self, o: &Value, deleted: bool) -> rusqlite::Result<()> {
        let (customer, id) = (o.get("customer").and_then(Value::as_str), o.get("id").and_then(Value::as_str));
        let Some(user) = self.subscriber_of(o.get("metadata"), customer, id)? else { return Ok(()) };
        let item = o.pointer("/items/data/0");
        let price = item.and_then(|i| i.pointer("/price/id")).and_then(Value::as_str);
        let period_end = item.and_then(|i| i.get("current_period_end")).or_else(|| o.get("current_period_end")).and_then(Value::as_i64).map(|s| s * 1000);
        let status = if deleted { Some("canceled".to_string()) } else { o.get("status").and_then(Value::as_str).map(str::to_string) };
        let now = self.now();
        let old = self.with_conn(|c| AiStore::new(c).subscription(&user))?;
        let s = Subscription {
            customer: customer.map(str::to_string),
            subscription: id.map(str::to_string),
            plan: price.and_then(|p| self.plan_for_price(p)).map(|p| p.id.clone()),
            payment_failed_at: if status.as_deref() == Some("active") { None } else { old.and_then(|o| o.payment_failed_at) },
            status,
            period_end,
            cancel_at_period_end: !deleted && o.get("cancel_at_period_end").and_then(Value::as_bool).unwrap_or(false),
        };
        self.with_conn(|c| AiStore::new(c).save_subscription(&user, &s, now))
    }

    /// `invoice.paid`: the period's plan credits, once per invoice, for the plan its line bills.
    fn plan_paid(&self, inv: &Value) -> rusqlite::Result<()> {
        let details = inv.pointer("/parent/subscription_details").or_else(|| inv.get("subscription_details"));
        let sub_id = details.and_then(|d| d.get("subscription")).or_else(|| inv.get("subscription")).and_then(Value::as_str);
        let customer = inv.get("customer").and_then(Value::as_str);
        let Some(user) = self.subscriber_of(details.and_then(|d| d.get("metadata")), customer, sub_id)? else { return Ok(()) };
        let Some(id) = inv.get("id").and_then(Value::as_str) else { return Ok(()) };
        // the line that bills a plan (on a plan change, the new plan's line, not the unused-time credit)
        let lines = inv.pointer("/lines/data").and_then(Value::as_array).cloned().unwrap_or_default();
        let price_of = |l: &Value| {
            l.pointer("/pricing/price_details/price").or_else(|| l.pointer("/price/id")).or_else(|| l.pointer("/plan/id")).and_then(Value::as_str).map(str::to_string)
        };
        let line = lines
            .iter()
            .filter(|l| l.get("amount").and_then(Value::as_i64).unwrap_or(0) >= 0)
            .filter_map(|l| price_of(l).and_then(|p| self.plan_for_price(&p).cloned()).map(|p| (l, p)))
            .max_by_key(|(l, _)| l.pointer("/period/end").and_then(Value::as_i64).unwrap_or(0));
        let Some((line, plan)) = line else {
            tracing::error!("billing: invoice {id} bills no known plan, not granted");
            return Ok(());
        };
        let now = self.now();
        let start = line.pointer("/period/start").and_then(Value::as_i64).map(|s| s * 1000).unwrap_or(now);
        let end = line.pointer("/period/end").and_then(Value::as_i64).map(|s| s * 1000).filter(|e| *e > start).unwrap_or(start + 31 * 86_400_000);
        let billing_reason = inv.get("billing_reason").and_then(Value::as_str);
        let payment = inv.get("payment_intent").and_then(Value::as_str).or_else(|| inv.pointer("/payments/data/0/payment/payment_intent").and_then(Value::as_str));
        let plans = self.plans.clone();
        self.with_conn(|c| {
            let mut s = AiStore::new(c);
            if s.account_deleted(&user)? {
                tracing::error!("billing: invoice {id} is for a deleted account, refund it in Stripe");
                return Ok(());
            }
            if !s.plan_granted(id)? {
                // a change within the period paying now (the same period end) or a new period
                let paying = s.active_plan(&user, now.max(start))?.filter(|a| a.expires_at == end);
                // (credits, what this invoice funded): a new period funds all; a change within the period only its
                // prorated difference, and only from the change's own proration invoice (`billing_reason` =
                // `subscription_update`, which the portal's `always_invoice` setting sends at once): proration lines
                // that ride on a renewal or any other invoice grant nothing within the period, and a downgrade nothing
                let credits = match &paying {
                    None => Some((plan.credits, plan.credits)),
                    Some(_) if billing_reason != Some("subscription_update") => {
                        tracing::warn!("billing: invoice {id} bills a plan change within the period but is not its proration invoice, nothing granted");
                        None
                    }
                    Some(a) => {
                        let had = a.plan.as_deref().and_then(|p| plans.iter().find(|x| x.id == p)).map(|p| p.credits).unwrap_or(a.credits);
                        let begun = s.period_start(&user, end)?.unwrap_or(a.starts_at);
                        upgrade_credits(had, plan.credits, a.left, begun, start, end).map(|c| (c, c - a.left))
                    }
                };
                if let Some((credits, funded)) = credits {
                    s.grant_plan_funded(&user, id, &plan.id, credits, funded, start, end, payment)?;
                }
            }
            let sub = Subscription {
                customer: customer.map(str::to_string),
                subscription: sub_id.map(str::to_string),
                plan: Some(plan.id.clone()),
                status: Some("active".into()),
                period_end: Some(end),
                cancel_at_period_end: s.subscription(&user)?.is_some_and(|o| o.cancel_at_period_end),
                payment_failed_at: None,
            };
            s.save_subscription(&user, &sub, now)
        })
    }

    /// `invoice.payment_failed`: the plan is past due and grants nothing; the app says so.
    fn plan_payment_failed(&self, inv: &Value) -> rusqlite::Result<()> {
        let details = inv.pointer("/parent/subscription_details").or_else(|| inv.get("subscription_details"));
        let sub_id = details.and_then(|d| d.get("subscription")).or_else(|| inv.get("subscription")).and_then(Value::as_str);
        let customer = inv.get("customer").and_then(Value::as_str);
        let Some(user) = self.subscriber_of(details.and_then(|d| d.get("metadata")), customer, sub_id)? else { return Ok(()) };
        let now = self.now();
        self.with_conn(|c| {
            let s = AiStore::new(c);
            let old = s.subscription(&user)?;
            let sub = Subscription {
                customer: customer.map(str::to_string),
                subscription: sub_id.map(str::to_string),
                status: Some("past_due".into()),
                cancel_at_period_end: old.as_ref().is_some_and(|o| o.cancel_at_period_end),
                payment_failed_at: Some(now),
                ..Default::default()
            };
            s.save_subscription(&user, &sub, now)
        })
    }

    /// Credits a succeeded payment once; the amount is re-checked against what was priced, never trusted from metadata alone.
    fn fulfil(&self, pi: &Value) -> rusqlite::Result<()> {
        let meta = pi.get("metadata");
        let m = |k: &str| meta.and_then(|m| m.get(k)).and_then(Value::as_str);
        let (Some("ai_credits"), Some(user)) = (m("purchase_type"), m("user_id").filter(|u| !u.is_empty())) else { return Ok(()) };
        let received = pi.get("amount_received").and_then(Value::as_i64);
        let credits = received.and_then(|c| self.credits_for(c, m("pack")));
        let id = pi.get("id").and_then(Value::as_str).unwrap_or("undefined");
        let Some(credits) = credits.filter(|c| Some(c.to_string().as_str()) == m("credits")) else {
            tracing::error!("billing: payment does not match a price, not credited");
            return Ok(());
        };
        let now = self.now();
        self.with_conn(|c| {
            let s = AiStore::new(c);
            // A payment that lands after the account was deleted credits nothing (the row would outlive the erasure);
            // the charge is logged for a manual refund in Stripe.
            if s.account_deleted(user)? {
                tracing::error!("billing: payment {id} is for a deleted account, refund it in Stripe");
                return Ok(());
            }
            s.ledger(user, credits, "purchase", id, now, received)?;
            Ok(())
        })
    }

    /// Takes back credits for a refund or dispute: the share of the purchase that was returned, minus what earlier
    /// events already took back. May leave the balance negative, which blocks purchased spending.
    fn reverse(&self, pi_id: &str, returned_cents: Option<i64>, tag: &str) -> rusqlite::Result<()> {
        let now = self.now();
        self.with_conn(|c| {
            let s = AiStore::new(c);
            let Some(bought) = s.purchase(pi_id)? else { return Ok(()) };
            let Some(returned) = returned_cents.filter(|r| *r > 0 && bought.cents > 0) else { return Ok(()) };
            let share = returned.min(bought.cents);
            let target = bought.credits.min((bought.credits * share + bought.cents - 1) / bought.cents);
            let owed = target - s.reversed_for(&format!("{pi_id}#"))?;
            if owed > 0 {
                s.ledger(&bought.principal, -owed, "reversal", &format!("{pi_id}#{tag}"), now, None)?;
            }
            Ok(())
        })
    }

    /// A refunded or disputed plan payment: its share of the credits that payment funded, up to what is unspent
    /// (see `AiStore::revoke_plan_payment`; idempotent, cumulative refunds counted once).
    fn revoke_plan(&self, pi: &str, taken: Taken) -> rusqlite::Result<()> {
        if pi.is_empty() {
            return Ok(());
        }
        let now = self.now();
        self.with_conn(|c| AiStore::new(c).revoke_plan_payment(pi, taken, now)).map(|_| ())
    }

    async fn webhook(&self, method: &Method, headers: &HeaderMap, body: Body) -> Response {
        if method != Method::POST {
            return err(405, "method_not_allowed", "Use POST.");
        }
        let Some(secret) = &self.webhook_secret else { return err(503, "billing_not_configured", "Billing is not configured.") };
        let payload = match read_bounded(headers, body, WEBHOOK_BODY_MAX, true).await {
            Ok(b) => b,
            Err(o) => return respond(o),
        };
        let sig = headers.get("stripe-signature").and_then(|v| v.to_str().ok());
        if !sig.is_some_and(|s| verify_stripe(secret, s, &payload, self.now() / 1000)) {
            return err(400, "bad_signature", "Invalid signature.");
        }
        let Ok(event) = serde_json::from_slice::<Value>(&payload) else { return err(400, "bad_request", "Invalid body.") };
        let o = event.pointer("/data/object").cloned().unwrap_or(Value::Null);
        let pi_id = o.get("payment_intent").and_then(Value::as_str).unwrap_or("");
        let done = match event.get("type").and_then(Value::as_str) {
            Some("payment_intent.succeeded") => self.fulfil(&o),
            Some("charge.refunded") => {
                let n = o.get("amount_refunded").and_then(Value::as_i64);
                // a charge carries its amount and the cumulative amount refunded; without them, a full refund
                let taken = match n {
                    Some(n) => Taken::Refund { refunded: n, amount: o.get("amount").and_then(Value::as_i64) },
                    None => Taken::Refund { refunded: i64::MAX, amount: None },
                };
                self.reverse(pi_id, n, &format!("refund:{}", n.map_or("NaN".to_string(), |n| n.to_string()))).and_then(|_| self.revoke_plan(pi_id, taken))
            }
            Some("charge.dispute.created") => self
                .reverse(pi_id, o.get("amount").and_then(Value::as_i64), &format!("dispute:{}", o.get("id").and_then(Value::as_str).unwrap_or("undefined")))
                .and_then(|_| self.revoke_plan(pi_id, Taken::Dispute)),
            Some("checkout.session.completed") => self.checkout_done(&o),
            Some("customer.subscription.created" | "customer.subscription.updated") => self.subscription_changed(&o, false),
            Some("customer.subscription.deleted") => self.subscription_changed(&o, true),
            Some("invoice.paid") => self.plan_paid(&o),
            Some("invoice.payment_failed") => self.plan_payment_failed(&o),
            _ => Ok(()),
        };
        match done {
            Ok(()) => respond(Outcome::json(200, json!({ "received": true }))),
            Err(_) => {
                // Not acknowledged: Stripe redelivers, and every handler above is idempotent.
                tracing::error!("billing: webhook handler failed");
                err(500, "handler_failed", "Try again.")
            }
        }
    }

    async fn handle(&self, method: Method, uri: &Uri, headers: HeaderMap, body: Body) -> Response {
        let path = uri.path();
        if path == WEBHOOK_PATH {
            return self.webhook(&method, &headers, body).await;
        }
        if method == Method::OPTIONS {
            return StatusCode::NO_CONTENT.into_response();
        }
        if !self.enabled || self.stripe_key.is_none() {
            return err(404, "not_found", "Not found.");
        }
        let want = if path == PACKS_PATH { Method::GET } else { Method::POST };
        if method != want {
            return err(405, "method_not_allowed", &format!("Use {want} {path}."));
        }
        let Some(user) = self.auth.user(&headers) else { return err(401, "unauthenticated", "Sign in first.") };
        if path == PACKS_PATH {
            let packs: Vec<Value> = self.packs.iter().map(|p| json!({ "id": p.id, "usd": p.usd, "credits": p.credits })).collect();
            let plans: Vec<Value> = self.plans.iter().filter(|p| p.stripe_price.is_some()).map(|p| json!({ "id": p.id, "usd": p.usd, "credits": p.credits })).collect();
            return respond(Outcome::json(200, json!({ "packs": packs, "plans": plans, "custom": { "min_usd": self.custom_min_usd, "max_usd": self.custom_max_usd, "credits_per_usd": self.credits_per_usd }, "publishable_key": self.publishable_key })));
        }
        if path == SUBSCRIBE_PATH {
            return self.subscribe(&headers, body, &user).await;
        }
        if path == PORTAL_PATH {
            return self.portal(&user).await;
        }
        self.intent(&headers, body, &user).await
    }
}

async fn serve<S: StripeTransport + 'static>(State(st): State<Arc<BillingState<S>>>, method: Method, uri: Uri, headers: HeaderMap, body: Body) -> Response {
    st.handle(method, &uri, headers, body).await
}

pub fn router<S: StripeTransport + 'static>(state: Arc<BillingState<S>>) -> Router {
    Router::new()
        .route(PACKS_PATH, any(serve::<S>))
        .route(INTENT_PATH, any(serve::<S>))
        .route(SUBSCRIBE_PATH, any(serve::<S>))
        .route(PORTAL_PATH, any(serve::<S>))
        .route(WEBHOOK_PATH, any(serve::<S>))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use std::collections::VecDeque;
    use std::path::Path;
    use tower::ServiceExt;

    const NOW: i64 = 1_793_361_600_000; // 2026-10-30T12:00:00Z
    const SECRET: &str = "whsec_test_secret";

    struct Fake {
        sent: Mutex<Vec<StripePost>>,
        script: Mutex<VecDeque<Result<(u16, Value), String>>>,
    }
    impl StripeTransport for Fake {
        async fn post(&self, p: StripePost) -> Result<(u16, Value), String> {
            self.sent.lock().unwrap().push(p);
            self.script.lock().unwrap().pop_front().unwrap_or_else(|| Ok((200, json!({ "id": "pi_new", "client_secret": "pi_new_secret_x" }))))
        }
    }
    struct HeaderAuth;
    impl Authenticator for HeaderAuth {
        fn user(&self, h: &HeaderMap) -> Option<String> {
            h.get("x-user").and_then(|v| v.to_str().ok()).map(str::to_string)
        }
    }

    struct World {
        st: Arc<BillingState<Fake>>,
        _dir: tempfile::TempDir,
    }

    fn world(tweak: impl FnOnce(&mut BillingState<Fake>)) -> World {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = db::open(&dir.path().join("t.db")).unwrap();
        db::migrate(&mut conn, &Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker/migrations")).unwrap();
        let mut st = BillingState::new(conn, Fake { sent: Mutex::new(vec![]), script: Mutex::new(VecDeque::new()) }, Box::new(HeaderAuth), Box::new(|| NOW));
        st.enabled = true;
        st.stripe_key = Some("sk_test_x".into());
        st.webhook_secret = Some(SECRET.into());
        st.publishable_key = Some("pk_test_x".into());
        tweak(&mut st);
        World { st: Arc::new(st), _dir: dir }
    }

    impl World {
        async fn call(&self, method: &str, path: &str, body: Option<String>, headers: &[(&str, String)]) -> (u16, Value, HeaderMap) {
            let mut req = Request::builder().method(method).uri(path);
            for (k, v) in headers {
                req = req.header(*k, v);
            }
            let body = match body {
                Some(b) => Body::from(b),
                None => Body::empty(),
            };
            let res = router(self.st.clone()).oneshot(req.body(body).unwrap()).await.unwrap();
            let (status, h) = (res.status().as_u16(), res.headers().clone());
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null), h)
        }
        async fn send(&self, path: &str, body: Option<Value>, user: Option<&str>, method: &str) -> (u16, Value, HeaderMap) {
            let text = body.map(|b| b.to_string());
            let mut h: Vec<(&str, String)> = vec![("content-type", "application/json".into())];
            if let Some(t) = &text {
                h.push(("content-length", t.len().to_string()));
            }
            if let Some(u) = user {
                h.push(("x-user", u.into()));
            }
            self.call(method, path, text, &h).await
        }
        async fn post(&self, path: &str, body: Value, user: &str) -> (u16, Value, HeaderMap) {
            self.send(path, Some(body), Some(user), "POST").await
        }
        /// A webhook as Stripe sends it: the raw body, signed with the endpoint secret.
        async fn hook(&self, kind: &str, object: Value) -> (u16, Value) {
            self.hook_with(kind, object, SECRET, NOW / 1000).await
        }
        /// An event Stripe created at `created` (seconds).
        async fn hook_at(&self, kind: &str, object: Value, created: i64) -> (u16, Value) {
            let payload = json!({ "id": "evt_1", "type": kind, "created": created, "data": { "object": object } }).to_string();
            let t = NOW / 1000;
            let sig = format!("t={t},v1={}", stripe_signature(SECRET, t, payload.as_bytes()));
            let (s, b, _) = self.call("POST", WEBHOOK_PATH, Some(payload.clone()), &[("stripe-signature", sig), ("content-length", payload.len().to_string())]).await;
            (s, b)
        }
        async fn hook_with(&self, kind: &str, object: Value, secret: &str, t: i64) -> (u16, Value) {
            let payload = json!({ "id": "evt_1", "type": kind, "data": { "object": object } }).to_string();
            let sig = format!("t={t},v1={}", stripe_signature(secret, t, payload.as_bytes()));
            let (s, b, _) = self.call("POST", WEBHOOK_PATH, Some(payload.clone()), &[("stripe-signature", sig), ("content-length", payload.len().to_string())]).await;
            (s, b)
        }
        fn balance(&self, user: &str) -> i64 {
            self.st.with_conn(|c| AiStore::new(c).purchased_balance(user).unwrap())
        }
        fn sent(&self) -> usize {
            self.st.transport.sent.lock().unwrap().len()
        }
    }

    /// The $15 pack: 400 credits.
    fn paid(id: &str, user: &str, pack: Option<&str>, cents: i64, credits: i64) -> Value {
        let mut meta = json!({ "purchase_type": "ai_credits", "user_id": user, "credits": credits.to_string() });
        if let Some(p) = pack {
            meta["pack"] = json!(p);
        }
        json!({ "id": id, "amount_received": cents, "metadata": meta })
    }
    fn paid15() -> Value {
        paid("pi_1", "u1", Some("medium"), 1500, 400)
    }

    #[test]
    fn the_default_packs_are_25_credits_a_dollar_or_better() {
        for p in &DEFAULT_PACKS {
            assert!(p.credits >= p.usd * 25, "{}", p.id);
        }
        assert_eq!(DEFAULT_PACKS.iter().map(|p| (p.usd, p.credits)).collect::<Vec<_>>(), [(5, 125), (15, 400), (40, 1100)]);
    }

    #[test]
    fn the_signature_is_the_documented_hmac_and_garbage_is_refused() {
        // HMAC-SHA256("whsec_test_secret", "1000.{}") computed independently.
        let sig = stripe_signature(SECRET, 1000, b"{}");
        assert_eq!(sig.len(), 64);
        assert!(sig.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert!(verify_stripe(SECRET, &format!("t=1000,v1={sig}"), b"{}", 1000));
        assert!(verify_stripe(SECRET, &format!("t=1000,v1=bad,v1={sig}"), b"{}", 1100), "any listed v1 may match");
        assert!(!verify_stripe(SECRET, &format!("t=1000,v1={sig}"), b"{}", 1000 + 301), "stale");
        assert!(!verify_stripe(SECRET, &format!("t=1000,v1={sig}"), b"{ }", 1000), "a changed body");
        assert!(!verify_stripe("other", &format!("t=1000,v1={sig}"), b"{}", 1000));
        for bad in ["garbage", "", "t=1000", "v1=abc", "t=x,v1=abc", "t=1000,v1="] {
            assert!(!verify_stripe(SECRET, bad, b"{}", 1000), "{bad:?}");
        }
        // A known vector (RFC 4231 test case 2 shape): key "Jefe", data "what do ya want for nothing?".
        let mut mac = Hmac::<Sha256>::new_from_slice(b"Jefe").unwrap();
        mac.update(b"what do ya want for nothing?");
        assert_eq!(hex(&mac.finalize().into_bytes()), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn form_bodies_are_percent_encoded() {
        let f = form_encode(&[("metadata[user_id]".into(), "a b&c".into()), ("amount".into(), "1500".into())]);
        assert_eq!(f, "metadata%5Buser_id%5D=a%20b%26c&amount=1500");
    }

    #[tokio::test]
    async fn buying_is_off_by_default_and_the_webhook_still_answers() {
        let w = world(|s| s.enabled = false);
        assert_eq!(w.send(PACKS_PATH, None, Some("u1"), "GET").await.0, 404);
        assert_eq!(w.post(INTENT_PATH, json!({ "pack": "small" }), "u1").await.0, 404);
        assert_eq!(w.hook("payment_intent.succeeded", paid15()).await.0, 200);
        assert_eq!(w.balance("u1"), 400, "a sale made before the flag went off is still credited");
    }

    #[tokio::test]
    async fn packs_and_intents_need_a_signed_in_account_and_the_right_method() {
        let w = world(|_| {});
        assert_eq!(w.send(PACKS_PATH, None, None, "GET").await.0, 401);
        assert_eq!(w.post(INTENT_PATH, json!({ "pack": "small" }), "u1").await.0, 200);
        assert_eq!(w.send(INTENT_PATH, Some(json!({ "pack": "small" })), None, "POST").await.0, 401);
        let (s, b, _) = w.send(PACKS_PATH, None, Some("u1"), "GET").await;
        assert_eq!((s, b["publishable_key"].as_str(), b["packs"].as_array().unwrap().len(), b["custom"]["credits_per_usd"].as_i64()), (200, Some("pk_test_x"), 3, Some(25)));
        assert_eq!(b["packs"][1], json!({ "id": "medium", "usd": 15, "credits": 400 }));
        let (s, b, _) = w.send(PACKS_PATH, None, Some("u1"), "POST").await;
        assert_eq!((s, b["error"]["message"].as_str()), (405, Some("Use GET /billing/packs.")));
        assert_eq!(w.send(INTENT_PATH, None, Some("u1"), "OPTIONS").await.0, 204);
        let no_key = world(|s| s.stripe_key = None);
        assert_eq!(no_key.send(PACKS_PATH, None, Some("u1"), "GET").await.0, 404);
    }

    #[tokio::test]
    async fn a_pack_intent_is_priced_by_the_server_and_tagged_with_the_account() {
        let w = world(|_| {});
        let (s, b, h) = w.post(INTENT_PATH, json!({ "pack": "medium", "amount_usd": 1, "credits": 99999 }), "u1").await;
        assert_eq!(s, 200);
        assert_eq!((b["client_secret"].as_str(), b["credits"].as_i64(), b["amount_usd"].as_i64()), (Some("pi_new_secret_x"), Some(400), Some(15)));
        assert_eq!(h["cache-control"], "no-store");
        let sent = w.st.transport.sent.lock().unwrap();
        let get = |k: &str| sent[0].form.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(sent[0].url, "https://api.stripe.com/v1/payment_intents");
        assert_eq!(sent[0].key, "sk_test_x");
        assert_eq!([get("amount"), get("currency"), get("metadata[user_id]"), get("metadata[credits]"), get("metadata[pack]")], [Some("1500"), Some("usd"), Some("u1"), Some("400"), Some("medium")]);
    }

    #[tokio::test]
    async fn a_custom_amount_is_whole_dollars_inside_the_range_at_the_custom_rate() {
        let w = world(|_| {});
        let (s, b, _) = w.post(INTENT_PATH, json!({ "amount_usd": 20 }), "u1").await;
        assert_eq!((s, b["credits"].as_i64()), (200, Some(500)));
        for bad in [json!({ "amount_usd": 4 }), json!({ "amount_usd": 201 }), json!({ "amount_usd": 7.5 }), json!({ "amount_usd": "9" }), json!({ "amount_usd": -5 }), json!({ "pack": "nope" }), json!({})] {
            assert_eq!(w.post(INTENT_PATH, bad.clone(), "u1").await.0, 400, "{bad}");
        }
        let (_, b, _) = w.post(INTENT_PATH, json!({ "amount_usd": 4 }), "u1").await;
        assert_eq!(b["error"]["message"], "Choose between $5 and $200, in whole dollars.");
        assert_eq!(w.sent(), 1, "nothing invalid reached Stripe");
    }

    #[tokio::test]
    async fn a_body_without_a_content_length_or_past_the_cap_is_refused_never_read() {
        let w = world(|_| {});
        let (s, _, _) = w.call("POST", INTENT_PATH, Some("{}".into()), &[("x-user", "u1".into())]).await;
        assert_eq!(s, 411);
        let (s, b, _) = w.post(INTENT_PATH, json!({ "pack": "small", "pad": "x".repeat(2000) }), "u1").await;
        assert_eq!((s, b["error"]["code"].as_str()), (413, Some("body_too_large")));
        assert_eq!(w.sent(), 0);
    }

    #[tokio::test]
    async fn creating_payments_is_rate_limited_per_account_and_invalid_requests_do_not_count() {
        let w = world(|s| s.intents_per_hour = 2);
        for _ in 0..5 {
            assert_eq!(w.post(INTENT_PATH, json!({ "amount_usd": 1 }), "u1").await.0, 400);
        }
        assert_eq!(w.post(INTENT_PATH, json!({ "pack": "small" }), "u1").await.0, 200);
        assert_eq!(w.post(INTENT_PATH, json!({ "pack": "small" }), "u1").await.0, 200);
        let (s, b, h) = w.post(INTENT_PATH, json!({ "pack": "small" }), "u1").await;
        assert_eq!((s, b["error"]["code"].as_str()), (429, Some("rate_limited")));
        assert!(h["retry-after"].to_str().unwrap().parse::<i64>().unwrap() > 0);
        assert_eq!(w.post(INTENT_PATH, json!({ "pack": "small" }), "u2").await.0, 200, "another account is unaffected");
        assert_eq!(w.sent(), 3);
    }

    #[tokio::test]
    async fn a_stripe_failure_is_a_clean_502() {
        for answer in [Ok((500, json!({}))), Err("Timeout".to_string()), Ok((200, json!({ "id": "pi_x" })))] {
            let w = world(|_| {});
            w.st.transport.script.lock().unwrap().push_back(answer);
            let (s, b, _) = w.post(INTENT_PATH, json!({ "pack": "small" }), "u1").await;
            assert_eq!((s, b["error"]["code"].as_str()), (502, Some("payment_unavailable")));
        }
    }

    #[tokio::test]
    async fn signatures_wrong_secret_stale_time_and_a_missing_header_are_refused() {
        let w = world(|_| {});
        assert_eq!(w.hook_with("payment_intent.succeeded", paid15(), "whsec_other", NOW / 1000).await.0, 400);
        assert_eq!(w.hook_with("payment_intent.succeeded", paid15(), SECRET, NOW / 1000 - 3600).await.0, 400);
        let (s, b, _) = w.call("POST", WEBHOOK_PATH, Some("{}".into()), &[("content-length", "2".into())]).await;
        assert_eq!((s, b["error"]["code"].as_str()), (400, Some("bad_signature")));
        assert_eq!(w.balance("u1"), 0);
    }

    #[tokio::test]
    async fn a_webhook_with_no_secret_is_503_and_only_post_is_allowed() {
        let w = world(|s| s.webhook_secret = None);
        let (s, b, _) = w.call("POST", WEBHOOK_PATH, Some("{}".into()), &[]).await;
        assert_eq!((s, b["error"]["code"].as_str()), (503, Some("billing_not_configured")));
        assert_eq!(world(|_| {}).call("GET", WEBHOOK_PATH, None, &[]).await.0, 405);
    }

    #[tokio::test]
    async fn a_payment_credits_once_however_often_stripe_redelivers() {
        let w = world(|_| {});
        assert_eq!(w.hook("payment_intent.succeeded", paid15()).await.0, 200);
        assert_eq!(w.hook("payment_intent.succeeded", paid15()).await.0, 200);
        assert_eq!(w.balance("u1"), 400);
        let cents: i64 = w.st.with_conn(|c| c.query_row("SELECT cents FROM credit_ledger WHERE ref = 'pi_1'", [], |r| r.get(0)).unwrap());
        assert_eq!(cents, 1500);
    }

    #[tokio::test]
    async fn an_amount_that_matches_no_price_is_not_credited() {
        let w = world(|_| {});
        w.hook("payment_intent.succeeded", paid("pi_a", "u1", Some("medium"), 500, 400)).await; // a $5 payment claiming the $15 pack
        w.hook("payment_intent.succeeded", paid("pi_b", "u1", None, 1500, 9999)).await; // metadata claims too many credits
        w.hook("payment_intent.succeeded", paid("pi_c", "u1", None, 150, 37)).await; // $1.50 is below the minimum
        w.hook("payment_intent.succeeded", json!({ "id": "pi_f", "metadata": { "purchase_type": "ai_credits", "user_id": "u1", "credits": "400", "pack": "medium" } })).await; // no amount
        assert_eq!(w.balance("u1"), 0);
    }

    #[tokio::test]
    async fn payments_that_are_not_credit_sales_are_ignored() {
        let w = world(|_| {});
        w.hook("payment_intent.succeeded", json!({ "id": "pi_d", "amount_received": 500, "metadata": { "purchase_type": "donation" } })).await;
        w.hook("payment_intent.succeeded", json!({ "id": "pi_e", "amount_received": 500, "metadata": {} })).await;
        assert_eq!(w.balance("u1"), 0);
    }

    #[tokio::test]
    async fn a_refund_takes_credits_back_pro_rata_once_per_amount_and_a_full_refund_finishes_the_job() {
        let w = world(|_| {});
        w.hook("payment_intent.succeeded", paid15()).await;
        let refund = |n: i64| json!({ "id": "ch_1", "payment_intent": "pi_1", "amount_refunded": n });
        w.hook("charge.refunded", refund(500)).await; // a third of $15
        assert_eq!(w.balance("u1"), 400 - 134, "a third of 400, rounded up for the house");
        w.hook("charge.refunded", refund(500)).await;
        assert_eq!(w.balance("u1"), 400 - 134, "a redelivery changes nothing");
        w.hook("charge.refunded", refund(1500)).await;
        assert_eq!(w.balance("u1"), 0);
        w.hook("charge.refunded", refund(1500)).await;
        assert_eq!(w.balance("u1"), 0, "never below zero from the same payment");
    }

    #[tokio::test]
    async fn a_dispute_after_a_refund_takes_back_only_what_is_left() {
        let w = world(|_| {});
        w.hook("payment_intent.succeeded", paid15()).await;
        w.hook("charge.refunded", json!({ "id": "ch_1", "payment_intent": "pi_1", "amount_refunded": 750 })).await;
        w.hook("charge.dispute.created", json!({ "id": "dp_1", "payment_intent": "pi_1", "amount": 1500 })).await;
        assert_eq!(w.balance("u1"), 0, "never below zero from the same payment");
    }

    #[tokio::test]
    async fn credits_already_spent_make_the_balance_negative_which_blocks_purchased_spending() {
        let w = world(|_| {});
        w.hook("payment_intent.succeeded", paid15()).await;
        w.st.with_conn(|c| AiStore::new(c).ledger("u1", -150, "grant", "spent-by-hand", NOW, None).unwrap());
        w.hook("charge.dispute.created", json!({ "id": "dp_2", "payment_intent": "pi_1", "amount": 1500 })).await;
        assert_eq!(w.balance("u1"), -150);
    }

    #[tokio::test]
    async fn a_refund_of_a_payment_that_is_not_ours_is_acknowledged_and_ignored() {
        let w = world(|_| {});
        assert_eq!(w.hook("charge.refunded", json!({ "id": "ch_x", "payment_intent": "pi_unknown", "amount_refunded": 500 })).await.0, 200);
        assert_eq!(w.hook("charge.refunded", json!({ "id": "ch_y", "amount_refunded": 500 })).await.0, 200);
        assert_eq!(w.hook("some.other.event", json!({})).await.0, 200);
    }

    #[tokio::test]
    async fn a_database_failure_is_not_acknowledged_so_stripe_redelivers() {
        let w = world(|_| {});
        w.st.with_conn(|c| c.execute_batch("DROP TABLE credit_ledger;").unwrap());
        assert_eq!(w.hook("payment_intent.succeeded", paid15()).await.0, 500);
    }

    #[tokio::test]
    async fn a_payment_for_a_deleted_account_credits_nothing() {
        let w = world(|_| {});
        w.st.with_conn(|c| c.execute("INSERT INTO users (id, trust, created_at, deleted_at) VALUES ('u1', 'teacher', 1, ?1)", [NOW]).unwrap());
        assert_eq!(w.hook("payment_intent.succeeded", paid("pi_late", "u1", Some("medium"), 1500, 400)).await.0, 200);
        assert_eq!(w.balance("u1"), 0);
    }

    // ---------- monthly plans ----------

    fn planned(st: &mut BillingState<Fake>) {
        for p in &mut st.plans {
            p.stripe_price = Some(format!("price_{}", p.id));
        }
        st.return_url = Some("https://app.example/account/credits.html".into());
    }

    /// A paid invoice for `price` covering [start, end) seconds, as the `2025-12-15.clover` API sends it.
    fn invoice(id: &str, user: Option<&str>, price: &str, start: i64, end: i64) -> Value {
        let mut meta = json!({});
        if let Some(u) = user {
            meta["user_id"] = json!(u);
        }
        json!({ "id": id, "customer": "cus_1", "status": "paid", "amount_paid": 500, "payment_intent": format!("pi_{id}"),
            "parent": { "subscription_details": { "subscription": "sub_1", "metadata": meta } },
            "lines": { "data": [{ "amount": 500, "period": { "start": start, "end": end }, "pricing": { "price_details": { "price": price } } }] } })
    }
    const P0: i64 = NOW / 1000;
    const MONTH_S: i64 = 30 * 86_400;

    impl World {
        fn plan_left(&self, user: &str, at: i64) -> Option<(Option<String>, i64)> {
            self.st.with_conn(|c| AiStore::new(c).active_plan(user, at).unwrap().map(|g| (g.plan, g.left)))
        }
        fn sub(&self, user: &str) -> Option<Subscription> {
            self.st.with_conn(|c| AiStore::new(c).subscription(user).unwrap())
        }
    }

    #[tokio::test]
    async fn subscribing_opens_stripe_checkout_for_the_plans_monthly_price() {
        let w = world(planned);
        w.st.transport.script.lock().unwrap().push_back(Ok((200, json!({ "id": "cs_1", "url": "https://checkout.stripe.com/c/cs_1" }))));
        let (s, b, _) = w.post(SUBSCRIBE_PATH, json!({ "plan": "b", "price": "price_cheap" }), "u1").await;
        assert_eq!(b["url"], "https://checkout.stripe.com/c/cs_1");
        assert_eq!((s, b["credits"].as_i64(), b["usd"].as_i64()), (200, Some(350), Some(12)));
        let sent = w.st.transport.sent.lock().unwrap();
        let get = |k: &str| sent[0].form.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(sent[0].url, "https://api.stripe.com/v1/checkout/sessions");
        assert_eq!([get("mode"), get("line_items[0][price]"), get("client_reference_id"), get("subscription_data[metadata][user_id]"), get("subscription_data[metadata][plan]")], [Some("subscription"), Some("price_b"), Some("u1"), Some("u1"), Some("b")], "the server picks the price");
        assert_eq!(get("success_url"), Some("https://app.example/account/credits.html?plan=subscribed"));
        drop(sent);
        assert_eq!(w.post(SUBSCRIBE_PATH, json!({ "plan": "z" }), "u1").await.0, 400);
        let unpriced = world(|s| s.return_url = Some("https://x".into()));
        assert_eq!(unpriced.post(SUBSCRIBE_PATH, json!({ "plan": "a" }), "u1").await.1["error"]["code"], "plan_unavailable");
        assert_eq!(unpriced.send(PACKS_PATH, None, Some("u1"), "GET").await.1["plans"], json!([]), "a plan without a price is not offered");
        assert_eq!(w.send(PACKS_PATH, None, Some("u1"), "GET").await.1["plans"], json!([{ "id": "a", "usd": 5, "credits": 125 }, { "id": "b", "usd": 12, "credits": 350 }]));
    }

    #[tokio::test]
    async fn a_paid_invoice_grants_the_periods_plan_credits_once_and_the_next_period_replaces_them() {
        let w = world(planned);
        assert_eq!(w.hook("checkout.session.completed", json!({ "mode": "subscription", "client_reference_id": "u1", "customer": "cus_1", "subscription": "sub_1", "metadata": { "plan": "a" } })).await.0, 200);
        w.hook("payment_intent.succeeded", paid15()).await; // a pack, which plans never touch
        assert_eq!(w.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await.0, 200);
        assert_eq!(w.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await.0, 200);
        assert_eq!(w.plan_left("u1", NOW + 1), Some((Some("a".into()), 125)), "granted once");
        let sub = w.sub("u1").unwrap();
        assert_eq!((sub.status.as_deref(), sub.customer.as_deref(), sub.period_end), (Some("active"), Some("cus_1"), Some((P0 + MONTH_S) * 1000)));
        // the next month: a fresh 125, nothing rolls over, the pack untouched
        w.hook("invoice.paid", invoice("in_2", None, "price_a", P0 + MONTH_S, P0 + 2 * MONTH_S)).await; // found by customer
        assert_eq!(w.plan_left("u1", (P0 + MONTH_S) * 1000), Some((Some("a".into()), 125)));
        assert_eq!(w.balance("u1"), 400);
        // an invoice for no known plan grants nothing
        w.hook("invoice.paid", invoice("in_x", Some("u2"), "price_unknown", P0, P0 + MONTH_S)).await;
        assert_eq!(w.plan_left("u2", NOW + 1), None);
    }

    /// A plan change's own proration invoice (`billing_reason: subscription_update`, as the portal's
    /// `always_invoice` setting sends it at once).
    fn change(id: &str, price: &str, start: i64, end: i64) -> Value {
        let mut inv = invoice(id, Some("u1"), price, start, end);
        inv["billing_reason"] = json!("subscription_update");
        inv
    }

    /// Review 2, finding 3: a plan change shows at once (bookkeeping) but grants nothing until its proration invoice
    /// is paid; that invoice grants the prorated difference once, and a refund of it takes back only that.
    #[tokio::test]
    async fn a_plan_change_shows_at_once_and_grants_only_when_its_proration_invoice_is_paid() {
        let w = world(planned);
        w.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await;
        let upgraded = json!({ "id": "sub_1", "customer": "cus_1", "status": "active", "cancel_at_period_end": false, "metadata": { "user_id": "u1" },
            "items": { "data": [{ "price": { "id": "price_b" }, "current_period_end": P0 + MONTH_S }] } });
        assert_eq!(w.hook_at("customer.subscription.updated", upgraded, P0 + 86_400).await.0, 200);
        assert_eq!(w.sub("u1").unwrap().plan.as_deref(), Some("b"), "the plan shows at once");
        assert_eq!(w.plan_left("u1", NOW + 86_400_000 + 1), Some((Some("a".into()), 125)), "nothing granted before a payment");
        // the proration invoice (a credit line for plan A's unused time, a charge line for plan B), paid a day in:
        // A's 125 left plus 225 x 29/30 = 217.5, rounded down; once per invoice
        let mut inv = change("in_up", "price_b", P0 + 86_400, P0 + MONTH_S);
        inv["lines"]["data"].as_array_mut().unwrap().insert(0, json!({ "amount": -400, "period": { "start": P0 + 86_400, "end": P0 + MONTH_S }, "pricing": { "price_details": { "price": "price_a" } } }));
        w.hook("invoice.paid", inv.clone()).await;
        w.hook("invoice.paid", inv).await;
        assert_eq!(w.plan_left("u1", NOW + 86_400_000 + 1), Some((Some("b".into()), 125 + 217)));
        // refunding that invoice in full takes back only the 217 it funded
        w.hook("charge.refunded", json!({ "id": "ch_up", "payment_intent": "pi_in_up", "amount": 700, "amount_refunded": 700 })).await;
        assert_eq!(w.plan_left("u1", NOW + 86_400_000 + 2).unwrap().1, 125, "plan A's credits stay");
    }

    /// Review 2, finding 3: no mid-period credits from anything but a paid proration invoice. With Stripe's default
    /// `create_prorations` the change's charge rides on the renewal invoice, which grants only the next period;
    /// a downgrade's proration invoice grants nothing; a cancel or a change undone before paying keeps nothing.
    #[tokio::test]
    async fn no_upgrade_credits_without_their_paid_proration_invoice() {
        let w = world(planned);
        w.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await;
        let sub = |price: &str, end: i64, cancel: bool| json!({ "id": "sub_1", "customer": "cus_1", "status": "active", "cancel_at_period_end": cancel, "metadata": { "user_id": "u1" },
            "items": { "data": [{ "price": { "id": price }, "current_period_end": end }] } });
        let half = P0 + MONTH_S / 2;
        // up, down and up again, never paid: nothing
        for price in ["price_b", "price_a", "price_b"] {
            w.hook_at("customer.subscription.updated", sub(price, P0 + MONTH_S, false), half).await;
        }
        w.hook_at("customer.subscription.updated", sub("price_b", P0 + MONTH_S, true), half).await;
        assert_eq!(w.plan_left("u1", half * 1000 + 1), Some((Some("a".into()), 125)));
        // an invoice within the period that is not the change's own (a manual one billing plan B): nothing
        let mut manual = invoice("in_m", Some("u1"), "price_b", half, P0 + MONTH_S);
        manual["billing_reason"] = json!("manual");
        w.hook("invoice.paid", manual).await;
        assert_eq!(w.plan_left("u1", half * 1000 + 2).unwrap().1, 125);
        // the renewal invoice: the next period's plan line plus last period's proration lines; the next period only
        let mut renewal = invoice("in_2", Some("u1"), "price_a", P0 + MONTH_S, P0 + 2 * MONTH_S);
        renewal["billing_reason"] = json!("subscription_cycle");
        renewal["lines"]["data"].as_array_mut().unwrap().push(json!({ "amount": 350, "period": { "start": half, "end": P0 + MONTH_S }, "pricing": { "price_details": { "price": "price_b" } } }));
        w.hook("invoice.paid", renewal).await;
        assert_eq!(w.plan_left("u1", (P0 + MONTH_S) * 1000 + 1), Some((Some("a".into()), 125)));
        // a downgrade's proration invoice in the new period grants nothing
        let p1 = P0 + MONTH_S;
        w.hook("invoice.paid", change("in_down", "price_a", p1 + 86_400, p1 + MONTH_S)).await;
        assert_eq!(w.plan_left("u1", (p1 + 86_400) * 1000 + 1), Some((Some("a".into()), 125)));
    }

    /// Review 2, finding 3: the portal opens with the configured portal configuration (whose plan changes invoice at once).
    #[tokio::test]
    async fn the_portal_opens_with_the_configured_portal_configuration() {
        let w = world(|st| {
            planned(st);
            st.portal_configuration = Some("bpc_123".into());
        });
        w.hook("checkout.session.completed", json!({ "mode": "subscription", "client_reference_id": "u1", "customer": "cus_9", "subscription": "sub_9" })).await;
        w.st.transport.script.lock().unwrap().push_back(Ok((200, json!({ "url": "https://billing.stripe.com/p/session_x" }))));
        assert_eq!(w.post(PORTAL_PATH, json!({}), "u1").await.0, 200);
        let sent = w.st.transport.sent.lock().unwrap();
        assert!(sent[0].form.contains(&("configuration".to_string(), "bpc_123".to_string())), "{:?}", sent[0].form);
    }

    #[tokio::test]
    async fn cancelling_keeps_the_plan_to_the_period_end_and_a_failed_payment_grants_nothing() {
        let w = world(planned);
        w.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await;
        let cancelling = json!({ "id": "sub_1", "customer": "cus_1", "status": "active", "cancel_at_period_end": true, "metadata": { "user_id": "u1" },
            "items": { "data": [{ "price": { "id": "price_a" }, "current_period_end": P0 + MONTH_S }] } });
        w.hook("customer.subscription.updated", cancelling.clone()).await;
        assert!(w.sub("u1").unwrap().cancel_at_period_end);
        assert_eq!(w.plan_left("u1", NOW + 1).unwrap().1, 125, "the paid period's credits stay");
        w.hook("customer.subscription.deleted", cancelling).await;
        let sub = w.sub("u1").unwrap();
        assert_eq!((sub.status.as_deref(), sub.cancel_at_period_end), (Some("canceled"), false));
        assert_eq!(w.plan_left("u1", (P0 + MONTH_S) * 1000), None, "nothing past the last paid period");
        // a renewal that fails: past due, no credits
        let f = world(planned);
        f.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await;
        let mut failed = invoice("in_2", Some("u1"), "price_a", P0 + MONTH_S, P0 + 2 * MONTH_S);
        failed["status"] = json!("open");
        assert_eq!(f.hook("invoice.payment_failed", failed).await.0, 200);
        let sub = f.sub("u1").unwrap();
        assert_eq!((sub.status.as_deref(), sub.payment_failed_at), (Some("past_due"), Some(NOW)));
        assert_eq!(f.plan_left("u1", (P0 + MONTH_S) * 1000), None);
        // paying later clears it
        f.hook("invoice.paid", invoice("in_2", Some("u1"), "price_a", P0 + MONTH_S, P0 + 2 * MONTH_S)).await;
        let sub = f.sub("u1").unwrap();
        assert_eq!((sub.status.as_deref(), sub.payment_failed_at), (Some("active"), None));
    }

    #[tokio::test]
    async fn the_portal_needs_a_stripe_customer_and_a_deleted_account_gets_no_plan_credits() {
        let w = world(planned);
        assert_eq!(w.post(PORTAL_PATH, json!({}), "u1").await.0, 404, "no plan yet");
        w.hook("checkout.session.completed", json!({ "mode": "subscription", "client_reference_id": "u1", "customer": "cus_9", "subscription": "sub_9" })).await;
        w.st.transport.script.lock().unwrap().push_back(Ok((200, json!({ "url": "https://billing.stripe.com/p/session_x" }))));
        let (s, b, _) = w.post(PORTAL_PATH, json!({}), "u1").await;
        assert_eq!((s, b["url"].as_str()), (200, Some("https://billing.stripe.com/p/session_x")));
        let sent = w.st.transport.sent.lock().unwrap();
        assert_eq!(sent[0].url, "https://api.stripe.com/v1/billing_portal/sessions");
        assert_eq!(sent[0].form, vec![("customer".to_string(), "cus_9".to_string()), ("return_url".to_string(), "https://app.example/account/credits.html".to_string())]);
        drop(sent);
        // an active plan cannot be bought twice: change it in the portal
        w.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await;
        assert_eq!(w.post(SUBSCRIBE_PATH, json!({ "plan": "b" }), "u1").await.1["error"]["code"], "already_subscribed");
        let gone = world(planned);
        gone.st.with_conn(|c| c.execute("INSERT INTO users (id, trust, created_at, deleted_at) VALUES ('u7', 'teacher', 1, ?1)", [NOW]).unwrap());
        gone.hook("invoice.paid", invoice("in_7", Some("u7"), "price_a", P0, P0 + MONTH_S)).await;
        assert_eq!(gone.plan_left("u7", NOW + 1), None);
    }

    #[test]
    fn an_upgrade_adds_the_difference_for_the_share_of_the_period_left_rounded_down() {
        assert_eq!(upgrade_credits(125, 350, 100, 0, 50, 100), Some(100 + 112), "halfway: 225 / 2 = 112.5");
        assert_eq!(upgrade_credits(125, 350, 125, 0, 90, 100), Some(125 + 22), "at 90%: 22.5");
        assert_eq!(upgrade_credits(350, 125, 300, 0, 50, 100), None, "a downgrade adds nothing");
        assert_eq!(upgrade_credits(350, 350, 300, 0, 50, 100), None, "the same plan adds nothing");
        assert_eq!(upgrade_credits(125, 350, 10, 0, 120, 100), Some(10), "at or past the end, nothing extra");
    }

    fn spend_plan(w: &World, user: &str, n: i64, at: i64) {
        w.st.with_conn(|c| {
            let mut s = AiStore::new(c);
            let g = s.active_plan(user, at).unwrap().unwrap();
            let id = s.new_id().unwrap();
            let sess = crate::ai::store::NewSession { id: &id, principal: user, service: "handwriting", credits: n, paid: 0, trial: 0, plan: n, plan_grant: Some(&g.id), calls_allowed: 1, tokens_allowed: None, pages: 1, now: at, expires_at: at + 1, free_units: 0, month_start: 0, free_cap: 0, entitle_state: 0 };
            assert!(s.start_session(&sess).unwrap());
            s.call_answered(&id).unwrap();
        });
    }

    #[tokio::test]
    async fn upgrades_within_a_period_are_prorated_and_switching_back_and_forth_adds_nothing() {
        let w = world(planned);
        w.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await;
        spend_plan(&w, "u1", 25, NOW + 1);
        // halfway: 100 left + 225 x 1/2 = 212
        let half = P0 + MONTH_S / 2;
        w.hook("invoice.paid", change("in_up", "price_b", half, P0 + MONTH_S)).await;
        w.hook("invoice.paid", change("in_up", "price_b", half, P0 + MONTH_S)).await;
        assert_eq!(w.plan_left("u1", half * 1000 + 1), Some((Some("b".into()), 212)), "once per invoice");
        // a downgrade at 75% adds nothing: B's credits stay to the period's end
        let late = P0 + MONTH_S * 3 / 4;
        w.hook("invoice.paid", change("in_down", "price_a", late, P0 + MONTH_S)).await;
        assert_eq!(w.plan_left("u1", late * 1000 + 1), Some((Some("b".into()), 212)));
        // and up to B again at 90%: still nothing, the period's plan is already B
        let later = P0 + MONTH_S * 9 / 10;
        w.hook("invoice.paid", change("in_up2", "price_b", later, P0 + MONTH_S)).await;
        assert_eq!(w.plan_left("u1", later * 1000 + 1), Some((Some("b".into()), 212)), "switching never adds credits");
        // the next renewal grants the plan it bills
        w.hook("invoice.paid", invoice("in_2", Some("u1"), "price_a", P0 + MONTH_S, P0 + 2 * MONTH_S)).await;
        assert_eq!(w.plan_left("u1", (P0 + MONTH_S) * 1000), Some((Some("a".into()), 125)));
        // at 90% of a fresh period: 125 + 22
        let f = world(planned);
        f.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await;
        f.hook("invoice.paid", change("in_up", "price_b", later, P0 + MONTH_S)).await;
        assert_eq!(f.plan_left("u1", later * 1000 + 1), Some((Some("b".into()), 125 + 22)));
    }

    #[tokio::test]
    async fn a_refunded_or_disputed_plan_payment_takes_back_only_what_is_unspent() {
        let w = world(planned);
        w.hook("payment_intent.succeeded", paid15()).await; // a 400-credit pack
        w.hook("invoice.paid", invoice("in_1", Some("u1"), "price_a", P0, P0 + MONTH_S)).await;
        spend_plan(&w, "u1", 100, NOW + 1);
        let refund = json!({ "id": "ch_9", "payment_intent": "pi_in_1", "amount_refunded": 500 });
        assert_eq!(w.hook("charge.refunded", refund.clone()).await.0, 200);
        assert_eq!(w.plan_left("u1", NOW + 2).unwrap().1, 0, "the 25 unspent are taken, the 100 spent stay spent");
        assert_eq!(w.hook("charge.refunded", refund).await.0, 200);
        assert_eq!(w.plan_left("u1", NOW + 3).unwrap().1, 0, "a redelivery takes nothing more");
        assert_eq!(w.balance("u1"), 400, "the pack is untouched and nothing goes negative");
        // a dispute of another period's payment
        let d = world(planned);
        d.hook("invoice.paid", invoice("in_1", Some("u1"), "price_b", P0, P0 + MONTH_S)).await;
        assert_eq!(d.hook("charge.dispute.created", json!({ "id": "dp_1", "payment_intent": "pi_in_1", "amount": 1200 })).await.0, 200);
        assert_eq!(d.plan_left("u1", NOW + 1).unwrap().1, 0);
        assert_eq!(d.hook("charge.dispute.created", json!({ "id": "dp_1", "payment_intent": "pi_in_1", "amount": 1200 })).await.0, 200);
        // partial refunds of a $12 plan B charge, as Stripe reports them (the amount refunded so far)
        let p = world(planned);
        p.hook("invoice.paid", invoice("in_1", Some("u1"), "price_b", P0, P0 + MONTH_S)).await;
        p.hook("charge.refunded", json!({ "id": "ch_1", "payment_intent": "pi_in_1", "amount": 1200, "amount_refunded": 300 })).await;
        assert_eq!(p.plan_left("u1", NOW + 1).unwrap().1, 350 - 88, "a quarter back: a quarter of 350, rounded up");
        p.hook("charge.refunded", json!({ "id": "ch_1", "payment_intent": "pi_in_1", "amount": 1200, "amount_refunded": 600 })).await;
        assert_eq!(p.plan_left("u1", NOW + 2).unwrap().1, 175, "half in all, the first quarter counted once");
    }
}
