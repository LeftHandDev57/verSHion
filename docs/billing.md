# Credits, plans and packs

What the built-in AI costs a teacher, and how they pay for it. Prices and limits are set by the server alone:
a client names the service and a page count, never a price. Code: `server/api/src/ai/credits.rs` (prices),
`server/api/src/ai/policy.rs` (limits, spend order, session budgets), `server/api/src/ai/store.rs` (ledger and
charging), `server/api/src/billing.rs` (Stripe), `server/api/src/config.rs` (environment names). Buy and
account page: `server/web/account/credits.html`.

Local or bring-your-own-key AI spends no verSHion credits.

## What things cost

| Service | Credits | Notes |
|---|---|---|
| Import / Convert (`import`) | 1 per page | Up to 20 pages a session. One session covers all pages of a Convert, with its retries and figure fitting. |
| Make editable with AI (`figure`) | 2 | One redraw. Not charged when the app reports it did not fit. |
| Try a stronger model (`figure_strong`) | 6 | The same redraw on the stronger model. Not charged on no fit. Its session stops once the upstream has billed 25 cents (`AI_FIGURE_STRONG_USD`). |
| Handwriting | 1 per page | Up to 20 pages. |
| Alternatives, answer key, D.A.D. question | 1 each | |
| Grade | 3 | Up to 40 pages. |

Owner's prices: import and redraw set 2026-12-04, stronger redraw 5 credits on 2026-12-06, raised to 6 with a
25 cent session cap on 2026-12-09.

## What is free

- **Monthly free tier** (UTC calendar month): 20 import pages and 3 redraws (`AI_FREE_IMPORT_PAGES_MONTH`,
  `AI_FREE_REDRAWS_MONTH`). A session uses free units first and charges credits only for the pages beyond them.
  A free redraw that fails is given back.
- **First month**: a new account gets 40 credits (`AI_TRIAL_CREDITS`) for 30 days from its creation
  (`AI_TRIAL_DAYS`).
- **Shipped figure requests**: when an admin marks a teacher's "Request this figure" as fixed, that teacher
  redraws that figure free, at most a few times. The server fingerprints the crop; the client decides nothing.
- There is no weekly allowance any more.

## Spend order

A charge draws on, in order: the first-month credits, the paid plan's credits for the current period, then
purchased pack credits. Trial and plan credits expire (30 days after creation, end of the paid period). Pack
credits never expire and are deleted with the account. A refund or dispute can leave the pack balance
negative, which blocks spending packs but not the free tier.

## Plans and packs

| | Price | Credits |
|---|---|---|
| Plan A (monthly) | $5 | 125 |
| Plan B (monthly) | $12 | 350 |
| Pack small | $5 | 125 |
| Pack medium | $15 | 400 |
| Pack large | $40 | 1,100 |
| Custom pack | whole dollars, $5 to $200 | 25 per dollar |

A credit is 4 cents at the base rate. Plans can be replaced with `BILLING_PLANS` (JSON). A plan without its
recurring Stripe Price (`STRIPE_PRICE_PLAN_<ID>`) is not offered.

Plan rules (owner, 2026-12-06):
- Each paid period grants the plan's credits and replaces the last period's unspent plan credits.
- A plan change never adds credits by itself. An upgrade inside a period adds the difference for the share of the
  period left, rounded down. A downgrade adds nothing; the next renewal grants the lower plan.
- A refunded or disputed plan payment takes back what is still unspent of its period, never what was spent.
- Plan changes invoice at once (the customer portal configuration, `STRIPE_PORTAL_CONFIGURATION`).

## Cost guard per import session

The server gives each import session a budget, sized from measured crop-only runs (2026-12-07):

- 8 model calls and 150,000 tokens per page, plus 2 extra calls per session for one retry
  (`AI_IMPORT_CALLS_PER_PAGE`, `AI_IMPORT_TOKENS_PER_PAGE`, `AI_IMPORT_CALLS_EXTRA`).
- When the budget runs out the session stops: "Convert any pages left in a new import."
- A page averages about 4 calls and 60k tokens. At list price that is about 1.5 to 2 cents against the 4 cents a
  page is charged. A full figure redraw on a page costs 600k to 1M tokens, which is why those are priced and
  budgeted separately.
- Other services get fixed call allowances (`Service::calls`), and every session expires (`Service::ttl_ms`).
- Chat turns are taken atomically with the session's budget, and import tokens are reserved before a call.
- A stronger-model redraw session stops when the cost the upstream billed for its earlier turns reaches
  `AI_FIGURE_STRONG_USD` (default $0.25). The check runs before each turn, so a session can overshoot by its last
  call. A refused turn answers `redraw_budget_used`; the app then reports the redraw as not fit or failed, and the
  charge is given back (inside the daily refund limit).
- A day's total upstream spend is capped by `AI_DAILY_USD` for the whole key.

## Refunds of unused work

A redraw reports `fit`, `no fit` or `failed`. The server gives the charge back for the last two, at most 5
sessions a day per account (`AI_REFUNDS_PER_DAY`); past that the outcome is recorded and the charge stands. A
session that expires with no answered model call is also given back. Cancelling stops further work but does
not reverse a call already answered. Creating a session takes an account-scoped operation id, so a replayed
request does not charge twice.

## Stripe flow

1. The page (same registrable domain as the API) signs in through `POST /auth/refresh`.
2. `GET /billing/packs` lists packs, plans, the custom range and the publishable key.
3. Packs: `POST /billing/intent {pack}` or `{amount_usd}` creates a PaymentIntent, and the page mounts Stripe's
   Payment Element. The server prices it; a client's credit count is never used.
4. Plans: `POST /billing/subscribe` answers a Stripe Checkout URL; `POST /billing/portal` opens the customer
   portal to change or cancel.
5. Stripe calls `POST /billing/webhook` (signed, 5 minute tolerance). Events handled:
   - `payment_intent.succeeded`: credits a pack once per payment id.
   - `charge.refunded`, `charge.dispute.created`: take credits back pro rata.
   - `checkout.session.completed`, `customer.subscription.created|updated|deleted`: keep the plan's status.
   - `invoice.paid`: grants the period's plan credits, once per invoice.
   - `invoice.payment_failed`: marks the plan.
6. Limit: 10 payments started per account per hour (packs and plans share it).

## Settings (all unset means off)

| Name | Kind | Purpose |
|---|---|---|
| `BILLING_ENABLED` | var | `1` turns buying on. The webhook works whenever its secret is set, so a refund of an earlier sale is never missed. |
| `STRIPE_SECRET_KEY` | secret | `sk_test_...` until launch |
| `STRIPE_WEBHOOK_SECRET` | secret | `whsec_...` for this API's endpoint |
| `STRIPE_PUBLISHABLE_KEY` | var | `pk_test_...`, returned by `/billing/packs` |
| `STRIPE_PRICE_PLAN_A`, `STRIPE_PRICE_PLAN_B` | var | recurring Stripe Prices for the plans |
| `STRIPE_PORTAL_CONFIGURATION` | var | `bpc_...`, a portal configuration whose plan changes invoice at once |
| `BILLING_RETURN_URL` / `APP_URL` | var | where Checkout and the portal send the teacher back |
| `AI_FREE_IMPORT_PAGES_MONTH`, `AI_FREE_REDRAWS_MONTH`, `AI_TRIAL_CREDITS`, `AI_TRIAL_DAYS`, `AI_REFUNDS_PER_DAY` | var | the free tier, first month and refund limit |
| `AI_IMPORT_CALLS_PER_PAGE`, `AI_IMPORT_CALLS_EXTRA`, `AI_IMPORT_TOKENS_PER_PAGE`, `AI_FIGURE_STRONG_USD`, `AI_DAILY_USD` | var | the cost guard |

Stripe dashboard: a webhook endpoint `https://<api>/billing/webhook` for the events listed above. Use test mode
first. Before the page goes live set `api-base` in `credits.html` and the API origin in `server/web/_headers`,
and add the page's origin to `ALLOWED_ORIGINS`.

## Cost and margin

Every chat turn's cost (OpenRouter `usage.cost`, CheaperInference `billing.billed_cost_usd`) is stored in
`ai_usage.cost_usd` with its session. `AiStore::cost_by_service(since)` reports sessions, calls, total and
average dollars per service. Production has no data for the current models yet: its `ai_usage` holds only
DeepSeek test traffic from 2026-11 (108 import sessions, 396 pages, $0.00045 a page). The figures below come
from the cheap-import harness (Haiku 5.5, crop-only, CheaperInference billing) and earlier redraw runs, audited
2026-12-09. Recheck them from `ai_usage` once real teachers use the new build.

| Service | Cost to us | Charged | Margin |
|---|---|---|---|
| Import page | about 0.7 to 1.4 cents (runs: $0.0068 and $0.0088 a page; the convert step bills $0 in one run) | 1 credit, 3.4 to 4 cents | 3 to 4 times |
| Redraw, `inkling-2-small` | $0.024 to $0.025 a figure | 2 credits, 7 to 8 cents | about 3 times |
| Stronger redraw, `claude-sonnet-5.5` | about 9.5 cents a figure on real crops, 11.7 cents on average in an earlier run, 42.5 cents at worst | 6 credits, 20 to 24 cents | about 2 times on average; the 25 cent session cap cuts the 42.5 cent tail to about 25 cents plus one call |

- A credit is 4.0 cents on plan A and 3.4 cents on plan B. Stripe takes 2.9% plus 30 cents, about 9% of a $5
  purchase.
- A user who spends the whole monthly free tier (20 import pages, 3 redraws) costs about 26 cents.
- The token budget (150k a page) bounds imports only. Redraw sessions are bounded by their call count (40); a
  stronger redraw also by its dollar cap. The plain redraw (about 2.5 cents) has no dollar cap.
- The 25 cent cap is sized from the measured averages, not from a token count: no per-session token figure for
  Sonnet redraws was measured. Check `ai_usage` after launch for sessions that hit it.

## Still to decide before charging real money

- Terms and refund wording (`server/web/legal`, still marked DRAFT with `[CONFIRM]` items) and a stored-value
  check with counsel.
- Deleting an account erases its `credit_ledger`, `ai_sessions` and `ai_usage` rows, so unspent pack credits are
  lost, as the owner chose. A payment arriving after that credits nothing and is logged for a manual refund.
- Live Stripe keys, prices and webhook, after test mode passes.
