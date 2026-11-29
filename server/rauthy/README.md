# LeftHandDev sign-in

verSHion uses the shared Rauthy issuer at `https://login.lefthanddev.com/auth/v1/`.
Enable this sign-in option with `VERSHION_LHD_AUTH=1` at app build time and when
starting the Rust API. Build the app with `VERSHION_POOL_URL` pointing to that API,
and apply the migrations in `server/worker/migrations`.

| Public OAuth client | Exact callback |
| --- | --- |
| `vershion-web` | `https://vershion.lefthanddev.com/account/rauthy/index.html` |
| `vershion-desktop` | `http://127.0.0.1:8796/auth/callback` |

Use authorization code with S256 PKCE and the `openid profile email` scopes.
Include `https://vershion.lefthanddev.com` in the API's `ALLOWED_ORIGINS` for the web
client. The local Compose file is an isolated Rauthy sandbox for issuer development.
The app's verSHion clients use the hosted issuer and the exact callbacks above.

On the account sign-in screen, select **Sign in with LeftHandDev**. The first login
links a verified Rauthy email to an existing verified teacher or pending account.
Subsequent logins use the linked Rauthy subject. Administrator accounts keep
their existing verSHion sign-in flow.
