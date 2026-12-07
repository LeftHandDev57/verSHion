-- In-app issue reports and figure requests (owner, 2026-12-06), in seSHion's report style (its migrations
-- 0018, 0020, 0022 and the votes table): kind, title, message, auto-captured context, an optional
-- screenshot, open -> in-progress -> fixed | deferred, a reply the reporter reads beside the status, and
-- thumbs up / down from everyone else. Nothing goes to the public GitHub repository any more.
--
-- verSHion additions: the figure_request kind (with its stem, question id and crop hash as real columns, so
-- the privacy and free-redraw rules never depend on a client-supplied context blob), the reporter's email
-- opt-in, and the "changed since you last looked" stamps behind the app's badge.
CREATE TABLE IF NOT EXISTS issue_reports (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  reporter          TEXT NOT NULL,
  kind              TEXT NOT NULL CHECK (kind IN ('bug','quirk','enhancement','figure_request')),
  title             TEXT NOT NULL,
  message           TEXT NOT NULL,
  status            TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','in-progress','fixed','deferred')),
  triaged_by        TEXT,
  triaged_at        INTEGER,
  -- client-captured, untrusted, dropped whole above 16000 characters (screen, bank, question, app version)
  context_json      TEXT,
  -- the picture: a private blob (issues/<id>), its MIME type and the SHA-256 of its bytes
  screenshot_key    TEXT,
  screenshot_type   TEXT,
  image_sha256      TEXT,
  -- 1 once an admin has opted the screenshot into everyone's view (never for a figure request)
  screenshot_shared INTEGER NOT NULL DEFAULT 0,
  withdrawn_at      INTEGER,
  resolution_note   TEXT,
  -- a figure request's question: its stem (private), its id on the reporter's device
  stem              TEXT,
  question_id       TEXT,
  app_version       TEXT,
  -- the reporter asked to be emailed when the status changes (figure requests always are)
  notify            INTEGER NOT NULL DEFAULT 0,
  created_at        INTEGER NOT NULL,
  -- when the status or the reply last changed, and when the reporter last looked at their reports
  status_changed_at INTEGER,
  seen_at           INTEGER
);
CREATE INDEX IF NOT EXISTS issue_reports_reporter ON issue_reports (reporter, created_at);
CREATE INDEX IF NOT EXISTS issue_reports_status ON issue_reports (status, kind, created_at);

-- One row per voter per report; changing your mind replaces the row, 0 deletes it.
CREATE TABLE IF NOT EXISTS issue_report_votes (
  report_id  INTEGER NOT NULL,
  voter      TEXT NOT NULL,
  vote       INTEGER NOT NULL CHECK (vote IN (-1, 1)),
  created_at INTEGER NOT NULL,
  PRIMARY KEY (report_id, voter)
);

-- A figure request marked fixed (the figure shipped): its reporter redraws that figure free, outside the
-- monthly count. Matched by the question id OR the crop's hash, so it holds on another device too. It
-- outlives a deleted report: the figure shipped either way.
CREATE TABLE IF NOT EXISTS figure_entitlements (
  principal    TEXT NOT NULL,
  report       INTEGER NOT NULL,
  question_id  TEXT,
  crop_sha256  TEXT,
  granted_at   INTEGER NOT NULL,
  PRIMARY KEY (principal, report)
);
CREATE INDEX IF NOT EXISTS figure_entitlements_principal ON figure_entitlements (principal);
