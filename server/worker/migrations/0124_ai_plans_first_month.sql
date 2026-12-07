-- Owner, 2026-12-06: the weekly free allowance ends. Credits now come from, in spending order:
-- the monthly free tier (pages and redraws, 0123), first-month credits, the paid monthly plan, and packs.
--
-- credit_grants: credits that expire.
--   trial  first-month credits: 40 for 30 days from the account's creation; ref = the account id (one ever)
--   plan   one paid plan period: the plan's credits until the period ends; ref = the Stripe invoice id.
--          A newer period's grant ends the older one (plan credits do not roll over). `period` is the
--          billing period's end as Stripe stated it (a plan change within the period shares it);
--          `payment` is the invoice's PaymentIntent, so a refund or dispute of it can take back
--          what is left of that period.
CREATE TABLE IF NOT EXISTS credit_grants (
  id         TEXT PRIMARY KEY,
  principal  TEXT NOT NULL,
  kind       TEXT NOT NULL CHECK (kind IN ('trial','plan')),
  credits    INTEGER NOT NULL,
  starts_at  INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  ref        TEXT NOT NULL,
  plan       TEXT,
  period     INTEGER,
  payment    TEXT,
  UNIQUE (kind, ref)
);
CREATE INDEX IF NOT EXISTS credit_grants_principal ON credit_grants (principal, kind, starts_at);
CREATE INDEX IF NOT EXISTS credit_grants_payment ON credit_grants (payment);

-- The parts of a session's price the first-month credits and the plan paid (paid_credits stays the packs' part).
ALTER TABLE ai_sessions ADD COLUMN trial_credits INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ai_sessions ADD COLUMN plan_credits INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ai_sessions ADD COLUMN plan_grant TEXT;

-- The account's monthly plan as Stripe last reported it (for the balance and the customer portal).
CREATE TABLE IF NOT EXISTS subscriptions (
  principal            TEXT PRIMARY KEY,
  customer             TEXT,
  subscription         TEXT,
  plan                 TEXT,
  status               TEXT,
  period_end           INTEGER,
  cancel_at_period_end INTEGER NOT NULL DEFAULT 0,
  payment_failed_at    INTEGER,
  updated_at           INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS subscriptions_customer ON subscriptions (customer);
CREATE INDEX IF NOT EXISTS subscriptions_subscription ON subscriptions (subscription);

-- Existing accounts relied on the weekly allowance that ends here: each gets a one-time
-- 40-credit grant for 30 days from now (as their first-month credits), so nobody is cut off.
INSERT OR IGNORE INTO credit_grants (id, principal, kind, credits, starts_at, expires_at, ref)
  SELECT lower(hex(randomblob(16))), id, 'trial', 40,
         CAST(strftime('%s','now') AS INTEGER) * 1000,
         CAST(strftime('%s','now') AS INTEGER) * 1000 + 30 * 86400000, id
    FROM users WHERE deleted_at IS NULL;
