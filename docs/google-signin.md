# Google sign-in through Rauthy (plan and test list, 2026-12-09, NOT done)

verSHion has three ways in: email and password, "Sign in with LeftHandDev", and (this plan) Google. Google is added as an
**upstream login provider inside Rauthy**, the identity server at `login.lefthanddev.com`. verSHion's code does not change:
it only ever sees a Rauthy ID token (`server/api/src/auth/rauthy.rs`), so Google works on the web and in the desktop app
(the desktop loopback client) once Rauthy offers it.

## How a Google sign-in reaches verSHion

1. The person picks LeftHandDev sign-in in verSHion; Rauthy's login page opens and shows a Google button next to its own
   password and passkey login.
2. Google signs them in; Rauthy creates or finds a Rauthy user and issues an ID token for `vershion-web` or
   `vershion-desktop`.
3. verSHion's API accepts it only with `email_verified = true`. A Rauthy subject already linked to an account signs in to
   that account. Otherwise the same address links to an existing verified `pending` or `teacher` account that has no
   Rauthy identity yet, or creates a new `pending` account with an approval request. Admin accounts are never linked by
   email.

So a teacher with a password account who signs in with Google (same address) lands on the same verSHion account.

## What was checked on production (2026-12-09)

- The API container has `VERSHION_LHD_AUTH=1` (verified).
- Rauthy is `ghcr.io/sebadob/rauthy:0.38.2` in the compose project `hosted-rauthy` on the same VPS: compose file
  `/opt/rauthy/compose.yaml`, config `/opt/rauthy/config.toml`, public host `login.lefthanddev.com`, issuer
  `https://login.lefthanddev.com/auth/v1/` (verified).
- `user_registration.enable = false` in its config (verified). Whether that blocks a first-time Google login is **not
  known** (test 2 below).
- 1 row in `rauthy_identities` and 12 users, 2 with a verified email (verified): a small base to roll out on.
- Which upstream providers Rauthy already has, and the `vershion-web` / `vershion-desktop` redirect URIs, could not be
  read without an admin session (not checked).

## Steps (you, in two places)

1. **Google Cloud Console** (your Google account), in a project of your choice:
   - OAuth consent screen: user type External; app name, support email; scopes `openid`, `email`, `profile` only (these
     need no Google verification). Set the publishing status to **In production**: in "Testing" only listed test users
     can sign in.
   - Credentials, create an OAuth client ID, type **Web application**. Authorized redirect URI, exactly:
     `https://login.lefthanddev.com/auth/v1/providers/callback` (Rauthy's documented callback path appended to its public
     host; it matches `pub_url` in its config).
   - Copy the client ID and client secret. Do not paste the secret into chat, git or an issue.
2. **Rauthy admin UI** at `https://login.lefthanddev.com/auth/v1/admin`: Providers, add a provider, Type Google (if the
   template list has no Google entry, use a custom OIDC provider with issuer `https://accounts.google.com`). Enter the
   client ID and secret. Leave **auto link** off for the first test (see the caution below). Optionally upload a Google
   logo; Rauthy ships none.
3. Run the tests below with a throwaway Google account, then with your own.

## Caution: auto link

Rauthy's provider settings have an option to link an upstream login to an existing Rauthy user by matching email. Reports
from Rauthy users say it matches on the address and does not require the provider's `email_verified` claim, and that
Rauthy keeps one provider per user. For Google (which sends `email_verified`) the risk is low, but it is an
account-takeover path if a provider ever returns an unverified address. Start with it off. Then a person who already has
a Rauthy account must link Google from their Rauthy account page, or Rauthy will refuse a second login with the same
address as "already exists but is not linked". Decide after test 4 whether turning it on is worth it.

(These points come from GitHub issues and a downstream project's notes, not from Rauthy's own book, which describes the
callback path and the admin-UI route but whose auto-link and registration sections were not read. Confirm each in the
Rauthy admin UI and with the tests.)

## Test list

| # | Case | Expect |
|---|---|---|
| 1 | Google button | Rauthy's login page shows "Google", on the web popup and in the desktop app. |
| 2 | A Google user with no Rauthy account, new to verSHion | A Rauthy user is created (or Rauthy refuses: note that `user_registration.enable=false` may be the cause, and the fix is a Rauthy setting, not verSHion code). In verSHion a new `pending` account appears and an approval request is queued. |
| 3 | A Google user whose address already has a verSHion password account (teacher) | Same verSHion account, no duplicate. |
| 4 | A Google user whose address already has a Rauthy account (LeftHandDev password) | Rauthy refuses or links per the auto-link setting; no duplicate Rauthy user. Record what it does. |
| 5 | An address with an unverified email | verSHion answers `rauthy_email_unverified`; nothing created. |
| 6 | An admin address signing in with Google | Not linked by email: the API refuses (`rauthy_account_unavailable`). Admins link by hand. |
| 7 | Sign out, sign in again each of the three ways | The same account every time; password sign-in still works. |
| 8 | Delete a Google-created account | The account and its `rauthy_identities` row go. A Google-created account has no password, so the deletion goes through LeftHandDev re-authentication (the `feature/link-lefthanddev` work); check it. |

## Do not switch passwords off yet

`VERSHION_PASSWORD_LOGIN=off` (and `_UNTIL`) exist but must stay unset: you want all three ways in. A review of the
branch on 2026-12-09 found limits of that mode that are not fixed, so it is not ready to use:

- With passwords off, the admin read routes (`guard_admin` with `write = false`, for example the queue and audit) ask
  for neither a known device nor a sudo token, so a stolen 15-minute admin access token could read applicant details.
  A test asserts "plain reads stay plain reads", so this was chosen; the pool admin routes already ask for sudo. Making
  reads need sudo also needs the app to prompt for it on reads, which it does not do yet.
- The admin screen takes "passwords are off" from `GET /auth/methods`, which only the account window fetches, so an
  admin who opens the admin screen first sees a password box that cannot work.
- With passwords on, an account with no password (made by LeftHandDev or Google sign-in) sees "Set one by email
  first" on the delete page, although the server would accept a fresh LeftHandDev sign-in instead.

None of these matter while passwords stay on.

## Rolling back

Hide or delete the provider in Rauthy's admin UI (Rauthy can hide a provider's login button while still honouring it).
Nothing in verSHion has to change or be redeployed.

## Later, optional

Rauthy accepts an `idp_hint=<provider id>` on its authorize request, which skips its login-choice page. A "Sign in with
Google" button in verSHion could pass it to go straight to Google. That is a small client change, not needed to start.
