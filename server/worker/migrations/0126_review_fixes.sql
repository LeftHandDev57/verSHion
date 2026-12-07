-- Review fixes (2026-12-07).
--
-- Plan refunds are proportional (owner): a refund takes back amount_refunded / amount_paid of the credits
-- that payment funded, capped at what is unspent; a dispute takes back all its unspent funded credits.
-- `funded` is what the payment added (a new period: the plan's credits; an upgrade: only the prorated
-- difference, not the earlier plan's remainder it carries). NULL on older rows means credits + revoked.
-- `revoked` is how much refunds and disputes of that payment have taken back so far, so cumulative
-- partial refunds of the same charge never count twice.
ALTER TABLE credit_grants ADD COLUMN funded INTEGER;
ALTER TABLE credit_grants ADD COLUMN revoked INTEGER NOT NULL DEFAULT 0;

-- A shipped figure request redraws free at most 3 times (owner), matched by a fingerprint the server
-- computes from the picture: from the request's own crop when it is marked fixed, and from the image in
-- each redraw's chat turn. The client's question id and crop hash no longer decide anything.
ALTER TABLE figure_entitlements ADD COLUMN crop_fingerprint TEXT;
ALTER TABLE figure_entitlements ADD COLUMN uses INTEGER NOT NULL DEFAULT 0;
-- A figure session's free-redraw check: 0 not applicable, 1 charged (given back on a match), 2 opened
-- unpaid on a promise (must match), 3 matched (free), 4 checked, no match (charged).
ALTER TABLE ai_sessions ADD COLUMN entitle_state INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ai_sessions ADD COLUMN entitlement_report INTEGER;
