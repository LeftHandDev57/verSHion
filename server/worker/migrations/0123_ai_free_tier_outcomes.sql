-- The monthly free tier (20 import pages and 3 AI redraws a month, owner 2026-12-04) and redraw outcomes.
--   free_units   the part of a session the monthly free tier paid: import pages, or 1 for a free redraw
--   outcome      a redraw's result as the app reported it: 'fit', 'no_fit' or 'failed' (NULL: not reported)
--   refunded_at  when a no fit or a failure gave the session back: its purchased part is refunded once
--                (credit_ledger kind 'refund', ref = the session id) and its free units come back
ALTER TABLE ai_sessions ADD COLUMN free_units INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ai_sessions ADD COLUMN outcome TEXT CHECK (outcome IS NULL OR outcome IN ('fit','no_fit','failed'));
ALTER TABLE ai_sessions ADD COLUMN refunded_at INTEGER;
CREATE INDEX IF NOT EXISTS ai_sessions_principal_service_at ON ai_sessions (principal, service, created_at);
