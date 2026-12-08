# Pricing launch run sheet (draft, 2026-12-09, NOT executed)

Gets the credits, plans and packs in `docs/billing.md` from `main` to real money. Production audit on
2026-12-09: the VPS runs a 12-04 build with none of this, `BILLING_ENABLED=0`, and no Stripe settings. Who: **You** =
the owner, **Me** = Claude. Every step has a check and a way back. Secrets are typed or copied by hand, never put
in chat or git. Use Stripe test mode until step 14.

Facts this sheet relies on (verified on the VPS 2026-12-09, or from `docs/hosting-port.md`): the API binary is
`/opt/vershion/vershion-api` in the container `vershion-api`; migrations are `/opt/vershion/migrations` (applied up
to 0122); web files are `/var/www/vershion`; Caddy is `/opt/vershion/Caddyfile` in `vershion-caddy` (`admin off`, so
restart the container instead of reloading); config is the container's environment, kept in `/etc/vershion/api.env`;
`ssh vps` works from the framework machine, which runs production deploys. The VPS has no rsync: copy with `tar`.

## A. Before touching production

| # | Who | Step | Check | Way back |
|---|---|---|---|---|
| 1 | Me | From `main` (`eba0638d` or newer), run `cargo test` for `server/api` and the app. | Green. | Fix first; do not deploy red. |
| 2 | Me | Ask CheaperInference's model list (or one test call with the key) for `claude-haiku-5.5`, `inkling-2-small` and `claude-sonnet-5.5`. These are the code defaults in `server/api/src/ai/upstream.rs`; the 12-06 commit `68e55c9e` says to deploy with them. | All three answer. If one does not, set `AI_MODEL_IMPORT`, `AI_MODEL_FIGURE` or `AI_MODEL_FIGURE_STRONG` to what it serves. DONE 2026-12-09: all three are listed and answered a text call with a non-zero `billing.billed_cost_usd` (Haiku $0.065 in / $0.325 out per million tokens, Inkling $0.195 / $0.650, Sonnet $1.30 / $6.51). Not tested: image inputs, and the build's own parsing of these replies (step 9 covers both). Haiku's price rises five times for a prompt over 100k input tokens; an import call is normally about 21k. Recheck on deploy day, since the catalog drifted since 12-02 (Haiku 16% cheaper). | Nothing changed yet. |
| 3 | Me | DECIDED 2026-12-09: the stronger redraw is 6 credits with a 25 cent session cap (`AI_FIGURE_STRONG_USD`), in `main` once this branch merges. Confirm the Sonnet redraws in step 9 stay under the cap and that a capped one is reported as not fit and refunded. | The branch is merged before step 6. | Revert the commit. |
| 4 | You | Decide whether `lhd-only-signin` (12 commits, 59 behind main) ships first. If yes, rebase and merge it, then redo step 1. | Decision noted. | n/a |

## B. Deploy to the VPS (billing still off)

| # | Who | Step | Check | Way back |
|---|---|---|---|---|
| 5 | Me | Back up the database and files: stop on any failure. `sudo cp -a /var/www/vershion /var/www/vershion.bak-<date>`, copy `/opt/vershion/vershion-api` to `vershion-api.bak-<date>`, and take a SQLite backup of the data file under `/var/lib/vershion` (`sqlite3 .backup`, not a plain copy while the API is running). A backup without sudo failed silently on 2026-12-03 and the deploy ran on, so check each copy exists and is non-empty before going on. | Three backups listed with sizes. | n/a |
| 6 | Me | Build the API binary and the web bundle from `main`, precompress the web files with `tools/precompress-web.sh`, copy both over with `tar` through `ssh vps`, and copy the new migrations (`0123` to `0128`, from `server/worker/migrations/`) into `/opt/vershion/migrations`. | The wasm bundle name changes; the binary contains `AI_FREE_IMPORT_PAGES_MONTH` (`strings`). | Restore the three backups. |
| 7 | Me | Set the new non-secret settings if you want values other than the defaults: `AI_FREE_IMPORT_PAGES_MONTH` 20, `AI_FREE_REDRAWS_MONTH` 3, `AI_TRIAL_CREDITS` 40, `AI_TRIAL_DAYS` 30, `AI_IMPORT_CALLS_PER_PAGE` 8, `AI_IMPORT_TOKENS_PER_PAGE` 150000, `AI_FIGURE_STRONG_USD` 0.25, `AI_DAILY_USD` 5. Leave `AI_MODEL_*` unset if step 2 passed. Keep `BILLING_ENABLED=0`. | Container env shows them. | Remove the lines. |
| 8 | Me | Restart `vershion-api`. Migrations run on start. | `/health` ok; the log shows 0123 to 0128 applied; `GET /ai/credits` for a test account shows the free month and the 40-credit trial; `/billing/packs` still 404. | Restore the binary and database backup, restart. |
| 9 | Both | Browser run on the live origin with a throwaway account: Convert a one-page worksheet (free page, 0 credits charged), Make editable with AI on one figure (free redraw), open Account (balance and out-of-credits views), file an issue report. | No CORS or CSP errors; `ai_usage.cost_usd` rows appear with the new model names; the page's cost is under about 2 cents. | Step 8 way back. |

## C. Stripe in test mode

| # | Who | Step | Check | Way back |
|---|---|---|---|---|
| 10 | You | In Stripe's test mode create two monthly Prices ($5 and $12), a customer portal configuration that invoices plan changes at once, and a webhook endpoint `https://<api>/billing/webhook` for: `payment_intent.succeeded`, `charge.refunded`, `charge.dispute.created`, `checkout.session.completed`, `customer.subscription.created`, `customer.subscription.updated`, `customer.subscription.deleted`, `invoice.paid`, `invoice.payment_failed`. | Endpoint shows enabled. | Delete the test objects. |
| 11 | You | Put into the container's environment by hand: `STRIPE_SECRET_KEY` (`sk_test_`), `STRIPE_WEBHOOK_SECRET`, `STRIPE_PUBLISHABLE_KEY` (`pk_test_`), `STRIPE_PRICE_PLAN_A`, `STRIPE_PRICE_PLAN_B`, `STRIPE_PORTAL_CONFIGURATION`, `BILLING_ENABLED=1`. Confirm `APP_URL` (already set) or set `BILLING_RETURN_URL`. Also set `api-base` in `server/web/account/credits.html`, the API origin in `server/web/_headers`, and the page origin in `ALLOWED_ORIGINS`. | `GET /billing/packs` returns 3 packs, 2 plans and the key. | `BILLING_ENABLED=0`, restart. |
| 12 | Both | Test-mode runs, each reconciled against `credit_ledger`: a $15 pack, a custom $7 pack, plan A signup and the first `invoice.paid`, an upgrade to B mid-period, a downgrade, a cancel, a partial pack refund, a plan refund after some credits are spent, a dispute, a replayed webhook (credits once), the 10-a-hour payment limit, a failed card (`invoice.payment_failed`). | Every ledger line matches Stripe; plan refunds take back only unspent credits; a refund can leave packs negative and the free tier still works. | Delete the test customers; clear test rows. |
| 13 | Me | Deliberately overspend: one import of a page with many figures should end at the 8-call, 150k-token budget with "AI budget used up", and a stronger redraw should stop at its cap. | Message shown, credits charged as designed, no runaway cost in `ai_usage`. | n/a |

## D. Before live keys

| # | Who | Step | Check | Way back |
|---|---|---|---|---|
| 14 | You | Terms and refund wording for credits, plans, auto-renewal, cancellation and refunds, plus the stored-value question with counsel. Fill the `[OPERATOR NAME]` placeholders and every `[CONFIRM]` note (`grep CONFIRM server/web/legal/*.html`), then remove the draft banners (`grep -l draft-banner`) and redeploy `/var/www/vershion/legal`. Today's terms do not mention Stripe or subscriptions. | No banners, no placeholders; the pages cover plans. | Put the banners back. |
| 15 | You | Swap the test keys for live ones (live Price ids, live webhook endpoint and secret, live portal configuration). One real $5 payment, then refund it. | Ledger matches Stripe; the refund takes the credits back. | `BILLING_ENABLED=0`, restart. |
| 16 | Me | Next day: `ai_usage` cost per import page and per redraw against `docs/billing.md`; `GET /admin/pool/flags` clean; the free tier and trial count for new accounts; no account with a negative balance it cannot explain. | Costs inside the margin table. | Lower `AI_IMPORT_TOKENS_PER_PAGE`, or set `BILLING_ENABLED=0`. |
