-- A server-side budget for import sessions (2026-12-07): crop-only import was enforced only in the app, so an older
-- desktop build or a web client could run full figure redraws inside a 1-credit-per-page import. Each import session
-- now has a token budget beside its call budget, sized to a crop-only page and scaled by its pages (`Limits`).
-- NULL: no token budget (every other service).
ALTER TABLE ai_sessions ADD COLUMN tokens_allowed INTEGER;
ALTER TABLE ai_sessions ADD COLUMN tokens_used INTEGER NOT NULL DEFAULT 0;
