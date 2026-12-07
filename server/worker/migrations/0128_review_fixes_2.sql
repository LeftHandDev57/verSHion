-- Second review (2026-12-07).
-- Plan grants made before `funded` existed: what their payment funded is fixed now, from the credits they still
-- hold plus anything already taken back, so a later refund never derives it from columns that keep moving.
UPDATE credit_grants SET funded = credits + revoked WHERE kind = 'plan' AND funded IS NULL;
