//! SQLite side of the AI relay (port of worker/src/ai/store.ts): usage rows, the credit ledger and service
//! sessions. Every statement is the Worker's own; a D1 `batch([...])` is one transaction here.
use rusqlite::{Connection, OptionalExtension, Transaction, params};

pub const USAGE_KEEP_MS: i64 = 90 * super::credits::DAY_MS;

/// One answered model call, as booked for the quota and for pricing.
pub struct Usage<'a> {
    pub kind: &'a str, // "chat" | "import_page"
    pub in_tokens: f64,
    pub out_tokens: f64,
    /// US dollars the call cost, as the upstream bills it (OpenRouter `usage.cost`; CheaperInference `billing.billed_cost_usd`). The `neurons` column is the retired Workers AI unit and is always written as 0.
    pub cost_usd: f64,
    /// The credit session the call ran in, which links a cost to its service.
    pub session: Option<&'a str>,
}

pub struct NewSession<'a> {
    pub id: &'a str,
    pub principal: &'a str,
    pub service: &'a str,
    /// The credits charged: `trial + plan + paid`.
    pub credits: i64,
    /// The part of `credits` the purchased packs pay (the ledger balance).
    pub paid: i64,
    /// The part the first-month credits pay.
    pub trial: i64,
    /// The part the plan period `plan_grant` pays.
    pub plan: i64,
    pub plan_grant: Option<&'a str>,
    pub calls_allowed: i64,
    pub pages: i64,
    pub now: i64,
    pub expires_at: i64,
    /// The part the monthly free tier pays (import pages, or 1 free redraw), within `free_cap`
    /// for this service since `month_start`.
    pub free_units: i64,
    pub month_start: i64,
    pub free_cap: i64,
}

/// A credit grant that expires, as the balance shows it.
#[derive(Debug, PartialEq, Clone)]
pub struct Grant {
    pub id: String,
    pub plan: Option<String>,
    pub credits: i64,
    pub left: i64,
    pub starts_at: i64,
    pub expires_at: i64,
}

/// The account's monthly plan as Stripe last reported it.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct Subscription {
    pub customer: Option<String>,
    pub subscription: Option<String>,
    pub plan: Option<String>,
    pub status: Option<String>,
    pub period_end: Option<i64>,
    pub cancel_at_period_end: bool,
    pub payment_failed_at: Option<i64>,
}

/// A session counts against its buckets unless it was given back or expired with no answered call.
const COUNTS: &str = "refunded_at IS NULL AND NOT (calls_ok = 0 AND expires_at < ?NOW)";

/// What a redraw's outcome report did (`report_outcome`).
#[derive(Debug, PartialEq)]
pub enum Reported {
    /// Not this principal's session, not a redraw, past its report window, or already reported.
    Refused,
    /// Recorded; nothing given back (a fit, or a no fit over the refund limit).
    Kept,
    /// Recorded and given back: the purchased part refunded, the free units returned.
    Refunded { credits: i64 },
}

#[derive(Debug, PartialEq)]
pub struct ServiceCost {
    pub service: String,
    pub sessions: i64,
    pub usd: f64,
    pub avg_usd: f64,
    pub calls: i64,
}

/// A result above this lives in the blob store instead of the job row.
pub const RESULT_D1_MAX: usize = 256 * 1024;

#[derive(Debug, PartialEq)]
pub struct JobRow {
    pub id: String,
    pub principal: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub status: String, // queued | running | done | failed
    pub pages_total: i64,
    pub pages_done: i64,
    pub hint: Option<String>,
    pub error: Option<String>,
    pub result: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Purchase {
    pub principal: String,
    pub credits: i64,
    pub cents: i64,
}

pub struct AiStore<'a> {
    conn: &'a mut Connection,
}

impl<'a> AiStore<'a> {
    pub fn new(conn: &'a mut Connection) -> Self {
        Self { conn }
    }

    #[cfg(test)]
    pub fn exec_for_test(&self, sql: &str) {
        self.conn.execute_batch(sql).unwrap();
    }

    /// 32 random hex characters, from SQLite's own source of randomness.
    pub fn new_id(&self) -> rusqlite::Result<String> {
        self.conn.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
    }

    pub fn record(&self, principal: &str, u: &Usage, now: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO ai_usage (id, principal, at, kind, in_tokens, out_tokens, neurons, cost_usd, session)
             VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, 0, ?6, ?7)",
            params![principal, now, u.kind, u.in_tokens.floor().max(0.0) as i64, u.out_tokens.floor().max(0.0) as i64, u.cost_usd.max(0.0), u.session],
        )?;
        Ok(())
    }

    /// Chat turns one principal made since `since`.
    pub fn chat_turns_since(&self, principal: &str, since: i64) -> rusqlite::Result<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM ai_usage WHERE principal = ?1 AND at >= ?2 AND kind = 'chat'", params![principal, since], |r| r.get(0))
    }

    /// US dollars spent since `since` (one key pays for every account): the daily budget guard.
    pub fn cost_since(&self, since: i64) -> rusqlite::Result<f64> {
        self.conn.query_row("SELECT COALESCE(SUM(cost_usd), 0) FROM ai_usage WHERE at >= ?1", [since], |r| r.get(0))
    }

    /// What each service has cost per session since `since`: the measurement that prices credits.
    pub fn cost_by_service(&self, since: i64) -> rusqlite::Result<Vec<ServiceCost>> {
        let mut st = self.conn.prepare(
            "SELECT s.service, COUNT(DISTINCT s.id), COALESCE(SUM(u.cost_usd), 0), COUNT(u.id)
               FROM ai_sessions s JOIN ai_usage u ON u.session = s.id WHERE u.at >= ?1 GROUP BY s.service ORDER BY s.service",
        )?;
        st.query_map([since], |r| {
            let (sessions, usd): (i64, f64) = (r.get(1)?, r.get(2)?);
            Ok(ServiceCost { service: r.get(0)?, sessions, usd, avg_usd: if sessions > 0 { usd / sessions as f64 } else { 0.0 }, calls: r.get(3)? })
        })?
        .collect()
    }

    /// Gives a new account its first-month credits once: `credits` for `days` from its creation.
    /// An account with a grant already (an existing one got 40 at the migration) is left alone.
    pub fn ensure_trial(&self, principal: &str, credits: i64, days: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO credit_grants (id, principal, kind, credits, starts_at, expires_at, ref)
             SELECT lower(hex(randomblob(16))), id, 'trial', ?2, created_at, created_at + ?3 * 86400000, id FROM users WHERE id = ?1 AND deleted_at IS NULL",
            params![principal, credits, days],
        )?;
        Ok(())
    }

    /// The first-month credits, while they last (None once expired or for an account with none).
    pub fn trial(&self, principal: &str, now: i64) -> rusqlite::Result<Option<Grant>> {
        let g: Option<(String, i64, i64, i64)> = self
            .conn
            .query_row(
                "SELECT id, credits, starts_at, expires_at FROM credit_grants WHERE principal = ?1 AND kind = 'trial' AND starts_at <= ?2 AND expires_at > ?2",
                params![principal, now],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((id, credits, starts_at, expires_at)) = g else { return Ok(None) };
        let used: i64 = self.conn.query_row(
            &format!("SELECT COALESCE(SUM(trial_credits), 0) FROM ai_sessions WHERE principal = ?1 AND {}", COUNTS.replace("?NOW", "?2")),
            params![principal, now],
            |r| r.get(0),
        )?;
        Ok(Some(Grant { id, plan: None, credits, left: (credits - used).max(0), starts_at, expires_at }))
    }

    /// The plan period paying now: the latest that has started and not ended.
    pub fn active_plan(&self, principal: &str, now: i64) -> rusqlite::Result<Option<Grant>> {
        let g: Option<(String, Option<String>, i64, i64, i64)> = self
            .conn
            .query_row(
                "SELECT id, plan, credits, starts_at, expires_at FROM credit_grants WHERE principal = ?1 AND kind = 'plan' AND starts_at <= ?2 AND expires_at > ?2 ORDER BY starts_at DESC LIMIT 1",
                params![principal, now],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((id, plan, credits, starts_at, expires_at)) = g else { return Ok(None) };
        let used: i64 = self.conn.query_row(
            &format!("SELECT COALESCE(SUM(plan_credits), 0) FROM ai_sessions WHERE plan_grant = ?1 AND {}", COUNTS.replace("?NOW", "?2")),
            params![id, now],
            |r| r.get(0),
        )?;
        Ok(Some(Grant { id, plan, credits, left: (credits - used).max(0), starts_at, expires_at }))
    }

    /// Grants one paid plan period once per invoice (`reference`): `credits` until `expires_at`, the
    /// billing period's end. A newer grant ends the older ones where it starts, so plan credits never
    /// roll over. `payment` is the invoice's PaymentIntent (for a later refund or dispute). False when
    /// the invoice was granted already.
    pub fn grant_plan(&mut self, principal: &str, reference: &str, plan: &str, credits: i64, starts_at: i64, expires_at: i64, payment: Option<&str>) -> rusqlite::Result<bool> {
        let tx: Transaction = self.conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "INSERT OR IGNORE INTO credit_grants (id, principal, kind, credits, starts_at, expires_at, ref, plan, period, payment) VALUES (lower(hex(randomblob(16))), ?1, 'plan', ?2, ?3, ?4, ?5, ?6, ?4, ?7)",
            params![principal, credits.max(0), starts_at, expires_at, reference, plan, payment],
        )?;
        if n == 1 {
            tx.execute(
                "UPDATE credit_grants SET expires_at = ?2 WHERE principal = ?1 AND kind = 'plan' AND ref != ?3 AND starts_at <= ?2 AND expires_at > ?2",
                params![principal, starts_at, reference],
            )?;
        }
        tx.commit()?;
        Ok(n == 1)
    }

    /// True when the invoice was granted already (a redelivered `invoice.paid`).
    pub fn plan_granted(&self, reference: &str) -> rusqlite::Result<bool> {
        Ok(self.conn.query_row("SELECT 1 FROM credit_grants WHERE kind = 'plan' AND ref = ?1", [reference], |_| Ok(())).optional()?.is_some())
    }

    /// When the billing period ending at `period` began for this account (its first plan grant).
    pub fn period_start(&self, principal: &str, period: i64) -> rusqlite::Result<Option<i64>> {
        self.conn.query_row("SELECT MIN(starts_at) FROM credit_grants WHERE principal = ?1 AND kind = 'plan' AND period = ?2", params![principal, period], |r| r.get(0))
    }

    /// A refund or dispute of a plan payment (`payment`, its PaymentIntent): takes back what is still
    /// unspent of that billing period, never what was spent (so never below zero). Idempotent: once
    /// nothing is left, a second event takes nothing. Returns the credits taken, None when `payment`
    /// paid no plan.
    pub fn revoke_plan_payment(&mut self, payment: &str, now: i64) -> rusqlite::Result<Option<i64>> {
        let g: Option<(String, i64)> = self
            .conn
            .query_row("SELECT principal, period FROM credit_grants WHERE kind = 'plan' AND payment = ?1", [payment], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((principal, period)) = g else { return Ok(None) };
        // the period's grant paying now (an upgrade's grant carries the period's remainder)
        let Some(active) = self.active_plan(&principal, now)? else { return Ok(Some(0)) };
        let same: bool = self.conn.query_row("SELECT period = ?2 FROM credit_grants WHERE id = ?1", params![active.id, period], |r| r.get(0))?;
        if !same || active.left == 0 {
            return Ok(Some(0));
        }
        self.conn.execute("UPDATE credit_grants SET credits = credits - ?2 WHERE id = ?1", params![active.id, active.left])?;
        Ok(Some(active.left))
    }

    /// A shipped figure request entitles this account to redraw that figure free: matched by the
    /// question's id or the crop's SHA-256 (the same picture on another device).
    pub fn figure_entitled(&self, principal: &str, question: Option<&str>, crop_sha256: Option<&str>) -> rusqlite::Result<bool> {
        if question.is_none() && crop_sha256.is_none() {
            return Ok(false);
        }
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM figure_entitlements WHERE principal = ?1 AND ((?2 IS NOT NULL AND question_id = ?2) OR (?3 IS NOT NULL AND crop_sha256 = ?3)) LIMIT 1",
                params![principal, question, crop_sha256],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn subscription(&self, principal: &str) -> rusqlite::Result<Option<Subscription>> {
        self.conn
            .query_row(
                "SELECT customer, subscription, plan, status, period_end, cancel_at_period_end, payment_failed_at FROM subscriptions WHERE principal = ?1",
                [principal],
                |r| Ok(Subscription { customer: r.get(0)?, subscription: r.get(1)?, plan: r.get(2)?, status: r.get(3)?, period_end: r.get(4)?, cancel_at_period_end: r.get::<_, i64>(5)? != 0, payment_failed_at: r.get(6)? }),
            )
            .optional()
    }

    /// The account a Stripe customer or subscription belongs to, as an earlier event recorded it.
    pub fn subscriber(&self, customer: Option<&str>, subscription: Option<&str>) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT principal FROM subscriptions WHERE (?1 IS NOT NULL AND customer = ?1) OR (?2 IS NOT NULL AND subscription = ?2) LIMIT 1",
                params![customer, subscription],
                |r| r.get(0),
            )
            .optional()
    }

    /// Records what Stripe says of the account's plan; a field left None keeps what was there.
    pub fn save_subscription(&self, principal: &str, s: &Subscription, now: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO subscriptions (principal, customer, subscription, plan, status, period_end, cancel_at_period_end, payment_failed_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (principal) DO UPDATE SET
               customer = COALESCE(excluded.customer, customer), subscription = COALESCE(excluded.subscription, subscription),
               plan = COALESCE(excluded.plan, plan), status = COALESCE(excluded.status, status), period_end = COALESCE(excluded.period_end, period_end),
               cancel_at_period_end = excluded.cancel_at_period_end, payment_failed_at = excluded.payment_failed_at, updated_at = excluded.updated_at",
            params![principal, s.customer, s.subscription, s.plan, s.status, s.period_end, s.cancel_at_period_end as i64, s.payment_failed_at, now],
        )?;
        Ok(())
    }

    /// Monthly free-tier units one service has used since `month_start`. A refunded session, and an
    /// expired one with no answered call, gives its units back.
    pub fn free_units_used(&self, principal: &str, service: &str, month_start: i64, now: i64) -> rusqlite::Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(SUM(free_units), 0) FROM ai_sessions WHERE principal = ?1 AND service = ?2 AND created_at >= ?3 AND refunded_at IS NULL AND NOT (calls_ok = 0 AND expires_at < ?4)",
            params![principal, service, month_start, now],
            |r| r.get(0),
        )
    }

    /// Redraw sessions given back since `since` (the refund limit counts these).
    pub fn refunds_since(&self, principal: &str, since: i64) -> rusqlite::Result<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM ai_sessions WHERE principal = ?1 AND refunded_at >= ?2", params![principal, since], |r| r.get(0))
    }

    /// The service a session was opened for (the model it runs on follows it).
    pub fn session_service(&self, id: &str) -> rusqlite::Result<Option<String>> {
        self.conn.query_row("SELECT service FROM ai_sessions WHERE id = ?1", [id], |r| r.get(0)).optional()
    }

    /// Records a redraw session's outcome once, and closes the session (no further model call).
    /// `give_back`: a no fit or failure under the refund limit refunds the purchased part (once:
    /// the ledger's `refund` row for the session id is unique) and returns the free units.
    /// Only the principal's own redraw session, before `window_ends` past its creation.
    pub fn report_outcome(&mut self, id: &str, principal: &str, outcome: &str, give_back: bool, now: i64, window_ms: i64) -> rusqlite::Result<Reported> {
        let tx: Transaction = self.conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "UPDATE ai_sessions SET outcome = ?3, calls_allowed = calls_used, refunded_at = CASE WHEN ?4 THEN ?5 ELSE NULL END
             WHERE id = ?1 AND principal = ?2 AND outcome IS NULL AND service IN ('figure', 'figure_strong') AND created_at + ?6 >= ?5",
            params![id, principal, outcome, give_back, now, window_ms],
        )?;
        if n != 1 {
            tx.commit()?;
            return Ok(Reported::Refused);
        }
        let result = if give_back {
            let paid: i64 = tx.query_row("SELECT paid_credits FROM ai_sessions WHERE id = ?1", [id], |r| r.get(0))?;
            if paid > 0 {
                tx.execute(
                    "INSERT OR IGNORE INTO credit_ledger (id, principal, delta, kind, ref, at) VALUES (lower(hex(randomblob(16))), ?1, ?2, 'refund', ?3, ?4)",
                    params![principal, paid, id, now],
                )?;
            }
            Reported::Refunded { credits: paid }
        } else {
            Reported::Kept
        };
        tx.commit()?;
        Ok(result)
    }

    /// Purchased credits: the sum of the ledger. Negative after a refund or dispute took back spent credits.
    pub fn purchased_balance(&self, principal: &str) -> rusqlite::Result<i64> {
        self.conn.query_row("SELECT COALESCE(SUM(delta), 0) FROM credit_ledger WHERE principal = ?1", [principal], |r| r.get(0))
    }

    /// Adds a ledger row once; false when (kind, ref) is already there (a replayed Stripe event).
    pub fn ledger(&self, principal: &str, delta: i64, kind: &str, reference: &str, now: i64, cents: Option<i64>) -> rusqlite::Result<bool> {
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO credit_ledger (id, principal, delta, kind, ref, at, cents) VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, ?6)",
            params![principal, delta, kind, reference, now, cents],
        )?;
        Ok(n == 1)
    }

    /// The purchase a payment id credited, or None if it is not one of ours.
    pub fn purchase(&self, reference: &str) -> rusqlite::Result<Option<Purchase>> {
        let row: Option<(String, i64, Option<i64>)> = self
            .conn
            .query_row("SELECT principal, delta, cents FROM credit_ledger WHERE kind = 'purchase' AND ref = ?1", [reference], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        Ok(row.and_then(|(principal, credits, cents)| cents.filter(|c| *c != 0).map(|cents| Purchase { principal, credits, cents })))
    }

    /// True once the account has been deleted. An id with no account row is not "deleted".
    pub fn account_deleted(&self, user_id: &str) -> rusqlite::Result<bool> {
        Ok(self.conn.query_row("SELECT 1 FROM users WHERE id = ?1 AND deleted_at IS NOT NULL", [user_id], |_| Ok(())).optional()?.is_some())
    }

    /// Credits already taken back for a payment (reversal refs start with `<payment id>#`).
    pub fn reversed_for(&self, prefix: &str) -> rusqlite::Result<i64> {
        self.conn.query_row(
            "SELECT COALESCE(-SUM(delta), 0) FROM credit_ledger WHERE kind = 'reversal' AND substr(ref, 1, ?2) = ?1",
            params![prefix, prefix.chars().count() as i64],
            |r| r.get(0),
        )
    }

    /// Gives back the purchased part of sessions that expired without an answered call. Idempotent per session.
    pub fn refund_expired(&self, principal: &str, now: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO credit_ledger (id, principal, delta, kind, ref, at)
             SELECT lower(hex(randomblob(16))), principal, paid_credits, 'refund', id, ?2 FROM ai_sessions
             WHERE principal = ?1 AND paid_credits > 0 AND calls_ok = 0 AND expires_at < ?2",
            params![principal, now],
        )?;
        Ok(())
    }

    /// Charges and opens a session atomically. The session row goes in only if every bucket it draws on
    /// still holds that much (the monthly free tier, the first-month credits, the plan period, the
    /// ledger), and the ledger spend is written only if that row exists, in one transaction.
    pub fn start_session(&mut self, s: &NewSession) -> rusqlite::Result<bool> {
        let tx: Transaction = self.conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let inserted = tx.execute(
            "INSERT INTO ai_sessions (id, principal, service, credits, paid_credits, calls_allowed, calls_used, calls_ok, pages, created_at, expires_at, free_units, trial_credits, plan_credits, plan_grant)
             SELECT ?1, ?2, ?3, ?4, ?11, ?5, 0, 0, ?6, ?7, ?8, ?12, ?9, ?10, ?15
             WHERE (?11 = 0 OR (SELECT COALESCE(SUM(delta), 0) FROM credit_ledger WHERE principal = ?2) >= ?11)
               AND (?12 = 0 OR (SELECT COALESCE(SUM(free_units), 0) FROM ai_sessions WHERE principal = ?2 AND service = ?3 AND created_at >= ?13 AND refunded_at IS NULL AND NOT (calls_ok = 0 AND expires_at < ?7)) + ?12 <= ?14)
               AND (?9 = 0 OR COALESCE((SELECT credits FROM credit_grants WHERE principal = ?2 AND kind = 'trial' AND starts_at <= ?7 AND expires_at > ?7), 0)
                     - (SELECT COALESCE(SUM(trial_credits), 0) FROM ai_sessions WHERE principal = ?2 AND refunded_at IS NULL AND NOT (calls_ok = 0 AND expires_at < ?7)) >= ?9)
               AND (?10 = 0 OR COALESCE((SELECT credits FROM credit_grants WHERE id = ?15 AND principal = ?2 AND kind = 'plan' AND starts_at <= ?7 AND expires_at > ?7), 0)
                     - (SELECT COALESCE(SUM(plan_credits), 0) FROM ai_sessions WHERE plan_grant = ?15 AND refunded_at IS NULL AND NOT (calls_ok = 0 AND expires_at < ?7)) >= ?10)",
            params![s.id, s.principal, s.service, s.credits, s.calls_allowed, s.pages, s.now, s.expires_at, s.trial, s.plan, s.paid, s.free_units, s.month_start, s.free_cap, s.plan_grant],
        )?;
        tx.execute(
            "INSERT INTO credit_ledger (id, principal, delta, kind, ref, at)
             SELECT lower(hex(randomblob(16))), ?2, -?3, 'spend', ?1, ?4 WHERE ?3 > 0 AND EXISTS (SELECT 1 FROM ai_sessions WHERE id = ?1)",
            params![s.id, s.principal, s.paid, s.now],
        )?;
        tx.commit()?;
        Ok(inserted == 1)
    }

    /// A service creation retried with the same operation id reuses its existing session.
    /// Only pricing/session metadata is read; prompts and model replies are never persisted.
    pub fn operation_session(&self, id: &str, principal: &str) -> rusqlite::Result<Option<serde_json::Value>> {
        self.conn.query_row(
            "SELECT service,pages,credits,paid_credits,calls_allowed,expires_at,free_units FROM ai_sessions WHERE id=?1 AND principal=?2",
            params![id,principal], |r| Ok(serde_json::json!({"service":r.get::<_,String>(0)?,"pages":r.get::<_,i64>(1)?,"credits":r.get::<_,i64>(2)?,"paid":r.get::<_,i64>(3)?,"calls":r.get::<_,i64>(4)?,"expires_at":r.get::<_,i64>(5)?,"free_units":r.get::<_,i64>(6)?}))
        ).optional()
    }

    /// Takes one model call from the session's budget; false when it is not this principal's, expired or used up.
    pub fn take_call(&self, id: &str, principal: &str, now: i64) -> rusqlite::Result<bool> {
        let n = self.conn.execute(
            "UPDATE ai_sessions SET calls_used = calls_used + 1 WHERE id = ?1 AND principal = ?2 AND expires_at > ?3 AND calls_used < calls_allowed",
            params![id, principal, now],
        )?;
        Ok(n == 1)
    }

    pub fn call_answered(&self, id: &str) -> rusqlite::Result<()> {
        self.conn.execute("UPDATE ai_sessions SET calls_ok = calls_ok + 1 WHERE id = ?1", [id])?;
        Ok(())
    }
    pub fn jobs_since(&self, principal: &str, since: i64) -> rusqlite::Result<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM ai_jobs WHERE principal = ?1 AND created_at >= ?2", params![principal, since], |r| r.get(0))
    }

    pub fn create_job(&self, id: &str, principal: &str, pages_total: i64, hint: &str, now: i64) -> rusqlite::Result<()> {
        let hint = if hint.is_empty() { None } else { Some(hint) };
        self.conn.execute(
            "INSERT INTO ai_jobs (id, principal, created_at, updated_at, status, pages_total, pages_done, hint) VALUES (?1, ?2, ?3, ?3, 'queued', ?4, 0, ?5)",
            params![id, principal, now, pages_total, hint],
        )?;
        Ok(())
    }

    /// A job, only for the principal that made it: anyone else gets the same None as for a missing id.
    pub fn job(&self, id: &str, principal: &str) -> rusqlite::Result<Option<JobRow>> {
        self.conn
            .query_row(
                "SELECT id, principal, created_at, updated_at, status, pages_total, pages_done, hint, error, result FROM ai_jobs WHERE id = ?1 AND principal = ?2",
                params![id, principal],
                |r| {
                    Ok(JobRow {
                        id: r.get(0)?,
                        principal: r.get(1)?,
                        created_at: r.get(2)?,
                        updated_at: r.get(3)?,
                        status: r.get(4)?,
                        pages_total: r.get(5)?,
                        pages_done: r.get(6)?,
                        hint: r.get(7)?,
                        error: r.get(8)?,
                        result: r.get(9)?,
                    })
                },
            )
            .optional()
    }

    pub fn progress(&self, id: &str, status: &str, pages_done: i64, result: Option<&str>, error: Option<&str>, now: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "UPDATE ai_jobs SET status = ?2, pages_done = ?3, result = ?4, error = ?5, updated_at = ?6 WHERE id = ?1",
            params![id, status, pages_done, result, error, now],
        )?;
        Ok(())
    }

    /// Drops expired jobs, usage and sessions past their retention; returns the expired job ids so the caller
    /// can delete their blob results (`ai/jobs/<id>/result.json`).
    pub fn prune(&self, now: i64, job_ttl_ms: i64) -> rusqlite::Result<Vec<String>> {
        let cutoff = now - job_ttl_ms;
        let ids = self.conn.prepare("SELECT id FROM ai_jobs WHERE created_at < ?1")?.query_map([cutoff], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        self.conn.execute("DELETE FROM ai_jobs WHERE created_at < ?1", [cutoff])?;
        self.conn.execute("DELETE FROM ai_usage WHERE at < ?1", [now - USAGE_KEEP_MS])?;
        self.conn.execute("DELETE FROM ai_sessions WHERE created_at < ?1", [now - USAGE_KEEP_MS])?;
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use std::path::Path;

    const MON: i64 = 1_792_972_800_000;

    fn conn() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        db::migrate(&mut c, &Path::new(env!("CARGO_MANIFEST_DIR")).join("../worker/migrations")).unwrap();
        // u1 has plenty of first-month credits, so a session's unpaid part always has a payer
        give_trial(&c, "u1", 1000, 0, 1_000_000 * 86_400_000);
        c
    }

    fn give_trial(c: &Connection, who: &str, credits: i64, from: i64, to: i64) {
        c.execute("INSERT INTO credit_grants (id, principal, kind, credits, starts_at, expires_at, ref) VALUES (lower(hex(randomblob(16))), ?1, 'trial', ?2, ?3, ?4, ?1)", params![who, credits, from, to]).unwrap();
    }

    /// `paid` from the packs; the rest from the first-month credits.
    fn session<'a>(id: &'a str, credits: i64, paid: i64, now: i64) -> NewSession<'a> {
        NewSession { id, principal: "u1", service: "import", credits, paid, trial: credits - paid, plan: 0, plan_grant: None, calls_allowed: 3, pages: 1, now, expires_at: now + 3_600_000, free_units: 0, month_start: MON, free_cap: 0 }
    }

    #[test]
    fn the_first_month_credits_are_a_hard_cap_that_a_refused_session_leaves_untouched() {
        let mut c = conn();
        give_trial(&c, "t1", 10, MON, MON + 30 * 86_400_000);
        let mut s = AiStore::new(&mut c);
        let t = |id, credits, now| NewSession { principal: "t1", ..session(id, credits, 0, now) };
        assert!(s.start_session(&t("a", 6, MON)).unwrap());
        assert!(!s.start_session(&t("b", 6, MON + 1)).unwrap(), "6 + 6 > 10");
        assert!(s.start_session(&t("c", 4, MON + 2)).unwrap(), "6 + 4 = 10 fits exactly");
        assert_eq!(s.trial("t1", MON + 3).unwrap().unwrap().left, 0);
        assert_eq!(s.purchased_balance("t1").unwrap(), 0, "no spend row for first-month credits");
        assert!(!s.start_session(&t("d", 1, MON + 30 * 86_400_000)).unwrap(), "expired");
        assert_eq!(s.trial("t1", MON + 30 * 86_400_000).unwrap(), None);
    }

    #[test]
    fn a_new_account_gets_its_first_month_once_from_its_creation_and_an_old_grant_stands() {
        let mut c = conn();
        c.execute("INSERT INTO users (id, trust, created_at) VALUES ('new', 'teacher', ?1)", [MON]).unwrap();
        let s = AiStore::new(&mut c);
        s.ensure_trial("new", 40, 30).unwrap();
        s.ensure_trial("new", 40, 30).unwrap();
        let g = s.trial("new", MON + 1).unwrap().unwrap();
        assert_eq!((g.credits, g.left, g.expires_at), (40, 40, MON + 30 * 86_400_000));
        assert_eq!(s.trial("new", MON + 30 * 86_400_000).unwrap(), None, "30 days after creation it is gone");
        s.ensure_trial("nobody", 40, 30).unwrap();
        assert_eq!(s.trial("nobody", MON).unwrap(), None, "no account, no grant");
        s.ensure_trial("u1", 40, 30).unwrap();
        assert_eq!(s.trial("u1", MON).unwrap().unwrap().credits, 1000, "an existing grant is kept");
    }

    #[test]
    fn a_plan_period_pays_once_per_invoice_and_the_next_period_replaces_it() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let month = 30 * 86_400_000;
        assert!(s.grant_plan("u2", "in_1", "a", 125, MON, MON + month, None).unwrap());
        assert!(!s.grant_plan("u2", "in_1", "a", 125, MON, MON + month, None).unwrap(), "a redelivered invoice grants nothing");
        assert!(s.plan_granted("in_1").unwrap() && !s.plan_granted("in_9").unwrap());
        let g = s.active_plan("u2", MON + 5).unwrap().unwrap();
        assert_eq!((g.plan.as_deref(), g.credits, g.left), (Some("a"), 125, 125));
        let spend = NewSession { principal: "u2", trial: 0, plan: 100, plan_grant: Some(&g.id), ..session("p1", 100, 0, MON + 5) };
        assert!(s.start_session(&spend).unwrap());
        s.call_answered("p1").unwrap(); // used, so it keeps counting after the session ends
        assert_eq!(s.active_plan("u2", MON + 6).unwrap().unwrap().left, 25);
        let over = NewSession { principal: "u2", trial: 0, plan: 26, plan_grant: Some(&g.id), ..session("p2", 26, 0, MON + 6) };
        assert!(!s.start_session(&over).unwrap(), "26 > 25 left");
        // the next period: a fresh 350 (plan b), the old period's 25 do not roll over, packs untouched
        s.ledger("u2", 50, "purchase", "pi_9", MON, Some(200)).unwrap();
        assert!(s.grant_plan("u2", "in_2", "b", 350, MON + month, MON + 2 * month, None).unwrap());
        assert_eq!(s.active_plan("u2", MON + month - 1).unwrap().unwrap().left, 25, "the old period until its end");
        let next = s.active_plan("u2", MON + month).unwrap().unwrap();
        assert_eq!((next.plan.as_deref(), next.left), (Some("b"), 350));
        assert_eq!(s.purchased_balance("u2").unwrap(), 50);
        // a plan change mid-period: the new grant ends the old one where it starts
        assert!(s.grant_plan("u2", "in_3", "a", 125, MON + month + 10, MON + 2 * month, None).unwrap());
        assert_eq!(s.period_start("u2", MON + 2 * month).unwrap(), Some(MON + month), "the period began with its first grant");
        assert_eq!(s.active_plan("u2", MON + month + 11).unwrap().unwrap().plan.as_deref(), Some("a"));
        assert_eq!(s.active_plan("u2", MON + 2 * month).unwrap(), None, "no period past the last one paid");
    }

    #[test]
    fn a_refunded_plan_payment_takes_back_only_the_unspent_remainder_once() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        let end = MON + 30 * 86_400_000;
        s.grant_plan("u3", "in_a", "a", 125, MON, end, Some("pi_a")).unwrap();
        let g = s.active_plan("u3", MON + 1).unwrap().unwrap();
        let sess = NewSession { principal: "u3", trial: 0, plan: 100, plan_grant: Some(&g.id), ..session("x1", 100, 0, MON + 1) };
        assert!(s.start_session(&sess).unwrap());
        s.call_answered("x1").unwrap();
        s.ledger("u3", 50, "purchase", "pi_pack", MON, Some(200)).unwrap();
        assert_eq!(s.revoke_plan_payment("pi_a", MON + 2).unwrap(), Some(25), "the 25 unspent, not the 100 spent");
        assert_eq!(s.active_plan("u3", MON + 3).unwrap().unwrap().left, 0);
        assert_eq!(s.revoke_plan_payment("pi_a", MON + 4).unwrap(), Some(0), "a second event takes nothing");
        assert_eq!(s.purchased_balance("u3").unwrap(), 50, "packs untouched, nothing negative");
        assert_eq!(s.revoke_plan_payment("pi_other", MON + 4).unwrap(), None, "not a plan payment");
        // a later period is not touched by a refund of an earlier one
        s.grant_plan("u3", "in_b", "a", 125, end, end + 30 * 86_400_000, Some("pi_b")).unwrap();
        assert_eq!(s.revoke_plan_payment("pi_a", end + 1).unwrap(), Some(0));
        assert_eq!(s.active_plan("u3", end + 1).unwrap().unwrap().left, 125);
    }

    #[test]
    fn subscriptions_are_kept_per_account_and_found_by_customer_or_subscription() {
        let mut c = conn();
        let s = AiStore::new(&mut c);
        let sub = Subscription { customer: Some("cus_1".into()), subscription: Some("sub_1".into()), plan: Some("a".into()), status: Some("active".into()), period_end: Some(MON), ..Default::default() };
        s.save_subscription("u1", &sub, MON).unwrap();
        s.save_subscription("u1", &Subscription { status: Some("past_due".into()), payment_failed_at: Some(MON + 1), ..Default::default() }, MON + 1).unwrap();
        let got = s.subscription("u1").unwrap().unwrap();
        assert_eq!((got.customer.as_deref(), got.plan.as_deref(), got.status.as_deref(), got.payment_failed_at), (Some("cus_1"), Some("a"), Some("past_due"), Some(MON + 1)), "None keeps a field");
        assert_eq!(s.subscriber(Some("cus_1"), None).unwrap().as_deref(), Some("u1"));
        assert_eq!(s.subscriber(None, Some("sub_1")).unwrap().as_deref(), Some("u1"));
        assert_eq!(s.subscriber(Some("cus_x"), None).unwrap(), None);
        assert_eq!(s.subscription("u2").unwrap(), None);
    }

    #[test]
    fn a_paid_session_needs_the_balance_and_books_the_spend_in_the_same_step() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        assert!(!s.start_session(&session("a", 2, 2, MON)).unwrap(), "no balance yet");
        assert!(s.ledger("u1", 5, "purchase", "pi_1", MON, Some(125)).unwrap());
        assert!(!s.ledger("u1", 5, "purchase", "pi_1", MON, Some(125)).unwrap(), "a replayed event adds nothing");
        assert!(s.start_session(&session("a", 2, 2, MON)).unwrap());
        assert_eq!(s.purchased_balance("u1").unwrap(), 3);
        assert!(!s.start_session(&session("b", 4, 4, MON)).unwrap(), "4 > 3 left");
        assert_eq!(s.purchased_balance("u1").unwrap(), 3, "a refused session spends nothing");
    }

    #[test]
    fn an_expired_session_with_no_answer_is_refunded_once_and_gives_its_credits_back() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        s.ledger("u1", 5, "purchase", "pi_1", MON, Some(125)).unwrap();
        s.start_session(&session("a", 2, 2, MON)).unwrap();
        s.start_session(&session("free", 3, 0, MON)).unwrap();
        let later = MON + 2 * 3_600_000;
        s.refund_expired("u1", later).unwrap();
        s.refund_expired("u1", later).unwrap();
        assert_eq!(s.purchased_balance("u1").unwrap(), 5, "refunded exactly once");
        assert_eq!(s.trial("u1", later).unwrap().unwrap().left, 1000, "unanswered sessions no longer count");
        s.call_answered("free").unwrap();
        assert_eq!(s.trial("u1", later).unwrap().unwrap().left, 997, "an answered one does");
    }

    fn redraw<'a>(id: &'a str, credits: i64, paid: i64, free: i64, now: i64) -> NewSession<'a> {
        NewSession { service: "figure", free_units: free, free_cap: 3, ..session(id, credits, paid, now) }
    }

    #[test]
    fn the_monthly_free_cap_is_held_in_the_same_step_and_a_refund_gives_units_back() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        for id in ["a", "b", "c"] {
            assert!(s.start_session(&redraw(id, 0, 0, 1, MON)).unwrap());
        }
        assert!(!s.start_session(&redraw("d", 0, 0, 1, MON)).unwrap(), "a fourth free redraw is over the cap");
        assert_eq!(s.free_units_used("u1", "figure", MON, MON).unwrap(), 3);
        assert_eq!(s.free_units_used("u1", "import", MON, MON).unwrap(), 0, "per service");
        // a no fit gives the free redraw back, once; the session is closed
        assert_eq!(s.report_outcome("a", "u1", "no_fit", true, MON + 5, 3_600_000).unwrap(), Reported::Refunded { credits: 0 });
        assert_eq!(s.report_outcome("a", "u1", "no_fit", true, MON + 6, 3_600_000).unwrap(), Reported::Refused, "once");
        assert!(!s.take_call("a", "u1", MON + 7).unwrap(), "a reported session makes no more calls");
        assert_eq!(s.free_units_used("u1", "figure", MON, MON + 7).unwrap(), 2);
        assert!(s.start_session(&redraw("d", 0, 0, 1, MON + 8)).unwrap(), "the unit came back");
    }

    #[test]
    fn an_outcome_refunds_the_purchased_part_once_only_for_its_own_redraw_in_time() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        s.ledger("u1", 10, "purchase", "pi_1", MON, Some(100)).unwrap();
        assert!(s.start_session(&redraw("p", 2, 2, 0, MON)).unwrap());
        assert_eq!(s.purchased_balance("u1").unwrap(), 8);
        assert_eq!(s.report_outcome("p", "u2", "no_fit", true, MON + 1, 3_600_000).unwrap(), Reported::Refused, "not u2's");
        assert_eq!(s.report_outcome("p", "u1", "no_fit", true, MON + 3_600_001, 3_600_000).unwrap(), Reported::Refused, "past the window");
        assert_eq!(s.report_outcome("p", "u1", "failed", true, MON + 2, 3_600_000).unwrap(), Reported::Refunded { credits: 2 });
        assert_eq!(s.purchased_balance("u1").unwrap(), 10);
        // the expiry refund does not pay it back a second time
        s.refund_expired("u1", MON + 2 * 3_600_000).unwrap();
        assert_eq!(s.purchased_balance("u1").unwrap(), 10);
        assert_eq!(s.refunds_since("u1", MON).unwrap(), 1);
        // a fit is kept; an import session cannot report
        assert!(s.start_session(&redraw("f", 2, 2, 0, MON)).unwrap());
        assert_eq!(s.report_outcome("f", "u1", "fit", false, MON + 3, 3_600_000).unwrap(), Reported::Kept);
        assert_eq!(s.purchased_balance("u1").unwrap(), 8);
        assert!(s.start_session(&session("i", 1, 0, MON)).unwrap());
        assert_eq!(s.report_outcome("i", "u1", "no_fit", true, MON + 4, 3_600_000).unwrap(), Reported::Refused, "imports do not report");
        assert_eq!(s.session_service("f").unwrap().as_deref(), Some("figure"));
        assert_eq!(s.session_service("nope").unwrap(), None);
    }

    #[test]
    fn calls_are_taken_from_the_budget_only_by_the_owner_before_expiry() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        s.start_session(&session("a", 1, 0, MON)).unwrap();
        assert!(!s.take_call("a", "someone-else", MON).unwrap());
        for _ in 0..3 {
            assert!(s.take_call("a", "u1", MON).unwrap());
        }
        assert!(!s.take_call("a", "u1", MON).unwrap(), "budget of 3 used up");
        s.start_session(&session("b", 1, 0, MON)).unwrap();
        assert!(!s.take_call("b", "u1", MON + 3_600_000).unwrap(), "expired");
    }

    #[test]
    fn usage_rows_feed_the_daily_cap_the_hourly_cap_and_the_cost_report() {
        let mut c = conn();
        let mut s = AiStore::new(&mut c);
        s.start_session(&session("imp", 1, 0, MON)).unwrap();
        let mut fig = session("fig", 1, 0, MON);
        fig.service = "figure";
        s.start_session(&fig).unwrap();
        for _ in 0..3 {
            s.record("u1", &Usage { kind: "chat", in_tokens: 100.9, out_tokens: 20.0, cost_usd: 0.001, session: Some("imp") }, MON + 5).unwrap();
        }
        s.record("u1", &Usage { kind: "chat", in_tokens: 1.0, out_tokens: 1.0, cost_usd: 0.002, session: Some("fig") }, MON + 5).unwrap();
        s.record("u2", &Usage { kind: "import_page", in_tokens: 1.0, out_tokens: 1.0, cost_usd: -1.0, session: None }, MON + 5).unwrap();
        assert!((s.cost_since(MON).unwrap() - 0.005).abs() < 1e-9, "a negative cost is booked as zero");
        assert_eq!(s.cost_since(MON + 6).unwrap(), 0.0);
        assert_eq!(s.chat_turns_since("u1", MON).unwrap(), 4);
        assert_eq!(s.chat_turns_since("u2", MON).unwrap(), 0, "import pages are not chat turns");
        let r = s.cost_by_service(0).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].service.as_str(), r[0].sessions, r[0].calls), ("figure", 1, 1));
        assert_eq!((r[1].service.as_str(), r[1].sessions, r[1].calls), ("import", 1, 3));
        assert!((r[1].avg_usd - 0.003).abs() < 1e-9);
    }

    #[test]
    fn purchases_reversals_and_deleted_accounts_read_back() {
        let mut c = conn();
        c.execute("INSERT INTO users (id, trust, created_at, deleted_at) VALUES ('gone', 'basic', 1, 5), ('live', 'basic', 1, NULL)", []).unwrap();
        let s = AiStore::new(&mut c);
        s.ledger("u1", 25, "purchase", "pi_9", MON, Some(1000)).unwrap();
        s.ledger("u1", -5, "reversal", "pi_9#refund:200", MON, None).unwrap();
        s.ledger("u1", -3, "reversal", "pi_9#dispute:dp_1", MON, None).unwrap();
        s.ledger("u1", -1, "reversal", "pi_90#refund:1", MON, None).unwrap();
        assert_eq!(s.purchase("pi_9").unwrap(), Some(Purchase { principal: "u1".into(), credits: 25, cents: 1000 }));
        assert_eq!(s.purchase("pi_missing").unwrap(), None);
        assert_eq!(s.reversed_for("pi_9#").unwrap(), 8, "pi_90 is a different payment");
        assert!(!s.account_deleted("never-existed").unwrap());
        assert!(s.account_deleted("gone").unwrap());
        assert!(!s.account_deleted("live").unwrap());
    }

    #[test]
    fn a_job_is_private_to_its_owner_and_progress_is_stored() {
        let mut c = conn();
        let s = AiStore::new(&mut c);
        s.create_job("j1", "u1", 3, "Quiz 3", MON).unwrap();
        s.create_job("j2", "u1", 1, "", MON + 5).unwrap();
        let j = s.job("j1", "u1").unwrap().unwrap();
        assert_eq!((j.status.as_str(), j.pages_total, j.pages_done, j.hint.as_deref()), ("queued", 3, 0, Some("Quiz 3")));
        assert_eq!(s.job("j2", "u1").unwrap().unwrap().hint, None, "an empty hint is stored as NULL");
        assert_eq!(s.job("j1", "u2").unwrap(), None, "another user sees the same None as a missing job");
        assert_eq!(s.job("nope", "u1").unwrap(), None);
        s.progress("j1", "running", 2, Some("{\"pages\":[]}"), None, MON + 10).unwrap();
        s.progress("j2", "failed", 0, None, Some("No page could be read."), MON + 11).unwrap();
        let j = s.job("j1", "u1").unwrap().unwrap();
        assert_eq!((j.status.as_str(), j.pages_done, j.updated_at, j.result.as_deref()), ("running", 2, MON + 10, Some("{\"pages\":[]}")));
        assert_eq!(s.job("j2", "u1").unwrap().unwrap().error.as_deref(), Some("No page could be read."));
        assert_eq!(s.jobs_since("u1", MON).unwrap(), 2);
        assert_eq!(s.jobs_since("u1", MON + 1).unwrap(), 1);
        assert_eq!(s.jobs_since("u2", MON).unwrap(), 0);
        assert!(c_status_check_rejects(&s), "status is constrained to the four known values");
    }

    fn c_status_check_rejects(s: &AiStore) -> bool {
        s.create_job("j3", "u1", 1, "", MON).unwrap();
        s.progress("j3", "weird", 0, None, None, MON).is_err()
    }

    #[test]
    fn the_prune_drops_expired_jobs_and_old_usage_and_names_the_jobs() {
        let mut c = conn();
        let s = AiStore::new(&mut c);
        let ttl = 72 * 3_600_000;
        s.create_job("old", "u1", 1, "", MON).unwrap();
        s.record("u1", &Usage { kind: "chat", in_tokens: 1.0, out_tokens: 1.0, cost_usd: 0.001, session: None }, MON).unwrap();
        assert!(s.prune(MON + 71 * 3_600_000, ttl).unwrap().is_empty(), "inside the ttl nothing goes");
        assert_eq!(s.prune(MON + 73 * 3_600_000, ttl).unwrap(), vec!["old".to_string()]);
        assert_eq!(s.job("old", "u1").unwrap(), None);
        assert!(s.cost_since(0).unwrap() > 0.0, "usage is kept for 90 days");
        s.prune(MON + 91 * 86_400_000, ttl).unwrap();
        assert_eq!(s.cost_since(0).unwrap(), 0.0);
    }
}
