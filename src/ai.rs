//! Shared AI entry points for native and browser builds: Ditto conversion, figure tools,
//! handwriting and answer checks. Platform HTTP sits behind the common async engine.
//!
//! One conversion job at a time: `send_image` spawns a `std::thread` (egui never blocks)
//! and keeps the result channel in [`Ai`]; the Imports screen calls `poll` each frame and
//! the thread calls `ctx.request_repaint()` when it finishes, so the parsed questions show
//! up on the next frame. API keys come from, in order: a key saved in the app (`ai-keys.json`,
//! mode 0600, never in settings.json or backups), the provider's environment variable, and
//! (Ollama Cloud) the ollama-cloud tool's credentials file. They are read at request time
//! and never logged, echoed, put in errors or Debug output.

pub use crate::Settings;

use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

mod engine;
mod chatgpt;
mod operation;
mod question_labels;
mod source_scope;
mod directions;
mod figure_failure;
pub(crate) mod figure_observation;
pub(crate) mod figure_clock;
pub(crate) mod cheap;
pub use figure_failure::FigureFailure;
pub use directions::DirectionReviewTrace;
pub use source_scope::SourceBoxReviewTrace;
use source_scope::review_source_figure_boxes;
pub use operation::{OperationContext, Started};
pub use vershion_ai_core::{OutputMode, OutputSchema};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use pollster::block_on;

const OLLAMA_DEFAULT_BASE: &str = "http://127.0.0.1:11434";
const OPENROUTER_BASE: &str = "https://openrouter.ai/api/v1";
/// Small local vision model that a laptop GPU can carry through a slow image round trip.
const OLLAMA_DEFAULT_MODEL: &str = "gemma4:31b";
/// OpenRouter default mirrors the local Ollama model on the free tier; set `ai_model` to override.
const OPENROUTER_DEFAULT_MODEL: &str = "google/gemma-4-26b-a4b-it:free";
/// Custom OpenAI-compatible endpoints default to the same model as local Ollama unless
/// `ai_model` says otherwise (the base URL decides what that model id actually means).
const CUSTOM_DEFAULT_MODEL: &str = "gemma4:31b";
/// Display model for legacy private Worker relays. Account AI is server-managed and
/// negotiates the current Rust relay protocol at service creation.
const WORKERS_DEFAULT_MODEL: &str = "@cf/google/gemma-4-26b-a4b-it";
const WORKERS_KEY_ENV: &str = "VERSHION_RELAY_KEY";
/// Images are slow, on small local GPUs especially.
#[cfg(not(target_arch = "wasm32"))]
const TIMEOUT: Duration = Duration::from_secs(300);

const OPENROUTER_KEY_ENV: &str = "OPENROUTER_API_KEY";
const CUSTOM_KEY_ENV: &str = "VERSHION_AI_KEY";
/// Ollama's hosted service: same OpenAI-compatible surface (`/v1`), keyed.
const OLLAMA_CLOUD_BASE: &str = "https://ollama.com/v1";
/// Browsers cannot call ollama.com directly (it sends no CORS headers). The web build talks to
/// the bundled relay instead, which forwards `/u/ollama.com/...` to `https://ollama.com/...`.
#[cfg(target_arch = "wasm32")]
const OLLAMA_CLOUD_RELAY_BASE: &str = "http://localhost:8189/u/ollama.com/v1";
const OLLAMA_CLOUD_DEFAULT_MODEL: &str = "gemma4:31b";
/// Ollama Cloud's key: `OLLAMA_API_KEY`, else the ollama-cloud tool's own credentials file.
const CLOUD_KEY_ENV: &str = "OLLAMA_API_KEY";
const CLOUD_KEY_FILE: &str = ".config/ollama-cloud/credentials.json";

/// The conversion prompt: one page in, one verSHion Ditto package (`docs/ditto-format.md`) out.
const TRANSCRIBE_PROMPT: &str = include_str!("../prompts/ditto-convert.md");

/// The instruction plus the user's typed note about the source, if any.
/// Public so the headless `VERSHION_CONVERT` path shares the UI's prompt.
pub fn prompt_for(hint: &str) -> String {
    transcription_prompt(hint)
}

fn transcription_prompt(hint: &str) -> String {
    let hint = hint.trim();
    if hint.is_empty() {
        return TRANSCRIBE_PROMPT.to_string();
    }
    format!("{TRANSCRIBE_PROMPT}\n\nUser note about this source:\n{hint}")
}

/// The conversion prompt for one page, with the directions earlier pages of the same document printed.
fn page_prompt(hint: &str, context: Option<&crate::ditto::DocContext>, page_no: usize) -> String {
    let base = transcription_prompt(hint);
    match context.map(|c| c.prompt_block(page_no)).filter(|b| !b.is_empty()) {
        Some(block) => format!("{base}\n\n{block}"),
        None => base,
    }
}

/// Ollama Cloud's base for this target: direct on the desktop, through the local relay in the
/// browser.
fn cloud_base() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        OLLAMA_CLOUD_RELAY_BASE.to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        OLLAMA_CLOUD_BASE.to_string()
    }
}

/// The Ollama Cloud key note: the browser goes through the relay; the desktop can also read the
/// environment and the ollama-cloud credentials file.
fn cloud_key_help() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        "Ollama Cloud needs an API key. Requests go through the local relay: run \
         `node tools/relay.js` once and keep it running. The first request asks for local-network \
         access in your browser; allow it. The key stays in this browser."
            .to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        format!(
            "Ollama Cloud needs an API key. A key saved here is used first, then the {CLOUD_KEY_ENV} environment variable, then ~/{CLOUD_KEY_FILE}."
        )
    }
}

#[derive(Clone, Debug)]
pub struct AiCfg {
    /// Normalized provider: "ollama" (the default), "openrouter", or "custom".
    pub provider: String,
    pub base: String,
    pub model: String,
    pub output_mode: OutputMode,
    pub output: Option<OutputSchema>,
    pub native_tools: bool,
    pub operation: Option<std::sync::Arc<OperationContext>>,
    /// How much the model reasons before answering: "off", "on", "low", "medium" or "high". None leaves
    /// the model's own default (DeepSeek and Gemma think unless told not to).
    pub think: Option<String>,
    /// Which import step a request belongs to ("convert", "scope", "agent", ...). The desktop
    /// sends it as the [`STEP_HEADER`] header so a proxy can route each step to its own model;
    /// with none, the request is exactly what it was before steps existed. Never persisted.
    pub step: Option<&'static str>,
    /// A figure redraw may use only a catalog generator; the freeform geometry-diagram only for a
    /// real geometry figure ("Make editable with AI"). Never persisted.
    pub catalog_only: bool,
}

/// The HTTP header that names a request's import step (see [`AiCfg::step`]).
pub const STEP_HEADER: &str = "X-Vershion-Step";

impl Default for AiCfg {
    fn default() -> Self {
        Self { provider: "ollama".into(), base: OLLAMA_DEFAULT_BASE.into(), model: OLLAMA_DEFAULT_MODEL.into(), output_mode: OutputMode::Json, output: None, native_tools: false, operation: None, think: None, step: None, catalog_only: false }
    }
}

impl AiCfg {
    pub fn with_output(&self, output: OutputSchema) -> Self {
        Self { output: Some(output), ..self.clone() }
    }
    /// The same configuration with its requests labelled as `step`.
    pub fn with_step(&self, step: &'static str) -> Self {
        Self { step: Some(step), ..self.clone() }
    }
    pub fn from(s: &Settings) -> AiCfg {
        let provider = match s.ai_provider.trim().to_ascii_lowercase().as_str() {
            "openrouter" => "openrouter",
            "custom" => "custom",
            "chatgpt" => "chatgpt",
            "workers" | "workers-ai" | "relay" => "workers",
            "account" => "account",
            "ollama-cloud" | "cloud" | "ollama cloud" => "cloud",
            // An AI command-line tool on this computer (desktop): the teacher's own Claude or Codex.
            "claude-cli" | "claude" => "claude-cli",
            "codex-cli" | "codex" => "codex-cli",
            // Empty or unknown settings fall back to local Ollama.
            _ => "ollama",
        };
        let model: String = if s.ai_model.trim().is_empty() {
            match provider {
                "openrouter" => OPENROUTER_DEFAULT_MODEL.to_string(),
                "custom" => CUSTOM_DEFAULT_MODEL.to_string(),
                "chatgpt" => "gpt-6.2-sol".to_string(),
                "workers" => WORKERS_DEFAULT_MODEL.to_string(),
                "account" => "server-managed".to_string(),
                "cloud" => OLLAMA_CLOUD_DEFAULT_MODEL.to_string(),
                // Sonnet: strong at question writing, and gentle on a subscription's limits.
                "claude-cli" => "sonnet".to_string(),
                // The CLI's own default model.
                "codex-cli" => String::new(),
                _ => OLLAMA_DEFAULT_MODEL.to_string(),
            }
        } else {
            s.ai_model.trim().to_string()
        };
        let base: String = match provider {
            "openrouter" => OPENROUTER_BASE.to_string(),
            "cloud" => cloud_base(),
            // Both the custom endpoint and the relay are whatever URL the user set.
            "custom" | "workers" => s.ai_base.trim().trim_end_matches('/').to_string(),
            // The hosted AI is the account server's own relay.
            "account" => account_base(),
            "chatgpt" => "chatgpt:desktop".into(),
            _ => {
                let own = s.ollama_base.trim().trim_end_matches('/');
                if own.starts_with("http://") || own.starts_with("https://") { own.to_string() } else { OLLAMA_DEFAULT_BASE.to_string() }
            }
        };
        AiCfg {
            output_mode: match (provider, s.ai_output_mode.as_str()) {
                ("chatgpt", _) => OutputMode::Json,
                (_, "schema") => OutputMode::Schema,
                (_, "tool") => OutputMode::Tool,
                _ => OutputMode::Json,
            },
            native_tools: provider == "chatgpt" || s.ai_native_tools,
            provider: provider.to_string(), base, model, output: None, operation: None, think: None, step: None, catalog_only: false,
        }
    }

    /// The built-in relay, whether it is the one a person typed in or the account server's own.
    pub fn is_relay(&self) -> bool {
        self.provider == "workers" || self.provider == "account"
    }

    /// One human sentence about where the API key for this provider comes from.
    /// Order: a key saved in the app wins, then the environment variable, then (Ollama
    /// Cloud only) the ollama-cloud credentials file.
    pub fn key_source_help(&self) -> String {
        match self.provider.as_str() {
            "openrouter" => format!(
                "OpenRouter needs an API key. A key saved here is used first, otherwise the {OPENROUTER_KEY_ENV} environment variable."
            ),
            "cloud" => cloud_key_help(),
            "custom" => format!(
                "A custom endpoint may need an API key. A key saved here is used first, otherwise the {CUSTOM_KEY_ENV} environment variable."
            ),
            "account" => "The hosted AI runs on the verSHion server you signed in to. Each conversion costs credits from your account: 40 are free every week, and you can buy more under Settings, then Account.".to_string(),
            "workers" => format!(
                "A private relay keeps its AI provider key on the server. Use the relay key issued by its administrator (saved here first, otherwise {WORKERS_KEY_ENV}). The relay chooses the provider and model."
            ),
            _ => "Ollama runs on the local machine and needs no API key.".to_string(),
        }
    }

    /// True for providers that take an API key (everything but local Ollama).
    pub fn uses_key(&self) -> bool {
        self.key_env().is_some()
    }

    /// Where the key would come from right now, for the Settings status line.
    pub fn key_status(&self) -> KeySource {
        resolve_key(self, &load_keys(), &|v| std::env::var(v).ok(), home_dir().as_deref()).map(|(_, s)| s).unwrap_or(KeySource::None)
    }

    /// True when a request would carry a key (or the provider needs none). The relay's key is
    /// optional: a relay that is not publicly reachable (local `wrangler dev --remote`) needs none.
    pub fn has_key_or_needs_none(&self) -> bool {
        !self.uses_key() || self.provider == "custom" || self.provider == "workers" || self.key_status() != KeySource::None
    }

    fn key_env(&self) -> Option<&'static str> {
        match self.provider.as_str() {
            "openrouter" => Some(OPENROUTER_KEY_ENV),
            "custom" => Some(CUSTOM_KEY_ENV),
            "cloud" => Some(CLOUD_KEY_ENV),
            "workers" => Some(WORKERS_KEY_ENV),
            _ => None,
        }
    }
}

/// Where a resolved key came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    Saved,
    Env(&'static str),
    CredentialsFile,
    None,
}

impl KeySource {
    pub fn describe(self) -> String {
        match self {
            KeySource::Saved => "Key saved on this computer".to_string(),
            KeySource::Env(v) => format!("Using {v} from the environment"),
            KeySource::CredentialsFile => format!("Using ~/{CLOUD_KEY_FILE}"),
            KeySource::None => "No key".to_string(),
        }
    }
}

/// Provider -> key, as stored in `ai-keys.json`. `Debug` is deliberately redacted.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Keys(std::collections::BTreeMap<String, String>);

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Keys({} saved, redacted)", self.0.len())
    }
}

impl Keys {
    pub fn get(&self, provider: &str) -> Option<&str> {
        self.0.get(provider).map(String::as_str).filter(|k| !k.is_empty())
    }
}

const KEYS_FILE: &str = "ai-keys.json";

fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(std::path::PathBuf::from)
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// Browser keys live in memory for the page's lifetime: a page cannot write a protected file,
    /// and a key must never land in IndexedDB/localStorage.
    static WEB_KEYS: std::cell::RefCell<Keys> = std::cell::RefCell::new(Keys::default());
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_keys() -> Keys {
    load_keys_in(&crate::store::store_dir())
}

#[cfg(target_arch = "wasm32")]
pub fn load_keys() -> Keys {
    WEB_KEYS.with(|k| k.borrow().clone())
}
pub fn load_keys_in(dir: &std::path::Path) -> Keys {
    std::fs::read(dir.join(KEYS_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Saves (`Some`) or removes (`None`) one provider's key.
#[cfg(not(target_arch = "wasm32"))]
pub fn set_key(provider: &str, key: Option<&str>) -> Result<(), String> {
    set_key_in(&crate::store::store_dir(), provider, key)
}

#[cfg(target_arch = "wasm32")]
pub fn set_key(provider: &str, key: Option<&str>) -> Result<(), String> {
    WEB_KEYS.with(|keys| {
        let mut keys = keys.borrow_mut();
        match key.map(clean_key).filter(|k| !k.is_empty()) {
            Some(k) => {
                keys.0.insert(provider.to_string(), k);
            }
            None => {
                keys.0.remove(provider);
            }
        }
    });
    Ok(())
}

/// What a teacher pastes is often more than the key: a "Key:" or `API_KEY=` label, quotes or
/// backticks from an email, a line break, a full stop. Keep only the key itself.
pub fn clean_key(raw: &str) -> String {
    let unquoted: String = raw.chars()
        .filter(|c| !matches!(c, '"' | '\'' | '`' | '\u{201C}' | '\u{201D}' | '\u{2018}' | '\u{2019}' | '<' | '>'))
        .collect();
    let strip_label = |t: &str| -> String {
        if let Some(i) = t.find([':', '=']) {
            let (label, rest) = (t[..i].to_ascii_lowercase(), &t[i + 1..]);
            if !rest.is_empty() && ["key", "token", "secret", "bearer"].iter().any(|w| label.contains(w)) {
                return rest.to_string();
            }
        }
        t.to_string()
    };
    // The key is the longest word left; labels ("Key:", "Bearer") and stray words are shorter.
    unquoted.split_whitespace()
        .map(|t| strip_label(t.trim_end_matches(['.', ',', ';'])))
        .fold(String::new(), |best, t| if t.len() > best.len() { t } else { best })
}

/// Whose key this is, read from its start, for the services whose keys always start the same way.
pub fn key_owner(key: &str) -> Option<&'static str> {
    if key.starts_with("sk-or-") {
        Some("OpenRouter")
    } else if key.starts_with("sk-ant-") {
        Some("Anthropic")
    } else if key.starts_with("sk-") {
        Some("OpenAI")
    } else {
        None
    }
}

/// One sentence when a pasted key can't belong to this AI (most often: a key from another site).
pub fn key_shape_problem(provider: &str, key: &str) -> Option<String> {
    let key = clean_key(key);
    if key.is_empty() { return None; }
    let owner = key_owner(&key);
    // Ollama keys have no fixed start, so only a key that plainly belongs to another site is named.
    if provider == "cloud" {
        let owner = owner?;
        let switch = if owner == "OpenRouter" { " To use it, choose OpenRouter instead." } else { "" };
        return Some(format!("This looks like an {owner} key, not an Ollama key. Copy a key from your Ollama account.{switch}"));
    }
    let (name, prefix) = match provider {
        "openrouter" => ("OpenRouter", "sk-or-"),
        "anthropic" => ("Anthropic", "sk-ant-"),
        "openai" => ("OpenAI", "sk-"),
        _ => return None,
    };
    if key.starts_with(prefix) && owner == Some(name) { return None; }
    Some(match owner {
        Some(other) if other != name => format!("This looks like an {other} key, not an {name} key: {name} keys start with {prefix}."),
        _ => format!("This doesn't look like an {name} key: they start with {prefix}. Check that you copied the whole key."),
    })
}

/// Atomic write (temp + rename) of the whole map, mode 0600 on unix from creation.
pub fn set_key_in(dir: &std::path::Path, provider: &str, key: Option<&str>) -> Result<(), String> {
    use std::io::Write as _;
    let mut keys = load_keys_in(dir);
    match key.map(clean_key).filter(|k| !k.is_empty()) {
        Some(k) => {
            keys.0.insert(provider.to_string(), k);
        }
        None => {
            keys.0.remove(provider);
        }
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't save the key: {}", e.kind()))?;
    let tmp = dir.join(format!("{KEYS_FILE}.tmp"));
    let path = dir.join(KEYS_FILE);
    let body = serde_json::to_vec(&keys).map_err(|_| "Couldn't save the key.".to_string())?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let res = (|| -> std::io::Result<()> {
        let mut f = opts.open(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(&body)?;
        f.sync_all()?;
        std::fs::rename(&tmp, &path)
    })();
    res.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't save the key: {}", e.kind())
    })
}

/// Pure resolution: saved key, then env var, then (cloud) the credentials file under `home`.
fn resolve_key(
    cfg: &AiCfg,
    saved: &Keys,
    env: &dyn Fn(&str) -> Option<String>,
    home: Option<&std::path::Path>,
) -> Option<(String, KeySource)> {
    let var = cfg.key_env()?;
    if let Some(k) = saved.get(&cfg.provider) {
        return Some((k.to_string(), KeySource::Saved));
    }
    if let Some(k) = env(var).filter(|k| !k.is_empty()) {
        return Some((k, KeySource::Env(var)));
    }
    if cfg.provider == "cloud"
        && let Some(bytes) = home.and_then(|h| std::fs::read(h.join(CLOUD_KEY_FILE)).ok())
        && let Ok(v) = serde_json::from_slice::<Value>(&bytes)
        && let Some(k) = v.get("apiKey").and_then(Value::as_str)
        && !k.is_empty()
    {
        return Some((k.to_string(), KeySource::CredentialsFile));
    }
    None
}

/// The signed-in account the hosted AI is charged to: the server's relay address and a way to get a fresh access token.
/// The app keeps this current each frame; an account that is not signed in leaves it empty.
type TokenSource = std::sync::Arc<dyn Fn() -> Option<String> + Send + Sync>;
static ACCOUNT_AI: std::sync::Mutex<Option<(String, TokenSource)>> = std::sync::Mutex::new(None);

pub fn set_account_ai(account: Option<(String, TokenSource)>) {
    if let Ok(mut a) = ACCOUNT_AI.lock() {
        *a = account;
    }
}

/// True when a signed-in account is there to pay for the hosted AI.
pub fn account_ai_ready() -> bool {
    ACCOUNT_AI.lock().is_ok_and(|a| a.is_some())
}

fn account_base() -> String {
    ACCOUNT_AI.lock().ok().and_then(|a| a.as_ref().map(|(b, _)| format!("{}/ai", b.trim_end_matches('/')))).unwrap_or_default()
}

fn account_token() -> Option<String> {
    let src = ACCOUNT_AI.lock().ok().and_then(|a| a.as_ref().map(|(_, t)| t.clone()))?;
    src()
}

/// The API key for a request, resolved at request time. Never logged or echoed.
fn request_key(cfg: &AiCfg) -> Option<String> {
    if let Some(op) = &cfg.operation { return op.key(); }
    // The hosted AI is charged to the signed-in account, so it carries that account's access token.
    if cfg.provider == "account" {
        return account_token();
    }
    resolve_key(cfg, &load_keys(), &|v| std::env::var(v).ok(), home_dir().as_deref()).map(|(k, _)| k)
}

/// The listing/probe URL for a provider: Ollama's tags, the relay's health route, else `/models`.
fn list_url(cfg: &AiCfg, base: &str) -> String {
    match cfg.provider.as_str() {
        "ollama" => format!("{base}/api/tags"),
        // The relay serves one model and has no /models route; its health route proves it is up.
        "workers" | "account" => format!("{base}/health"),
        _ => format!("{base}/models"),
    }
}

/// What the key test asks for: a URL, and a JSON body when it is a POST.
///
/// A model list that is public answers any key (or none), so it can't test one. OpenRouter's `/key`
/// route answers only a real key. Ollama Cloud's lists are public and it has no such route, so its
/// key is tried with the same chat request writing uses, capped at one token.
fn probe(cfg: &AiCfg, base: &str) -> (String, Option<Value>) {
    match cfg.provider.as_str() {
        "openrouter" => (format!("{base}/key"), None),
        "cloud" => (
            format!("{base}/chat/completions"),
            Some(json!({
                "model": cfg.model,
                "messages": [{"role": "user", "content": "Reply with OK."}],
                "max_tokens": 1,
                "stream": false,
            })),
        ),
        _ => (list_url(cfg, base), None),
    }
}

/// What a key test's HTTP status means. `tried_model` is set when the test was a chat request.
fn probe_result(status: u16, tried_model: Option<&str>) -> Result<(), String> {
    match (status, tried_model) {
        (200..=299, _) => Ok(()),
        (401 | 403, _) => Err("Key rejected (401).".to_string()),
        (404, Some(model)) => Err(format!("the server has no model called {model}")),
        (404, None) => Err("Reached the server, but it has no /models endpoint (404). The key may still work.".to_string()),
        (429, _) => Err("the AI is busy or at its usage limit right now".to_string()),
        (n, _) => Err(format!("The server answered {n}.")),
    }
}

/// Cheap authenticated probe for the key's AI (Settings "Test connection", and a key just saved).
/// Blocking; call from a thread. The reply never contains the key.
#[cfg(not(target_arch = "wasm32"))]
pub fn test_connection(cfg: &AiCfg) -> Result<(), String> {
    let base = cfg.base.trim_end_matches('/');
    if base.is_empty() {
        return Err("Set a base URL first.".to_string());
    }
    let (url, body) = probe(cfg, base);
    let key = request_key(cfg);
    let auth = key.map(|k| format!("Bearer {k}"));
    let resp = match &body {
        Some(body) => {
            let mut req = agent().post(&url).header("Content-Type", "application/json");
            if let Some(a) = &auth { req = req.header("Authorization", a); }
            req.send(body.to_string())
        }
        None => {
            let mut req = agent().get(&url);
            if let Some(a) = &auth { req = req.header("Authorization", a); }
            req.call()
        }
    }
    .map_err(|_| format!("Can't reach {base}."))?;
    probe_result(resp.status().as_u16(), body.as_ref().map(|_| cfg.model.as_str()))
}

/// Browser probe: the same GET, awaited through `fetch`.
#[cfg(target_arch = "wasm32")]
pub async fn test_connection_async(cfg: &AiCfg) -> Result<(), String> {
    let base = cfg.base.trim_end_matches('/');
    if base.is_empty() {
        return Err("Set a base URL first.".to_string());
    }
    let (url, body) = probe(cfg, base);
    let status = fetch_status_async(&url, request_key(cfg).as_deref(), body.as_ref().map(Value::to_string).as_deref())
        .await
        .map_err(|e| cloud_error_hint(cfg, e))?;
    probe_result(status, body.as_ref().map(|_| cfg.model.as_str()))
}

/// Adds the relay instruction when a browser cannot reach Ollama Cloud.
fn cloud_error_hint(cfg: &AiCfg, err: String) -> String {
    if cfg!(target_arch = "wasm32") && cfg.provider == "cloud" {
        format!(
            "{err} If the relay is not running, start it once with `node tools/relay.js`; if the \
             browser asked for local-network access, choose Allow."
        )
    } else {
        err
    }
}

#[cfg(target_arch = "wasm32")]
async fn fetch_status_async(url: &str, key: Option<&str>, body: Option<&str>) -> Result<u16, String> {
    use wasm_bindgen::JsCast as _;
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let headers = web_sys::Headers::new().map_err(js)?;
    if let Some(k) = key {
        headers.set("Authorization", &format!("Bearer {k}")).map_err(js)?;
    }
    let init = web_sys::RequestInit::new();
    match body {
        Some(body) => {
            headers.set("Content-Type", "application/json").map_err(js)?;
            init.set_method("POST");
            init.set_body(&wasm_bindgen::JsValue::from_str(body));
        }
        None => init.set_method("GET"),
    }
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_headers(&headers);
    let signal = web_sys::AbortSignal::timeout_with_u32(30_000);
    init.set_signal(Some(&signal));
    let window = web_sys::window().ok_or("no window")?;
    let promise = window.fetch_with_str_and_init(url, &init);
    let resp = wasm_bindgen_futures::JsFuture::from(promise).await.map_err(|_| {
        format!("Can't reach {url}. The server may be off, or it does not allow requests from this page (CORS).")
    })?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|_| "not a response".to_string())?;
    Ok(resp.status())
}

/// Model ids from a `/models` (OpenAI shape) or `/api/tags` (Ollama) reply.
pub fn parse_models(provider: &str, v: &Value) -> Vec<String> {
    let (rows, key) = if provider == "ollama" {
        (v["models"].as_array(), "name")
    } else {
        (v["data"].as_array(), "id")
    };
    let mut ids: Vec<String> = rows
        .into_iter()
        .flatten()
        .filter_map(|m| m.get(key).and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The models the server lists. Blocking; call from a thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn list_models(cfg: &AiCfg) -> Result<Vec<String>, String> {
    // The relay serves exactly one model: nothing to list.
    if cfg.is_relay() {
        return Ok(vec![cfg.model.clone()]);
    }
    let base = cfg.base.trim_end_matches('/');
    if base.is_empty() {
        return Err("Set a base URL first.".to_string());
    }
    let url = list_url(cfg, base);
    let mut req = agent().get(&url);
    if let Some(k) = request_key(cfg) {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let mut resp = req.call().map_err(|_| format!("Can't reach {base}."))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(|e| format!("Bad reply from {base}: {e}"))?;
    if !(200..300).contains(&status) {
        return Err(format!("The server answered {status}."));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{base} did not answer with JSON ({e})"))?;
    Ok(parse_models(&cfg.provider, &v))
}

/// Browser model list: the same GET, awaited through `fetch`.
#[cfg(target_arch = "wasm32")]
pub async fn list_models_async(cfg: &AiCfg) -> Result<Vec<String>, String> {
    let base = cfg.base.trim_end_matches('/');
    if base.is_empty() {
        return Err("Set a base URL first.".to_string());
    }
    let url = list_url(cfg, base);
    let v = get_json_async(&url, request_key(cfg).as_deref())
        .await
        .map_err(|e| cloud_error_hint(cfg, e))?;
    Ok(parse_models(&cfg.provider, &v))
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn get_json_async(url: &str, key: Option<&str>) -> Result<Value, String> {
    use wasm_bindgen::JsCast as _;
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let headers = web_sys::Headers::new().map_err(js)?;
    if let Some(k) = key {
        headers.set("Authorization", &format!("Bearer {k}")).map_err(js)?;
    }
    let init = web_sys::RequestInit::new();
    init.set_method("GET");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_headers(&headers);
    let signal = web_sys::AbortSignal::timeout_with_u32(30_000);
    init.set_signal(Some(&signal));
    let window = web_sys::window().ok_or("no window")?;
    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map_err(|_| {
            format!("Can't reach {url}. The server may be off, or it does not allow requests from this page (CORS).")
        })?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|_| "not a response".to_string())?;
    let status = resp.status();
    let text = wasm_bindgen_futures::JsFuture::from(resp.text().map_err(js)?)
        .await
        .map_err(js)?
        .as_string()
        .unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(format!("{url} answered {status}."));
    }
    serde_json::from_str(&text).map_err(|e| format!("{url} did not answer with JSON ({e})"))
}

/// Pending work and a single batch session. Neither is persisted with the app's settings.
#[derive(Default)]
pub struct Ai {
    job: Option<Receiver<(AiCfg, Result<Converted,String>)>>,
    batch: Option<AiCfg>,
    batch_pages: usize,
    cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The source document the next page belongs to, and what its earlier pages printed (document key, last page read).
    document: Option<String>,
    context: Option<(String, usize, crate::ditto::DocContext)>,
    reading: Option<(String, usize)>,
}
impl Ai {
    /// Names the source document of the next page (a PDF's pages share one), or `None` for a stand-alone photo.
    pub fn set_document(&mut self, document: Option<String>) { self.document = document; }
    /// The staged source owns its retry state. Another document or import
    /// view may have used this converter since the preceding page was read.
    pub(crate) fn resume_page(&mut self, page: Option<(String, usize)>, previous: Option<crate::ditto::DocContext>) -> usize {
        let (document, number) = page.map_or((None, 1), |(id, n)| (Some(id), n));
        self.context = previous
            .filter(|c| number > 1 && Some(&c.document) == document.as_ref())
            .map(|c| (c.document.clone(), number - 1, c));
        self.set_document(document);
        number
    }

    pub(crate) fn context_after(&self, id: &str, page: usize) -> Option<&crate::ditto::DocContext> {
        self.context.as_ref().filter(|(key, n, _)| key == id && *n == page).map(|(_, _, c)| c)
    }

    pub fn start_batch(&mut self, pages: usize) {
        self.batch=None;
        self.batch_pages=pages;
    }
    fn clear_batch(&mut self) { self.batch=None; self.batch_pages=0; self.reading=None; }
    pub fn end_batch(&mut self) { self.clear_batch(); self.context=None; }
    pub fn cancel(&mut self) {
        if let Some(c)=self.cancel.take() { c.store(true,std::sync::atomic::Ordering::Relaxed); }
        if let Some(op)=self.batch.as_ref().and_then(|c|c.operation.as_ref()) { op.cancel(); }
        self.job=None;
        // The previous successful page still belongs to the staged PDF. A retry
        // can use it, but only with the same staging ID and consecutive page.
        self.clear_batch();
    }
    pub fn send_image(&mut self, bytes: Vec<u8>, mime: &str, hint: String, page_no: usize, cfg: &AiCfg, ctx: &egui::Context) {
        let (tx,rx)=channel(); self.job=Some(rx);
        let cfg=self.batch.clone().unwrap_or_else(||cfg.clone());
        let pages=self.batch_pages.max(1);
        let control=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.cancel=Some(control.clone());
        let mime=mime.to_string(); let ctx=ctx.clone();
        // Directions carry only from the immediately preceding page of the SAME document, never across documents.
        let document=self.document.clone();
        let context=document.as_ref().map(|key| match &self.context {
            Some((k,last,c)) if k==key && last+1==page_no => c.clone(),
            _ => crate::ditto::DocContext { document: key.clone(), directions: Vec::new() },
        });
        self.reading=document.map(|key|(key,page_no));
        let work=async move {
            let cfg=if cfg.operation.is_none() {
                match operation::start_controlled(&cfg,"import",pages,control).await {
                    Ok(s)=>s.cfg,
                    Err(e)=> { let _=tx.send((cfg,Err(e))); ctx.request_repaint(); return; }
                }
            } else { cfg };
            let result=convert_page_in_async(&bytes,&mime,&hint,&cfg,page_no,context.as_ref()).await;
            let _=tx.send((cfg,result)); ctx.request_repaint();
        };
        #[cfg(not(target_arch="wasm32"))]
        std::thread::spawn(move || block_on(work));
        #[cfg(target_arch="wasm32")]
        wasm_bindgen_futures::spawn_local(work);
    }
    /// Tests: the next `poll` answers `result`, as a finished background read would.
    #[cfg(test)]
    pub fn finish_for_test(&mut self, cfg: AiCfg, result: Result<Converted,String>) {
        if self.reading.is_none() {
            self.reading = self.document.clone().map(|key| (key, self.context.as_ref().map_or(1, |(_, n, _)| n + 1)));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send((cfg, result));
        self.job = Some(rx);
    }

    pub fn poll(&mut self) -> Option<Result<Converted,String>> {
        let rx=self.job.as_ref()?;
        match rx.try_recv() {
            Ok((cfg,result))=> {
                self.job=None; self.cancel=None;
                match (&result,self.reading.take()) {
                    (Ok(c),Some((key,page))) if !c.doc.questions.is_empty() || c.directions_only() => {
                        let before=match &self.context { Some((k,last,c0)) if *k==key && last+1==page => c0.clone(), _=>crate::ditto::DocContext{document:key.clone(),directions:Vec::new()} };
                        self.context=Some((key,page,before.after_page(page,&c.items).with_trailing(page,&c.raw_reply)));
                    },
                    // A page that failed leaves the document's earlier context where it was.
                    _=> {},
                }
                if self.batch_pages>0 && cfg.operation.is_some() { self.batch=Some(cfg); }
                Some(result)
            },
            Err(TryRecvError::Empty)=>None,
            Err(TryRecvError::Disconnected)=> {self.job=None; Some(Err("The AI job ended without a result.".into()))},
        }
    }
}

/// One round trip: Ollama's native `/api/chat` or an OpenAI-compatible `/chat/completions`.
/// Also the entry point for the headless `VERSHION_CONVERT` path.
pub fn transcribe(bytes: &[u8], mime: &str, cfg: &AiCfg, prompt: &str) -> Result<String, String> {
    transcribe_at(bytes, mime, cfg, prompt, 0.0)
}

fn transcribe_at(bytes: &[u8], mime: &str, cfg: &AiCfg, prompt: &str, temp: f64) -> Result<String, String> {
    match cfg.provider.as_str() {
        "ollama" => ollama_chat(cfg, prompt, &[bytes], temp),
        _ => openai_chat(cfg, prompt, mime, &[bytes], temp),
    }
}

/// A question to the model about one or more PNG images, answered with JSON.
pub fn ask_images(images: &[&[u8]], cfg: &AiCfg, prompt: &str, temp: f64) -> Result<String, String> {
    match cfg.provider.as_str() {
        "ollama" => ollama_chat(cfg, prompt, images, temp),
        _ => openai_chat(cfg, prompt, "image/png", images, temp),
    }
}

// ---------- Find models ----------
//
// "Find models" keeps what this account can use to read a picture. Ollama Cloud and custom
// endpoints: each listed model gets a tiny image and a one-word reply limit, and only the ones that
// answer stay (a free account is refused with 402 on paid models, text-only models refuse the
// image). Local Ollama is not pinged, since that would load every installed model; its own
// `capabilities` say who can see. OpenRouter lists its input modalities, so it is not pinged either.

/// One model a server lists. `vision` is `Some` when the listing itself says.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelInfo {
    pub id: String,
    pub vision: Option<bool>,
}

/// What Find models learned.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checked {
    /// Models to offer, in the order listed.
    pub ok: Vec<String>,
    /// Models left out and why.
    pub left_out: Vec<(String, String)>,
    /// How many the server listed.
    pub total: usize,
}

/// Models past this many are not pinged one by one (a long public list would be slow and rude).
const PROBE_LIMIT: usize = 40;

/// Ids from a listing, with OpenRouter's `architecture.input_modalities` read as the vision flag.
pub fn parse_model_info(provider: &str, v: &Value) -> Vec<ModelInfo> {
    let modal = |id: &str| -> Option<bool> {
        let row = v["data"].as_array()?.iter().find(|m| m.get("id").and_then(Value::as_str) == Some(id))?;
        let mods = row.pointer("/architecture/input_modalities")?.as_array()?;
        Some(mods.iter().any(|m| m.as_str() == Some("image")))
    };
    parse_models(provider, v)
        .into_iter()
        .map(|id| {
            let vision = if provider == "openrouter" { modal(&id) } else { None };
            ModelInfo { id, vision }
        })
        .collect()
}

/// A small picture with something in it, for the ping.
fn probe_png() -> &'static [u8] {
    static P: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let mut img = image::RgbImage::from_pixel(64, 64, image::Rgb([255, 255, 255]));
        for y in 16..48 {
            for x in 16..48 {
                img.put_pixel(x, y, image::Rgb([40, 40, 40]));
            }
        }
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("encode the probe picture");
        out
    })
}

/// The ping: the model's chat endpoint, one picture, a reply of a few tokens at most.
fn probe_request(cfg: &AiCfg, model: &str) -> (String, Value) {
    let base = cfg.base.trim_end_matches('/');
    let png = base64_encode(probe_png());
    let prompt = "Reply with the single word OK.";
    if cfg.provider == "ollama" {
        let body = json!({
            "model": model,
            "messages": [{"role": "user", "content": prompt, "images": [png]}],
            "stream": false,
            "options": {"num_predict": 8},
        });
        (format!("{base}/api/chat"), body)
    } else {
        let body = json!({
            "model": model,
            "stream": false,
            "max_tokens": 8,
            "messages": [{"role": "user", "content": [
                {"type": "text", "text": prompt},
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{png}")}},
            ]}],
        });
        (format!("{base}/chat/completions"), body)
    }
}

/// A few words for why a ping failed, from `post_json`'s "<url> answered <status>: <message>".
pub fn why_not(err: &str) -> String {
    let (status, msg) = match err.split_once(" answered ") {
        Some((_, rest)) => match rest.split_once(": ") {
            Some((s, m)) => (s.trim().parse::<u16>().unwrap_or(0), m),
            None => (rest.trim().parse::<u16>().unwrap_or(0), ""),
        },
        None => (0, err),
    };
    let low = msg.to_ascii_lowercase();
    match status {
        401 => "key refused".to_string(),
        402 => "not on your plan".to_string(),
        403 if low.contains("rolled out") || low.contains("not yet available") => "not available yet".to_string(),
        403 => "not available to you".to_string(),
        400 if low.contains("image") => "text only".to_string(),
        400 => "not a chat model".to_string(),
        404 => "not found".to_string(),
        429 => "busy, try again".to_string(),
        0 => "no answer".to_string(),
        s => format!("error {s}"),
    }
}

/// Folds ping results into what to offer. `results` is in listing order.
fn assemble_checked(total: usize, results: Vec<(String, Result<(), String>)>) -> Checked {
    let mut c = Checked { total, ..Default::default() };
    for (id, r) in results {
        match r {
            Ok(()) => c.ok.push(id),
            Err(e) => c.left_out.push((id, why_not(&e))),
        }
    }
    c
}

/// The line under the picker: how many answered and what was left out.
pub fn checked_note(c: &Checked) -> String {
    let mut note = format!(
        "{} of {} models can read images with your account{}",
        c.ok.len(),
        c.total,
        if c.ok.len() == c.total { ". All are listed." } else { ". Only those are listed." }
    );
    if !c.left_out.is_empty() {
        let shown: Vec<String> = c.left_out.iter().take(4).map(|(id, why)| format!("{id} ({why})")).collect();
        note.push_str(&format!(" Left out: {}", shown.join(", ")));
        if c.left_out.len() > 4 {
            note.push_str(&format!(" and {} more", c.left_out.len() - 4));
        }
        note.push('.');
    }
    note
}

/// The answer to "Find models" when nothing could be kept (usually a wrong key or no connection):
/// the picker keeps its old list rather than going empty.
fn nothing_answered(total: usize, left_out: &[(String, String)]) -> String {
    let refused = left_out.iter().any(|(_, w)| w == "key refused");
    let tail = if refused { ", and the server refused the key. Check the API key." } else { ". Check the key and the connection." };
    format!("None of the {total} models answered{tail}")
}

#[cfg(not(target_arch = "wasm32"))]
fn list_models_json(cfg: &AiCfg) -> Result<Value, String> {
    let base = cfg.base.trim_end_matches('/');
    if base.is_empty() {
        return Err("Set a base URL first.".to_string());
    }
    let url = list_url(cfg, base);
    let mut req = agent().get(&url);
    if let Some(k) = request_key(cfg) {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let mut resp = req.call().map_err(|_| format!("Can't reach {base}."))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(|e| format!("Bad reply from {base}: {e}"))?;
    if !(200..300).contains(&status) {
        return Err(format!("The server answered {status}."));
    }
    serde_json::from_str(&text).map_err(|e| format!("{base} did not answer with JSON ({e})"))
}

/// Local Ollama: does `/api/show` list `vision` among the model's capabilities? `None` when the
/// server is too old to say.
fn show_vision(shown: &Value) -> Option<bool> {
    let caps = shown.get("capabilities")?.as_array()?;
    Some(caps.iter().any(|c| c.as_str() == Some("vision")))
}

/// Find models: the listed models this account can use to read a picture. `progress(done, total)` is
/// called as the pings go. Blocking, so call it off the UI thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn check_models(cfg: &AiCfg, progress: &dyn Fn(usize, usize)) -> Result<Checked, String> {
    // The relay serves one model chosen by the worker; there is nothing to list or ping.
    if cfg.is_relay() {
        return Ok(Checked { ok: vec![cfg.model.clone()], total: 1, ..Default::default() });
    }
    let listing = list_models_json(cfg)?;
    let infos = parse_model_info(&cfg.provider, &listing);
    let total = infos.len();
    if total == 0 {
        return Err("The server listed no models.".to_string());
    }
    match cfg.provider.as_str() {
        "openrouter" => Ok(checked_from_flags(total, infos.iter().map(|m| (m.id.clone(), m.vision)).collect())),
        "ollama" => {
            let base = cfg.base.trim_end_matches('/');
            let flags = infos
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    progress(i, total);
                    let shown = post_json(&format!("{base}/api/show"), json!({"model": m.id}), None).ok();
                    (m.id.clone(), shown.as_ref().and_then(show_vision))
                })
                .collect();
            Ok(checked_from_flags(total, flags))
        }
        _ if total > PROBE_LIMIT => Ok(checked_from_flags(total, infos.iter().map(|m| (m.id.clone(), None)).collect())),
        _ => {
            let key = request_key(cfg);
            let mut results = Vec::new();
            for (i, m) in infos.iter().enumerate() {
                progress(i, total);
                let (url, body) = probe_request(cfg, &m.id);
                results.push((m.id.clone(), post_json(&url, body, key.as_deref()).map(|_| ())));
            }
            let c = assemble_checked(total, results);
            if c.ok.is_empty() { Err(nothing_answered(total, &c.left_out)) } else { Ok(c) }
        }
    }
}

/// Listing flags into a [`Checked`]: a model the listing says cannot see is left out; one it does not
/// say anything about stays.
fn checked_from_flags(total: usize, flags: Vec<(String, Option<bool>)>) -> Checked {
    let mut c = Checked { total, ..Default::default() };
    for (id, v) in flags {
        match v {
            Some(false) => c.left_out.push((id, "text only".to_string())),
            _ => c.ok.push(id),
        }
    }
    c
}

#[cfg(target_arch = "wasm32")]
pub async fn check_models_async(cfg: &AiCfg, progress: &dyn Fn(usize, usize)) -> Result<Checked, String> {
    // The relay serves one model chosen by the worker; there is nothing to list or ping.
    if cfg.is_relay() {
        return Ok(Checked { ok: vec![cfg.model.clone()], total: 1, ..Default::default() });
    }
    let base = cfg.base.trim_end_matches('/');
    if base.is_empty() {
        return Err("Set a base URL first.".to_string());
    }
    let url = list_url(cfg, base);
    let listing = get_json_async(&url, request_key(cfg).as_deref()).await.map_err(|e| cloud_error_hint(cfg, e))?;
    let infos = parse_model_info(&cfg.provider, &listing);
    let total = infos.len();
    if total == 0 {
        return Err("The server listed no models.".to_string());
    }
    match cfg.provider.as_str() {
        "openrouter" => Ok(checked_from_flags(total, infos.iter().map(|m| (m.id.clone(), m.vision)).collect())),
        "ollama" => {
            let mut flags = Vec::new();
            for (i, m) in infos.iter().enumerate() {
                progress(i, total);
                let shown = post_json_async(&format!("{base}/api/show"), &json!({"model": m.id}), None).await.ok();
                flags.push((m.id.clone(), shown.as_ref().and_then(show_vision)));
            }
            Ok(checked_from_flags(total, flags))
        }
        _ if total > PROBE_LIMIT => Ok(checked_from_flags(total, infos.iter().map(|m| (m.id.clone(), None)).collect())),
        _ => {
            let key = request_key(cfg);
            let mut results = Vec::new();
            for (i, m) in infos.iter().enumerate() {
                progress(i, total);
                let (url, body) = probe_request(cfg, &m.id);
                results.push((m.id.clone(), post_json_async(&url, &body, key.as_deref()).await.map(|_| ())));
            }
            let c = assemble_checked(total, results);
            if c.ok.is_empty() { Err(nothing_answered(total, &c.left_out)) } else { Ok(c) }
        }
    }
}

/// One message of a multi-turn chat (the figure agent's loop). `role` is "system", "user",
/// "assistant" or "tool"; `images` are PNG bytes shown to the model alongside `text`.
#[derive(Clone, Debug)]
pub struct Turn {
    pub role: &'static str,
    pub text: String,
    pub images: Vec<Vec<u8>>,
    pub mime: String,
    /// An assistant turn's function calls (native tool calling).
    pub calls: Vec<ToolCall>,
    /// A "tool" turn: the call whose result `text` is.
    pub answers: Option<ToolCall>,
}

/// One function call a model asked for: `args` is the arguments object.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

/// A reply that may call tools instead of (or besides) answering in text.
#[derive(Clone, Debug, Default)]
pub struct ChatReply {
    pub text: String,
    pub calls: Vec<ToolCall>,
}

impl Turn {
    pub fn new(role: &'static str, text: impl Into<String>) -> Turn {
        Turn { role, text: text.into(), images: Vec::new(), mime: "image/png".into(), calls: Vec::new(), answers: None }
    }
    /// The assistant's turn that called tools.
    pub fn calling(text: impl Into<String>, calls: Vec<ToolCall>) -> Turn {
        Turn { calls, ..Turn::new("assistant", text) }
    }

    /// The result of one tool call.
    pub fn tool_result(call: &ToolCall, text: impl Into<String>) -> Turn {
        Turn { answers: Some(call.clone()), ..Turn::new("tool", text) }
    }
}

/// A whole conversation in, the model's JSON reply out. Same providers and keys as [`transcribe`].
pub fn chat_turns(cfg: &AiCfg, turns: &[Turn], temp: f64) -> Result<String, String> {
    #[cfg(not(target_arch = "wasm32"))]
    { block_on(chat_turns_async(cfg, turns, temp)) }
    #[cfg(target_arch = "wasm32")]
    { let _ = (cfg, turns, temp); Err("Use the async AI API in the browser.".into()) }
}

#[allow(dead_code)]
pub(crate) async fn figure_turn_async(cfg: &AiCfg, turns: &[Turn], saved: &mut std::collections::BTreeMap<usize,Value>) -> Result<String,String> {
    engine::figure(cfg,turns,saved).await
}

pub(crate) async fn figure_turn_traced_async(cfg: &AiCfg, turns: &[Turn], saved: &mut std::collections::BTreeMap<usize,Value>, provider_reply: &mut Option<Value>) -> Result<String,String> {
    engine::figure_traced(cfg,turns,saved,provider_reply).await
}

/// The selected model reply is captured before output-envelope or schema validation.
/// This trace excludes HTTP headers, credentials and image data.
pub(crate) async fn chat_message_traced_async(cfg: &AiCfg, turns: &[Turn], temp: f64, provider_reply: &mut Option<Value>) -> Result<Value,String> {
    engine::chat_message_traced(cfg,turns,temp,provider_reply).await
}

pub(crate) async fn chat_turns_traced_async(cfg: &AiCfg, turns: &[Turn], temp: f64, provider_reply: &mut Option<Value>) -> Result<String,String> {
    engine::chat_traced(cfg,turns,temp,provider_reply).await
}

pub async fn chat_turns_async(cfg: &AiCfg, turns: &[Turn], temp: f64) -> Result<String, String> {
    engine::chat(cfg, turns, temp).await
}

/// [`chat_turns`] with a free-text reply (no JSON mode), for answers that are mostly code.
pub fn chat_turns_text(cfg: &AiCfg, turns: &[Turn], temp: f64) -> Result<String, String> {
    #[cfg(not(target_arch = "wasm32"))]
    { block_on(chat_turns_text_async(cfg, turns, temp)) }
    #[cfg(target_arch = "wasm32")]
    { let _ = (cfg, turns, temp); Err("Use the async AI API in the browser.".into()) }
}

/// The browser's [`chat_turns_text`].
pub async fn chat_turns_text_async(cfg: &AiCfg, turns: &[Turn], temp: f64) -> Result<String, String> {
    engine::chat_free(cfg, turns, temp, None).await.map(|reply| reply.text)
}

/// A conversation with function tools (`tools` is the "tools" array, the same shape for Ollama
/// and OpenAI-style APIs): free text and any calls back.
pub fn chat_turns_tools(cfg: &AiCfg, turns: &[Turn], temp: f64, tools: &Value) -> Result<ChatReply, String> {
    #[cfg(not(target_arch = "wasm32"))]
    { block_on(chat_turns_tools_async(cfg, turns, temp, tools)) }
    #[cfg(target_arch = "wasm32")]
    { let _ = (cfg, turns, temp, tools); Err("Use the async AI API in the browser.".into()) }
}

/// The browser's [`chat_turns_tools`].
pub async fn chat_turns_tools_async(cfg: &AiCfg, turns: &[Turn], temp: f64, tools: &Value) -> Result<ChatReply, String> {
    engine::chat_free(cfg, turns, temp, Some(tools)).await
}

/// A router model (openrouter/free, openrouter/auto) names the model that actually answered;
/// DAD_LOG_SERVED prints it (never set in the browser).
fn log_served(cfg: &AiCfg, reply: &Value) {
    if std::env::var_os("DAD_LOG_SERVED").is_some()
        && let Some(served) = reply.get("model").and_then(Value::as_str)
        && served != cfg.model
    {
        eprintln!("served-by: {served}");
    }
}

/// A JSON POST through the browser's fetch, for other modules (the D.A.D engine).
#[cfg(target_arch = "wasm32")]
pub async fn post_json_browser(url: &str, body: &Value) -> Result<Value, String> {
    post_json_async(url, body, None).await
}

/// What one converted page yields.
#[derive(Debug)]
pub struct Converted {
    pub doc: crate::formats::ImportDoc,
    /// Skipped questions, dropped figures, figures kept as plain images.
    pub warnings: Vec<String>,
    /// Pictures cropped from the page, and how many of those became editable Figures-tab figures.
    pub cropped: usize,
    pub redrawn: usize,
    /// Source reply and figure execution evidence for isolated import evaluations.
    pub raw_reply: String,
    pub figure_runs: Vec<FigureImportTrace>,
    /// One entry per raw item of the reply (dropped ones included), keyed to this page's `doc.questions`.
    pub items: Vec<crate::ditto::SourceItem>,
    /// The earlier-page directions this page was read with; none when it was read on its own.
    pub context: Option<crate::ditto::DocContext>,
    /// The full-page/crop scope check, separate from a figure model judging its own redraw.
    pub source_box_review: Option<SourceBoxReviewTrace>,
    pub direction_review: Option<DirectionReviewTrace>,
}

impl Converted {
    pub(crate) fn directions_only(&self) -> bool {
        self.context.is_some() && self.doc.questions.is_empty() && self.items.is_empty()
            && crate::ditto::is_directions_page(&self.raw_reply)
    }
}

fn source_review_contact_sheet(previews: &[(usize, String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    if previews.is_empty() { return Err("No readable source crops for a contact sheet.".into()); }
    let columns = previews.len().min(3);
    let rows = previews.len().div_ceil(columns);
    let (cell_w, cell_h) = (420.0, 360.0);
    let mut doc = crate::figures::svg::Doc::new(columns as f64 * cell_w, rows as f64 * cell_h);
    doc.rect(0.0, 0.0, columns as f64 * cell_w, rows as f64 * cell_h, "#fff", "none", 0.0);
    let mut tiles = Vec::new();
    for (tile, (_, label, png)) in previews.iter().enumerate() {
        let image = image::load_from_memory(png).map_err(|e| format!("Source crop could not be decoded: {e}"))?;
        let scale = (400.0 / image.width().max(1) as f64).min(310.0 / image.height().max(1) as f64);
        let (w, h) = (image.width() as f64 * scale, image.height() as f64 * scale);
        let (left, top) = ((tile % columns) as f64 * cell_w, (tile / columns) as f64 * cell_h);
        doc.text(left + 10.0, top + 25.0, 18.0, "start", &format!("{}. Source question {label}", tile + 1));
        tiles.push((image, w.round().max(1.0) as u32, h.round().max(1.0) as u32,
            (left + (cell_w - w) / 2.0).round() as i64, (top + 40.0 + (310.0 - h) / 2.0).round() as i64));
    }
    let captions = crate::figures::to_png(&doc.finish(), 1.0).map_err(|e| format!("Source crop captions could not be rendered: {e}"))?;
    let mut canvas = image::load_from_memory(&captions).map_err(|e| format!("Source crop canvas could not be decoded: {e}"))?.to_rgba8();
    // The SVG rasterizer intentionally does not resolve embedded raster hrefs. Compose the
    // actual source pixels directly, so the model never receives an apparently valid blank sheet.
    for (image, w, h, x, y) in tiles {
        let tile = image.resize_exact(w, h, image::imageops::FilterType::Lanczos3).to_rgba8();
        image::imageops::overlay(&mut canvas, &tile, x, y);
    }
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(canvas).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| format!("Source crop contact sheet could not be encoded: {e}"))?;
    Ok(png)
}

#[derive(Debug, serde::Serialize)]
pub struct FigureImportTrace {
    pub executions:Vec<crate::figure_agent::ExecutionTrace>,
    pub question_index: usize,
    /// Set when the run redrew one of the question's answer choices rather than its own picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choice: Option<ChoiceRef>,
    pub sees: Option<String>,
    pub steps: Vec<crate::figure_agent::StepLog>,
    pub spec: Option<crate::model::FigureSpec>,
    pub review: Option<crate::figure_agent::Verdict>,
    pub accepted: bool,
    pub note: String,
    pub error: Option<String>,
    pub failure: Option<FigureFailure>,
}

fn figure_import_verified(run: &crate::figure_agent::AgentRun) -> bool {
    run.error.is_none()
        && run.declined.is_none()
        && run.spec.is_some()
        && run.png.is_some()
        && run.review.as_ref().is_some_and(|v| v.matches)
        && run.steps.iter().any(|s| s.tool == "render_figure")
}

/// Blocking wrapper around the common page workflow; the UI calls it on a worker thread.
pub fn convert_page(bytes: &[u8], mime: &str, hint: &str, cfg: &AiCfg, page_no: usize) -> Result<Converted, String> {
    #[cfg(not(target_arch = "wasm32"))]
    { block_on(convert_page_async(bytes, mime, hint, cfg, page_no)) }
    #[cfg(target_arch = "wasm32")]
    { let _ = (bytes,mime,hint,cfg,page_no); Err("Use the async conversion API in the browser.".into()) }
}

pub fn convert_page_chat(bytes: &[u8], mime: &str, hint: &str, cfg: &AiCfg, page_no: usize) -> Result<Converted, String> {
    #[cfg(not(target_arch = "wasm32"))]
    { block_on(convert_page_chat_async(bytes, mime, hint, cfg, page_no)) }
    #[cfg(target_arch = "wasm32")]
    { let _ = (bytes,mime,hint,cfg,page_no); Err("Use the async conversion API in the browser.".into()) }
}

/// Pages read at the same time. Each page is its own chat request (about 20 s on the relay), so a
/// document takes roughly the time of its slowest page plus one more per `PAGE_PARALLEL` pages.
/// `VERSHION_AI_PARALLEL` overrides it (used to measure the best value).
#[cfg(not(target_arch = "wasm32"))]
fn page_parallel() -> usize {
    crate::env_var("VERSHION_AI_PARALLEL").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| *n > 0).unwrap_or(PAGE_PARALLEL)
}
#[cfg(not(target_arch = "wasm32"))]
const PAGE_PARALLEL: usize = 12;

/// Every page of a document, a few at a time. Each page is one chat request, not an import job: the
/// relay's background job was cut off after about a page (the platform cancels work that outlives
/// the request that started it), and one request per page needs no polling. `progress(done, total)`
/// reports pages as they finish; results come back in page order. A page's figure cropping and
/// fitting run on the same worker thread right after its read.
#[cfg(not(target_arch = "wasm32"))]
pub fn convert_pages(pages: &[Vec<u8>], hint: &str, cfg: &AiCfg, progress: &(dyn Fn(usize, usize) + Sync)) -> Vec<Result<Converted, String>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let total = pages.len();
    let started = match begin_service(cfg, "import", total) {
        Ok(s) => s,
        Err(e) => return (0..total).map(|_| Err(e.clone())).collect(),
    };
    let cfg = &started.cfg;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<Result<Converted, String>>>> = (0..total).map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|sc| {
        for _ in 0..page_parallel().min(total) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(png) = pages.get(i) else { break };
                    let r = convert_page_chat(png, "image/png", hint, cfg, i + 1);
                    *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                    progress(done.fetch_add(1, Ordering::SeqCst) + 1, total);
                }
            });
        }
    });
    slots.into_iter().map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()).unwrap_or_else(|| Err("page was not read".into()))).collect()
}

/// The request that asks the figure agent to redraw one cropped picture. The question text is context only.
fn figure_request(stem: &str, rejected: &str) -> String {
    let context = if stem.trim().is_empty() || stem == crate::ditto::UNRESOLVED_TASK { "(the task is not visible on the page)".to_string() } else { stem.to_string() };
    let mut s = format!("Recreate only the printed figure in this worksheet crop. The question text below is context only and is NOT part of the picture: never use any of it as a title, label or caption unless that exact text is visibly printed inside the crop. Question context: {context}\n\nPreserve every given label, value, curve, point and scale exactly as printed, and keep blank graph axes blank. Copy each label's letter case from the crop, in both directions: a printed lowercase u stays u and a printed capital Y stays Y, since the question names them that way. Do not solve the question or add answers, solution shading, highlights or a title the crop does not show; leave any answer, solution or title option off unless the crop shows it. Use a registered figure generator and render it before finishing; decline if it cannot faithfully represent the source.");
    if !rejected.is_empty() {
        s.push_str(&format!("\n\nYour previous figure was rejected: {rejected}. Redraw it from what is printed in the crop."));
    }
    s
}

fn figure_request_for_item(stem: &str, rejected: &str, printed_label: Option<&str>) -> String {
    figure_request_for_item_with(stem, rejected, printed_label, cheap::cheap_flag(cheap::LABEL_CHECK))
}

/// [`figure_request_for_item`] with the `CHEAPIMPORT_LABEL_CHECK` flag passed in. On, the request
/// also states the caption rule (`figure_agent::cheap_figure::CAPTION_RULE`); off, it is unchanged.
fn figure_request_for_item_with(stem: &str, rejected: &str, printed_label: Option<&str>, label_check: bool) -> String {
    let mut request = figure_request(stem, rejected);
    if label_check {
        request.push_str(&format!("\n{}", crate::figure_agent::CAPTION_RULE));
    }
    if let Some(marker) = source_item_marker(printed_label) {
        request.push_str(&format!("\nApplication-owned source identification: {marker} is the external worksheet item number, not a diagram label. A padded crop or unverified source observation may include it; do not print that item marker in the recreated figure. Exception: when the same number is printed inside the drawing beside one of its rows or parts (a numbered row of a ladder or table, a numbered leader), it is also that row's label: draw it there exactly as printed, like the other row numbers. Preserve actual dimensions, variables and point names."));
    }
    request.push_str("\nFor supplied scatter plots preserve marker size relative to grid spacing and visible mark-to-mark and mark-to-axis touching/overlap, as well as plotted positions. Do not move data points to compensate for marker sizes or frame proportions.");
    request.push_str("\nA padded crop can include, at its edges, ink that belongs to the page around this picture: a neighbouring option's axis letter or option label, a caption or prompt printed beside the figure (\"sec θ\", \"Find x\"), or question words. That is not part of this figure: draw only the ink of this picture's own figure. This picture's own labels stay, wherever they sit: its axis letters (an x or y at the end of its own axis), axis titles, tick labels, vertex and point names, and measures, even when they lie near the crop edge (holdout v18: answer graphs lost their own x labels).");
    request.push_str("\nCount the tick marks on each axis of the crop, including unlabelled minor ticks between numbered ones, and make the recreated axis show the same number of ticks at the same spacing; numbered labels alone do not fix the tick count.");
    request.push_str(" In coordinate-grid, x_tick_marks and y_tick_marks draw physical tick strokes at their axis step. Use them on axes that show separate tick strokes at each step, even when a grid or numbers are also present.");
    // Holdout v23: trig answer-option graphs lost the unnumbered ticks at y = 1 and -1 that tell the
    // options apart; a scatter grid drew 10 small squares per unit where the page prints 5.
    // Holdout v24, UW Math 124: a smooth printed graph redrawn as a coarse broken line gained corners
    // at x = -4, 5 and 8, which read as places where f' is undefined.
    // Holdout v28: dashed force arrows lost their heads, a dashed line at x = 7 became a grid line, and a
    // parabola lost the arrowheads at its ends.
    request.push_str(" Keep every arrowhead the picture prints, on dashed lines and at curve ends as well as on solid lines, since a head gives a direction or says the curve goes on. A dashed line drawn on a graph (an asymptote, a boundary, x = 7) is its own line in its own dash style, never folded into the grid.");
    // Holdouts v24 and v27: answer-option graphs lost the italic "x" printed at the end of the x-axis.
    request.push_str(" An axis letter printed at the end of an axis (an italic x or y) is a label of this picture: draw it in every graph that prints it, answer-option graphs included.");
    request.push_str(" Draw a smooth printed curve smooth: use enough points (or a curve path) that it shows no corner, and put a corner or cusp only where the printed curve has one, since a corner changes where the function is differentiable.");
    request.push_str(" An axis that prints no numbers still keeps every tick it shows: a short tick at 1 and -1 on an unnumbered axis marks the height that tells answer options apart. Likewise count the small grid squares between two numbered gridlines and draw that same number of subdivisions.");
    request.push_str("\nWhen source scale numbers are printed directly over gridlines without white backing, coordinate-grid's number_halo=false can preserve that grid/label contact. Read each sign literally; a nearby grid stub is not an extra minus sign. Use the option only to match the source, not to change supplied tick values.");
    request
}

fn source_item_marker(label: Option<&str>) -> Option<String> {
    let number = label?.trim().trim_matches(|c: char| c == '(' || c == ')' || c == '.');
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) { return None; }
    Some(format!("{})", number.parse::<u64>().ok()?))
}

/// A whole external item token in displayed text, not an internal node ID or dimension.
fn copied_source_item_marker(spec: &crate::model::FigureSpec, printed_label: Option<&str>) -> Option<String> {
    fn visit(value: &Value, marker: &str) -> bool {
        match value {
            Value::Array(values) => values.iter().any(|v| visit(v, marker)),
            Value::Object(fields) => fields.iter().any(|(key, value)| {
                let visible = !fields.get(&format!("{key}_mode")).is_some_and(|m| m == "None");
                let text_field = matches!(key.as_str(), "text" | "label" | "title" | "caption")
                    || key.starts_with("name_") || key.ends_with("label");
                if visible && text_field && value.as_str().is_some_and(|s| plain(s) == marker) { return true; }
                if key == "diagram" && let Some(s) = value.as_str()
                    && let Ok(diagram) = serde_json::from_str::<Value>(s) { return visit(&diagram, marker); }
                (value.is_object() || value.is_array()) && visit(value, marker)
            }),
            _ => false,
        }
    }
    let marker = source_item_marker(printed_label)?;
    visit(&json!(spec.params), &marker).then(|| format!("a printed label {marker:?} copies the external worksheet item number rather than a figure given"))
}

pub(crate) fn plain(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '$').map(|c| if c == '\u{2212}' || c == '\u{2013}' { '-' } else { c }).collect::<String>().to_lowercase()
}

/// The question's own lines in [`plain`] form, at least 3 characters each. The short heading lines
/// stacked directly above a pipe table (its title, a spanning column header) are that table's printed
/// text, not question text: a data table is kept both as the stem's table and as its figure, so the
/// figure printing them copies nothing from the question. A sentence above a table is still question text.
pub(crate) fn question_lines(stem: &str) -> Vec<String> {
    let raw: Vec<&str> = stem.lines().collect();
    let heading = |l: &str| { let t = l.trim(); !t.is_empty() && !t.contains(" | ") && t.chars().count() <= 40 && !t.ends_with(['.', '?', ':', '!']) };
    let mut table_text = vec![false; raw.len()];
    for (i, l) in raw.iter().enumerate() {
        if l.contains(" | ") && (i == 0 || !raw[i - 1].contains(" | ")) {
            let mut j = i;
            while j > 0 && i - j < 3 && heading(raw[j - 1]) { j -= 1; table_text[j] = true; }
        }
    }
    raw.iter().enumerate().filter(|(i, _)| !table_text[*i]).map(|(_, l)| plain(l)).filter(|l| l.chars().count() >= 3).collect()
}

/// A visible figure title or caption that repeats a line of the question's own text, which a crop that
/// reached into the question produces. A legitimate printed title is unlikely to equal a stem line.
pub(crate) fn copied_question_text(spec: &crate::model::FigureSpec, stem: &str) -> Option<String> {
    let lines = question_lines(stem);
    for (key, value) in &spec.params {
        let lower = key.to_lowercase();
        if !(lower.contains("title") || lower.contains("caption")) || lower.ends_with("_mode") {
            continue;
        }
        if spec.params.get(&format!("{key}_mode")).and_then(Value::as_str).is_some_and(|m| m == "None") {
            continue;
        }
        let Some(text) = value.as_str().map(str::trim).filter(|t| !t.is_empty()) else { continue };
        if lines.contains(&plain(text)) {
            return Some(format!("its {key} \"{text}\" copies a line of the question text, which is not printed in the picture"));
        }
    }
    None
}

fn record_figure_execution(run: &mut crate::figure_agent::AgentRun, stem: &str, printed_label: Option<&str>, executions: &mut Vec<crate::figure_agent::ExecutionTrace>) -> Option<String> {
    let rejection = run.spec.as_ref().and_then(|spec| copied_question_text(spec, stem).or_else(|| copied_source_item_marker(spec, printed_label)));
    let mut execution = run.take_execution_trace();
    execution.rejection_reason = rejection.clone();
    executions.push(execution);
    rejection
}

/// One cropped picture for an on-demand redraw.
struct FigureJob {
    printed_label: Option<String>,
    stem: String,
    crop: Vec<u8>,
}

/// What one on-demand redraw produced ("Make editable with AI", the headless one-figure redraw).
struct FigureDone {
    run: crate::figure_agent::AgentRun,
    executions: Vec<crate::figure_agent::ExecutionTrace>,
    leak: Option<String>,
    timed_out: bool,
}

impl FigureDone {
    #[cfg(not(target_arch = "wasm32"))]
    fn failed(error: &str) -> Self {
        FigureDone { run: crate::figure_agent::AgentRun { error: Some(error.into()), ..Default::default() }, executions: Vec::new(), leak: None, timed_out: false }
    }
    /// Whether this redraw replaces its crop (the same test the page applies).
    fn passed(&self) -> bool { self.leak.is_none() && figure_import_verified(&self.run) }
}

/// One redraw: the figure agent, and one more try when its title copied the question text.
async fn redraw_figure(job: &FigureJob, cfg: &AiCfg) -> FigureDone {
    let request = figure_request_for_item(&job.stem, "", job.printed_label.as_deref());
    let mut run = crate::figure_agent::run_model_for_question_async(&request, Some(&job.crop), cfg, &job.stem).await;
    let mut executions = Vec::new();
    let mut earlier_steps = Vec::new();
    // A title that copies a line of the question text is how a crop that reached into the question
    // used to look: ask once for the figure as printed, and do not accept it if the text stays.
    let mut leak = record_figure_execution(&mut run, &job.stem, job.printed_label.as_deref(), &mut executions);
    if let Some(problem) = leak.clone() {
        earlier_steps = std::mem::take(&mut run.steps);
        run = crate::figure_agent::run_model_for_question_async(&figure_request_for_item(&job.stem, &problem, job.printed_label.as_deref()), Some(&job.crop), cfg, &job.stem).await;
        leak = record_figure_execution(&mut run, &job.stem, job.printed_label.as_deref(), &mut executions);
    }
    earlier_steps.append(&mut run.steps);
    run.steps = earlier_steps;
    FigureDone { run, executions, leak, timed_out: false }
}

/// One on-demand redraw of one figure crop, exactly as the import redraws it (source reading, figure
/// agent, judge unless `CHEAPIMPORT_NO_JUDGE`, and the title-leak retry). Returns the run, the leak
/// problem if one remained, and whether the import would have accepted it.
#[cfg(not(target_arch = "wasm32"))]
pub fn redraw_one(crop: Vec<u8>, stem: &str, printed_label: Option<&str>, cfg: &AiCfg) -> (crate::figure_agent::AgentRun, Option<String>, bool) {
    let job = FigureJob { printed_label: printed_label.map(str::to_string), stem: stem.to_string(), crop };
    let done = redraw_guarded(|| block_on(redraw_figure(&job, cfg)));
    let passed = done.passed();
    (done.run, done.leak, passed)
}

/// One finished "Make editable with AI" redraw: the run, the leak problem if one remained, whether
/// the import would have accepted it, and the account session it ran in (None on the own key).
pub struct CatalogRedraw {
    pub run: crate::figure_agent::AgentRun,
    pub leak: Option<String>,
    pub passed: bool,
    pub session: Option<String>,
    /// The operation, to report the outcome on (`report_redraw_outcome`).
    cfg: AiCfg,
}

/// "Make editable with AI": one redraw of one crop, as the import redraws it, but limited to the
/// catalog (`catalog_only`) and under a cancel flag that stops any further model request. `service`
/// is `figure`, or `figure_strong` for "Try a stronger model" (the account server picks the model and
/// the price by it); `crate::airedraw::decide` turns the result into a fit or no fit.
#[cfg(not(target_arch = "wasm32"))]
pub fn redraw_catalog_only(crop: Vec<u8>, stem: &str, printed_label: Option<&str>, cfg: &AiCfg, service: &str, question: Option<&str>, cancel: std::sync::Arc<std::sync::atomic::AtomicBool>) -> CatalogRedraw {
    redraw_catalog_only_reported(crop, stem, printed_label, cfg, service, question, cancel, None)
}

/// [`redraw_catalog_only`], handing the session's outcome report to `on_started` as soon as the session is open,
/// so a run that dies (a panic, a lost thread) still has a way to tell the server it failed.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub fn redraw_catalog_only_reported(crop: Vec<u8>, stem: &str, printed_label: Option<&str>, cfg: &AiCfg, service: &str, question: Option<&str>, cancel: std::sync::Arc<std::sync::atomic::AtomicBool>, on_started: Option<Box<dyn FnOnce(OutcomeReport) + Send>>) -> CatalogRedraw {
    use sha2::Digest;
    // the question and the crop's hash ride on the service start for the record only: whether a shipped figure
    // request makes this redraw free the server decides from the picture itself (its own fingerprint, at the
    // first chat turn), never from these
    let crop_sha256: String = sha2::Sha256::digest(&crop).iter().map(|b| format!("{b:02x}")).collect();
    let extra = serde_json::json!({ "question": question, "crop_sha256": crop_sha256 });
    let mut cfg = cfg.clone();
    cfg.catalog_only = true;
    let job = FigureJob { printed_label: printed_label.map(str::to_string), stem: stem.to_string(), crop };
    let service = service.to_string();
    block_on(async move {
        let started = match operation::start_controlled_with(&cfg, &service, 0, cancel, extra).await {
            Ok(s) => s,
            Err(e) => return CatalogRedraw { run: crate::figure_agent::AgentRun { error: Some(e), ..Default::default() }, leak: None, passed: false, session: None, cfg },
        };
        let session = started.cfg.operation.as_ref().and_then(|o| o.session.clone());
        if let Some(f) = on_started {
            f(OutcomeReport { session: session.clone(), cfg: started.cfg.clone() });
        }
        let done = redraw_figure(&job, &started.cfg).await;
        let passed = done.passed();
        // The import's trace keeping moved the source reading into the executions; the catalog-only
        // check reads it (is this geometry?), so the final execution's reading goes back on the run.
        let FigureDone { mut run, mut executions, leak, .. } = done;
        if run.observation.is_none() {
            run.observation = executions.pop().and_then(|e| e.observation);
        }
        CatalogRedraw { run, leak, passed, session, cfg: started.cfg }
    })
}

/// Tells the account server how a redraw session ended (`POST /ai/outcome`): `fit` keeps the charge,
/// `no_fit` or `failed` gives it back (the server limits refunds). Nothing to report on the own key.
#[cfg(not(target_arch = "wasm32"))]
pub fn report_redraw_outcome(done: &CatalogRedraw, outcome: &str) -> Result<Option<Value>, String> {
    done.report_handle().send(outcome)
}

/// Where a redraw's outcome is reported (its session on its server), kept apart from the run so the editor can
/// decide the outcome later (a result it dropped is a failure, not a fit).
#[derive(Clone, Debug)]
pub struct OutcomeReport {
    session: Option<String>,
    cfg: AiCfg,
}

impl OutcomeReport {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn send(&self, outcome: &str) -> Result<Option<Value>, String> {
        let Some(session) = &self.session else { return Ok(None) };
        if !self.cfg.is_relay() {
            return Ok(None);
        }
        let key = request_key(&self.cfg);
        block_on(post_json_async(&format!("{}/outcome", self.cfg.base.trim_end_matches('/')), &json!({ "session": session, "outcome": outcome }), key.as_deref())).map(Some)
    }
}

impl CatalogRedraw {
    pub fn report_handle(&self) -> OutcomeReport {
        OutcomeReport { session: self.session.clone(), cfg: self.cfg.clone() }
    }
}

/// Text of a caught panic payload (`panic!` with a literal or a formatted message).
#[cfg(not(target_arch = "wasm32"))]
fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload.downcast_ref::<&str>().map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

/// One redraw with its panic caught: a generator that panics fails that figure, which keeps its crop like
/// any failed redraw, instead of taking down every other figure and the page with it.
#[cfg(not(target_arch = "wasm32"))]
fn redraw_guarded(f: impl FnOnce() -> FigureDone) -> FigureDone {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|p| FigureDone::failed(&format!("The figure redraw crashed ({}).", panic_text(&*p))))
}

/// Whether an import redraws its figure crops as editable figures. Never on the verSHion account
/// server (owner, 2026-12-04: import is text plus crops; the redraw is "Make editable with AI",
/// priced on its own), nor with `CHEAPIMPORT_NO_REDRAW`. Enforced here in the app only.
pub fn redraws_on_import(cfg: &AiCfg) -> bool {
    cfg.provider != "account" && !crate::ai::cheap::cheap_flag(crate::ai::cheap::NO_REDRAW)
}

/// Parses one page's model reply into questions, crops its pictures and fits them to generators.
async fn finish_page_async(raw: &str, bytes: &[u8], cfg: &AiCfg, page_no: usize, context: Option<&crate::ditto::DocContext>, source_box_review: Option<SourceBoxReviewTrace>) -> Result<Converted, String> {
    let text = extract_import_text(raw);
    if text.is_empty() {
        return Err("The model returned no text.".to_string());
    }
    if !crate::ditto::is_ditto(&text) {
        let doc = crate::formats::detect_and_parse(text.as_bytes(), "converted")?;
        return Ok(Converted { doc, warnings: Vec::new(), cropped: 0, redrawn: 0, raw_reply: raw.into(), figure_runs: Vec::new(), items: Vec::new(), context: context.cloned(), source_box_review, direction_review:None });
    }
    let mut r = crate::ditto::import_text_in(&text, Some(bytes), page_no, "converted", context)?;
    if let Some(review) = &source_box_review { source_scope::mark_unconfirmed(&mut r, review); }
    let mut redrawn = 0;
    let mut figure_runs = Vec::new();
    // Every picture the figure agent redraws: question pictures first, then answer pictures. Each
    // slot keeps its place, so traces and warnings keep the page's order however the jobs run.
    enum Slot { Done(FigureImportTrace), Job(usize) }
    let mut slots: Vec<Slot> = Vec::new();
    let mut jobs: Vec<RedrawJob> = Vec::new();
    let no_redraw = !redraws_on_import(cfg);
    for (i, q) in r.doc.questions.iter_mut().enumerate() {
        if no_redraw || q.image.is_none() || q.figure.is_some() {
            continue;
        }
        let printed_label = r.items.iter().find(|item| item.question_index == Some(i))
            .and_then(|item| item.label.clone());
        let label = printed_label.clone().unwrap_or_else(|| (i + 1).to_string());
        if let Some(item) = r.items.iter().find(|item| item.question_index == Some(i) && item.status == "saved_figure_box_unresolved") {
            // Retain visible source evidence for review, but do not spend figure-tool calls fitting
            // a picture whose scope may include the next problem. A plausible redraw cannot certify it.
            slots.push(Slot::Done(FigureImportTrace { executions:Vec::new(), question_index: i, choice: None, sees: None, steps: Vec::new(), spec: None, review: None, accepted: false,
                note: "Source figure box remains unresolved; figure recreation was not attempted.".into(), error: item.reason.clone(),
                failure: Some(FigureFailure::new("source_scope_unconfirmed", item.reason.as_deref().unwrap_or("The source crop has not been confirmed complete; drawing was not attempted."), None)) }));
            continue;
        }
        let crop = crate::store::read_media(&q.image.as_ref().expect("checked").file).unwrap_or_default();
        if cfg.native_tools {
            slots.push(Slot::Job(jobs.len()));
            jobs.push(RedrawJob { question: i, choice: None, crop, context: q.stem.clone(), printed_label, label });
            continue;
        }
        // Up to 3 attempts: a picture the first generator misses gets another generator.
        match crate::figfit::fit_async_with_retries(&crop, &q.stem, &cfg.with_step("other_figfit"), 3).await {
            Ok(Some(f)) => match crate::store::put_image(&f.png) {
                Ok(img) => {
                    // the crop it replaces stays the original (Back to original, Adjust crop)
                    if let Some(crop) = q.image.take() { crate::store::note_pending_original(&q.id, crop); }
                    q.image = Some(img);
                    q.figure = Some(f.spec);
                    redrawn += 1;
                }
                Err(e) => r.warnings.push(format!("Question {}: couldn't save the redrawn figure ({e}).", i + 1)),
            },
            Ok(None) => r.warnings.push(format!("Question {}: no Figures-tab generator matched its picture, kept the cropped image.", i + 1)),
            Err(e) => r.warnings.push(format!("Question {}: figure fitting failed ({e}), kept the cropped image.", i + 1)),
        }
    }
    // A choice that is a picture (four pie charts as options A-D) is redrawn like a question's
    // picture; its run is recorded with the choice it belongs to.
    if cfg.native_tools && !no_redraw {
        for (i, q) in r.doc.questions.iter().enumerate() {
            let printed_label = r.items.iter().find(|item| item.question_index == Some(i)).and_then(|item| item.label.clone());
            let label = printed_label.clone().unwrap_or_else(|| (i + 1).to_string());
            for (part, ci, a) in choice_slots(&q.kind) {
                let Some(image) = a.image.as_ref().filter(|_| a.figure.is_none()) else { continue };
                let letter = char::from(b'A' + (ci as u8).min(25));
                let context = format!("{}\n[This picture is answer choice {letter}{}.]", q.stem, part.map(|p| format!(" of part {}", char::from(b'a' + (p as u8).min(25)))).unwrap_or_default());
                slots.push(Slot::Job(jobs.len()));
                jobs.push(RedrawJob { question: i, choice: Some(ChoiceRef { part, choice: ci }), crop: crate::store::read_media(&image.file).unwrap_or_default(), context, printed_label: printed_label.clone(), label: format!("{label} choice {letter}") });
            }
        }
    }
    // One printed picture several questions use gives each the same crop: draw it once and reuse
    // the result (holdout v25, Kent State: one graph for 29 questions was redrawn 29 times and
    // the last nine ran out of page time).
    let owner = shared_crop_owners(&jobs);
    let unique: Vec<usize> = (0..jobs.len()).filter(|&j| owner[j] == j).collect();
    let unique_jobs: Vec<RedrawJob> = unique.iter().map(|&j| jobs[j].clone()).collect();
    #[cfg(not(target_arch = "wasm32"))]
    let started = std::time::Instant::now();
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut first = run_redraws(&unique_jobs, cfg).await;
    #[cfg(not(target_arch = "wasm32"))]
    retry_failed_redraws(&unique_jobs, &mut first, started.elapsed().as_secs_f64(), cfg).await;
    let mut ran: Vec<Option<RedrawOutcome>> = first.into_iter().map(|(out, _secs)| Some(out)).collect();
    let mut results: Vec<Option<RedrawOutcome>> = (0..jobs.len()).map(|_| None).collect();
    for j in 0..jobs.len() {
        if owner[j] != j {
            let at = unique.iter().position(|&u| u == owner[j]).expect("owner ran");
            let label = &jobs[owner[j]].label;
            results[j] = ran[at].as_ref().map(|orig| reused_redraw(orig, &jobs[j], label));
        }
    }
    for (at, &j) in unique.iter().enumerate() {
        results[j] = ran[at].take();
    }
    for slot in slots {
        let trace = match slot {
            Slot::Done(trace) => trace,
            Slot::Job(j) => {
                let (redraw, trace) = results[j].take().expect("each job runs once");
                let job = &jobs[j];
                match redraw {
                    Some((img, spec)) => {
                        let q = &mut r.doc.questions[job.question];
                        match job.choice {
                            None => {
                                // the crop it replaces stays the original (Back to original, Adjust crop)
                                if let Some(crop) = q.image.take() { crate::store::note_pending_original(&q.id, crop); }
                                q.image = Some(img);
                                q.figure = Some(spec);
                            }
                            Some(c) => if let Some(a) = choice_mut(&mut q.kind, c) { a.image = Some(img); a.figure = Some(spec); },
                        }
                        redrawn += 1;
                    }
                    None => if let Some(reason) = &trace.failure { r.warnings.push(reason.warning(&job.label)) },
                }
                trace
            }
        };
        figure_runs.push(trace);
    }
    Ok(Converted { doc: r.doc, warnings: r.warnings, cropped: r.figures, redrawn, raw_reply: raw.into(), figure_runs, items: r.items, context: context.cloned(), source_box_review, direction_review:None })
}

type RedrawOutcome = (Option<(crate::model::ImageRef, crate::model::FigureSpec)>, FigureImportTrace);

/// A retry wave runs only when the page so far plus the slowest retried picture's own first run
/// stays within this many seconds (the harness gives each page 1200 s; holdout v15: Broward and
/// CU option pictures failed beside redrawn siblings on pages well inside that, but past the old
/// fixed 240 s redraw-phase gate).
#[cfg(not(target_arch = "wasm32"))]
const RETRY_PAGE_BUDGET_SECS: f64 = 900.0;

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// When the page being converted on this thread started (set by `convert_page_in_async`).
    static PAGE_STARTED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    /// No model call made on this thread may run past this instant (see [`CallDeadline`]).
    static CALL_DEADLINE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Seconds into a page after which its model calls stop: every call is cut to the time left, and
/// none starts with less than [`MIN_CALL_SECS`] to go. A redraw started before the 800 s start
/// deadline makes several calls of up to 300 s each (draw, compare, redraw), so on its own it
/// could still outrun the harness's 1200 s page budget (holdout v20, Pegasys cylinders: the page
/// read in two minutes, then one redraw ran on past 1200 s and the page saved nothing). Cut off
/// here, the redraw fails and keeps its source crop, and the page saves.
#[cfg(not(target_arch = "wasm32"))]
const PAGE_CALL_LIMIT_SECS: u64 = 1110;
/// A model call is not started with less time than this left before the page's call deadline.
#[cfg(not(target_arch = "wasm32"))]
const MIN_CALL_SECS: u64 = 20;
#[cfg(not(target_arch = "wasm32"))]
const PAGE_TIME_LIMIT_CALL: &str = "not sent: the page reached its time limit for model calls";

/// Sets this thread's model-call deadline until dropped, then restores the one before.
#[cfg(not(target_arch = "wasm32"))]
struct CallDeadline(Option<std::time::Instant>);

#[cfg(not(target_arch = "wasm32"))]
impl CallDeadline {
    fn for_page(page_started: std::time::Instant) -> Self {
        let end = page_started + Duration::from_secs(PAGE_CALL_LIMIT_SECS);
        CallDeadline(CALL_DEADLINE.with(|d| d.replace(Some(end))))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for CallDeadline {
    fn drop(&mut self) { CALL_DEADLINE.with(|d| d.set(self.0)); }
}

/// How long the next model call on this thread may take: the usual limit, cut to the time left
/// before the thread's call deadline; an error when too little is left to start one.
#[cfg(not(target_arch = "wasm32"))]
fn call_timeout() -> Result<Duration, String> {
    let Some(end) = CALL_DEADLINE.with(|d| d.get()) else { return Ok(TIMEOUT) };
    let left = end.saturating_duration_since(std::time::Instant::now());
    if left < Duration::from_secs(MIN_CALL_SECS) { return Err(PAGE_TIME_LIMIT_CALL.to_string()); }
    Ok(left.min(TIMEOUT))
}

/// Which printed item a picture belongs to: a question split into one saved question per
/// sub-figure keeps its printed label, so its sub-figures are siblings.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn sibling_key(job: &RedrawJob) -> String {
    job.printed_label.clone().unwrap_or_else(|| format!("#{}", job.question))
}

/// Failed redraws asked once more, one wave of at most three, while the page stays within its
/// budget. A failure is most often a one-off reading or judging slip that a fresh attempt does
/// not repeat (rounds 39-41: two or three different figures of 119 failed each run, a different
/// set every time). Failures whose siblings (other pictures of the same printed item) were
/// redrawn go first: their figure type is known to be drawable (holdout v11, v15).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn failed_retries(jobs: &[RedrawJob], results: &[(RedrawOutcome, f64)], page_secs: f64, budget: f64) -> Vec<usize> {
    let drawn: std::collections::HashSet<String> = jobs.iter().zip(results).filter(|(_, r)| r.0.0.is_some()).map(|(j, _)| sibling_key(j)).collect();
    let mut failed: Vec<usize> = (0..jobs.len())
        .filter(|&i| results[i].0.0.is_none() && page_secs + results[i].1 <= budget)
        .collect();
    failed.sort_by_key(|&i| (!drawn.contains(&sibling_key(&jobs[i])), i));
    failed.truncate(3);
    failed.sort();
    failed
}

#[cfg(not(target_arch = "wasm32"))]
async fn retry_failed_redraws(jobs: &[RedrawJob], results: &mut [(RedrawOutcome, f64)], phase_secs: f64, cfg: &AiCfg) {
    let page_secs = PAGE_STARTED.with(|s| s.get()).map(|t| t.elapsed().as_secs_f64()).unwrap_or(phase_secs).max(phase_secs);
    let retry = failed_retries(jobs, results, page_secs, RETRY_PAGE_BUDGET_SECS);
    if retry.is_empty() { return; }
    let again: Vec<RedrawJob> = retry.iter().map(|&i| jobs[i].clone()).collect();
    for (&i, (out, secs)) in retry.iter().zip(run_redraws(&again, cfg).await) {
        if out.0.is_none() { continue; }
        let (_, first) = &results[i].0;
        let why = first.failure.as_ref().map(|f| f.detail.clone()).or_else(|| first.error.clone()).unwrap_or_else(|| first.note.clone());
        let (redraw, mut trace) = out;
        trace.note = format!("Second attempt; the first failed: {why}. {}", trace.note).trim_end().to_string();
        results[i] = ((redraw, trace), results[i].1 + secs);
    }
}

/// One picture for the figure agent to redraw: a question's own, or one of its answer choices'.
#[derive(Clone)]
struct RedrawJob {
    question: usize,
    choice: Option<ChoiceRef>,
    crop: Vec<u8>,
    /// The question text given as context (with the choice named for an answer picture).
    context: String,
    printed_label: Option<String>,
    /// How warnings name the picture ("8", "8 choice B").
    label: String,
}

/// Figure redraws running at once on one page. Each runs its own model conversation; a page of
/// several figures otherwise took one redraw after another (holdout v10: three figures, past
/// the 20-minute page budget).
#[cfg(not(target_arch = "wasm32"))]
const FIGURE_PARALLEL: usize = 3;

/// Runs a page's redraws, a few at a time on native (each model call blocks its thread), in
/// order in the browser. Results come back in job order.
async fn run_redraws(jobs: &[RedrawJob], cfg: &AiCfg) -> Vec<(RedrawOutcome, f64)> {
    // A panic inside one redraw (holdout v14: the renderer overflowed on far-off coordinates) fails
    // that picture only; the page's other redraws and its questions are kept.
    // After this point of a page no new redraw starts: the rest keep their source crops, so a page
    // with many pictures saves instead of running out its time (holdout v19, Montana State: a
    // page of eight graphs timed out and saved nothing).
    #[cfg(not(target_arch = "wasm32"))]
    let page_started = PAGE_STARTED.with(|s| s.get());
    #[cfg(not(target_arch = "wasm32"))]
    let timed = |job: &RedrawJob| {
        if page_started.is_some_and(|t| t.elapsed().as_secs_f64() > REDRAW_START_DEADLINE_SECS) {
            return ((None, out_of_time_redraw(job)), 0.0);
        }
        // Worker threads do not share the page thread's deadline; each sets its own.
        let _deadline = page_started.map(CallDeadline::for_page);
        let t = std::time::Instant::now();
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            block_on(redraw_crop_async(&job.crop, &job.context, job.printed_label.as_deref(), job.question, job.choice, cfg))
        }))
        .unwrap_or_else(|_| (None, crashed_redraw(job)));
        (out, t.elapsed().as_secs_f64())
    };
    #[cfg(not(target_arch = "wasm32"))]
    if jobs.len() > 1 {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let next = AtomicUsize::new(0);
        let slots: Vec<std::sync::Mutex<Option<_>>> = (0..jobs.len()).map(|_| std::sync::Mutex::new(None)).collect();
        std::thread::scope(|sc| {
            for _ in 0..FIGURE_PARALLEL.min(jobs.len()) {
                sc.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(job) = jobs.get(i) else { break };
                    *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(timed(job));
                });
            }
        });
        return slots.into_iter().map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()).expect("every job ran")).collect();
    }
    let mut out = Vec::with_capacity(jobs.len());
    for job in jobs {
        #[cfg(not(target_arch = "wasm32"))]
        let t = std::time::Instant::now();
        let result = redraw_crop_async(&job.crop, &job.context, job.printed_label.as_deref(), job.question, job.choice, cfg).await;
        #[cfg(not(target_arch = "wasm32"))]
        let secs = t.elapsed().as_secs_f64();
        #[cfg(target_arch = "wasm32")]
        let secs = 0.0;
        out.push((result, secs));
    }
    out
}

/// Seconds into a page after which no further redraw is started (the harness gives a page 1200 s;
/// a redraw started here still has time to finish).
#[cfg(not(target_arch = "wasm32"))]
const REDRAW_START_DEADLINE_SECS: f64 = 800.0;

/// For each job, the first job whose question picture has the very same crop (itself when none
/// earlier does). Answer pictures and empty crops are never shared.
fn shared_crop_owners(jobs: &[RedrawJob]) -> Vec<usize> {
    (0..jobs.len()).map(|j| {
        let job = &jobs[j];
        if job.choice.is_some() || job.crop.is_empty() { return j; }
        (0..j).find(|&k| jobs[k].choice.is_none() && jobs[k].crop == job.crop).unwrap_or(j)
    }).collect()
}

/// A question's result taken from the redraw of the same printed picture for question `from`.
fn reused_redraw(orig: &RedrawOutcome, job: &RedrawJob, from: &str) -> RedrawOutcome {
    match &orig.0 {
        Some((img, spec)) => (Some((img.clone(), spec.clone())), FigureImportTrace { executions: Vec::new(), question_index: job.question, choice: None, sees: None, steps: Vec::new(),
            spec: Some(spec.clone()), review: orig.1.review.clone(), accepted: true, note: format!("Same printed picture as question {from}; its accepted redraw is reused."), error: None, failure: None }),
        None => {
            let kind = orig.1.failure.as_ref().map(|f| f.kind).unwrap_or("generation_error");
            let detail = format!("Same printed picture as question {from}, whose redraw did not succeed; the source crop was kept.");
            (None, FigureImportTrace { executions: Vec::new(), question_index: job.question, choice: None, sees: None, steps: Vec::new(), spec: None, review: None, accepted: false,
                note: String::new(), error: Some(detail.clone()), failure: Some(figure_failure::FigureFailure::new(kind, detail, None)) })
        }
    }
}

/// The trace of a redraw not started because the page reached its redraw deadline: the crop stays.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn out_of_time_redraw(job: &RedrawJob) -> FigureImportTrace {
    let detail = "Not redrawn: the page reached its time limit for figure redraws, so the source crop was kept.";
    FigureImportTrace { executions: Vec::new(), question_index: job.question, choice: job.choice, sees: None, steps: Vec::new(), spec: None, review: None, accepted: false, note: String::new(), error: Some(detail.into()), failure: Some(figure_failure::FigureFailure::new("page_time_limit", detail, None)) }
}

/// The trace of a redraw that panicked: no figure, the source crop stays.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn crashed_redraw(job: &RedrawJob) -> FigureImportTrace {
    let detail = "The figure drawing crashed before it finished; the source crop was kept.";
    FigureImportTrace { executions: Vec::new(), question_index: job.question, choice: job.choice, sees: None, steps: Vec::new(), spec: None, review: None, accepted: false, note: String::new(), error: Some(detail.into()), failure: Some(figure_failure::FigureFailure::new("generation_error", detail, None)) }
}

/// Every answer choice of a question kind: (part, choice index, answer).
fn choice_slots(kind: &crate::model::Kind) -> Vec<(Option<usize>, usize, &crate::model::Answer)> {
    match kind {
        crate::model::Kind::Mc { answers } => answers.iter().enumerate().map(|(ci, a)| (None, ci, a)).collect(),
        crate::model::Kind::Multipart { parts } => parts.iter().enumerate().flat_map(|(pi, p)| match &p.kind {
            crate::model::PartKind::Mc { answers } => answers.iter().enumerate().map(|(ci, a)| (Some(pi), ci, a)).collect::<Vec<_>>(),
            _ => Vec::new(),
        }).collect(),
        _ => Vec::new(),
    }
}

fn choice_mut(kind: &mut crate::model::Kind, c: ChoiceRef) -> Option<&mut crate::model::Answer> {
    match (kind, c.part) {
        (crate::model::Kind::Mc { answers }, None) => answers.get_mut(c.choice),
        (crate::model::Kind::Multipart { parts }, Some(pi)) => match &mut parts.get_mut(pi)?.kind {
            crate::model::PartKind::Mc { answers } => answers.get_mut(c.choice),
            _ => None,
        },
        _ => None,
    }
}

/// The answer choice a figure run redrew: its part (for a multipart) and its index.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct ChoiceRef {
    pub part: Option<usize>,
    pub choice: usize,
}

/// One cropped picture through the figure agent, asking once more when the drawing copies the
/// question text. Some((image, spec)) only for a verified redraw that was saved; otherwise the
/// trace's failure says why the source crop stays. The trace is recorded either way.
async fn redraw_crop_async(crop: &[u8], stem: &str, printed_label: Option<&str>, question_index: usize, choice: Option<ChoiceRef>, cfg: &AiCfg) -> (Option<(crate::model::ImageRef, crate::model::FigureSpec)>, FigureImportTrace) {
    let request = figure_request_for_item(stem, "", printed_label);
    let mut run = crate::figure_agent::run_model_for_question_async(&request, Some(crop), cfg, stem).await;
    let mut executions=Vec::new();
    let mut earlier_steps = Vec::new();
    // A title that copies a line of the question text is how a crop that reached into the question
    // used to look: ask once for the figure as printed, and do not accept it if the text stays.
    let mut leak = record_figure_execution(&mut run, stem, printed_label, &mut executions);
    if let Some(problem) = leak.clone() {
        earlier_steps = std::mem::take(&mut run.steps);
        run = crate::figure_agent::run_model_for_question_async(&figure_request_for_item(stem, &problem, printed_label), Some(crop), cfg, stem).await;
        leak = record_figure_execution(&mut run, stem, printed_label, &mut executions);
    }
    earlier_steps.append(&mut run.steps);
    run.steps = earlier_steps;
    // A known mismatch must never replace the source crop. An unavailable review
    // also stays unresolved rather than becoming an apparently verified redraw.
    let mut saved = None;
    let mut failure = None;
    if leak.is_none() && figure_import_verified(&run) && let (Some(spec), Some(png)) = (&run.spec, &run.png) {
        match crate::store::put_image(png) {
            Ok(img) => saved = Some((img, spec.clone())),
            Err(e) => failure = Some(FigureFailure::new("storage_error", format!("The rendered figure could not be saved: {e}"), Some(&spec.id))),
        }
    }
    let accepted = saved.is_some();
    if !accepted && failure.is_none() {
        failure = Some(figure_failure::from_run(&run, &executions, leak.as_deref()));
    }
    let trace = FigureImportTrace { executions, question_index, choice, sees: run.sees, steps: run.steps, spec: run.spec, review: run.review, accepted, note: run.note, error: run.error.or(leak), failure };
    (saved, trace)
}

/// `transcribe`, then up to two retries when the reply isn't valid JSON: the error is quoted
/// back to the model and the temperature nudged up so it doesn't repeat the same slip.
pub fn transcribe_checked(bytes: &[u8], mime: &str, cfg: &AiCfg, prompt: &str) -> Result<String, String> {
    #[cfg(not(target_arch = "wasm32"))]
    { block_on(transcribe_checked_async(bytes, mime, cfg, prompt)) }
    #[cfg(target_arch = "wasm32")]
    { let _ = (bytes,mime,cfg,prompt); Err("Use the async transcription API in the browser.".into()) }
}

#[cfg(not(target_arch = "wasm32"))]
fn agent() -> ureq::Agent {
    agent_within(TIMEOUT)
}

#[cfg(not(target_arch = "wasm32"))]
fn agent_within(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(timeout)).http_status_as_error(false).build().into()
}

fn single_turn(prompt: &str, mime: &str, images: &[&[u8]]) -> Turn {
    Turn { role: "user", text: prompt.into(), images: images.iter().map(|b| b.to_vec()).collect(), mime: mime.into(), calls: Vec::new(), answers: None }
}

fn ollama_chat(cfg: &AiCfg, prompt: &str, images: &[&[u8]], temp: f64) -> Result<String, String> {
    chat_turns(cfg, &[single_turn(prompt, "image/png", images)], temp)
}
fn openai_chat(cfg: &AiCfg, prompt: &str, mime: &str, images: &[&[u8]], temp: f64) -> Result<String, String> {
    openai_chat_once(cfg, prompt, mime, images, temp)
}

/// Compatibility targets that rejected JSON mode, for the life of the process.
fn refused_json_mode() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static SET: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    SET.get_or_init(Default::default)
}

fn json_mode_refused(base: &str) -> bool {
    refused_json_mode().lock().map(|s| s.contains(base)).unwrap_or(false)
}

fn note_json_mode_refused(base: &str) {
    if let Ok(mut s) = refused_json_mode().lock() {
        s.insert(base.to_string());
    }
}

/// Opens an isolated operation. Callers must use `started.cfg` for every subsequent model call.
#[cfg(not(target_arch = "wasm32"))]
pub fn begin_service(cfg: &AiCfg, service: &str, pages: usize) -> Result<Started, String> {
    block_on(begin_service_async(cfg, service, pages))
}

pub async fn begin_service_async(cfg: &AiCfg, service: &str, pages: usize) -> Result<Started, String> {
    operation::start(cfg, service, pages).await
}

/// The hosted AI has no address until the account is signed in: say so, instead of posting to a relative `/service`.
fn account_signed_in_check(cfg: &AiCfg) -> Result<(), String> {
    if cfg.provider == "account" && (cfg.base.trim().is_empty() || !account_ai_ready()) {
        return Err("Sign in first: Settings, then Account (or wait a moment if you just opened the page), then try again.".to_string());
    }
    Ok(())
}

/// [`begin_service`] on either build: the desktop's blocking call is ready at once, the browser awaits fetch.
pub async fn start_service(cfg: &AiCfg, service: &str, pages: usize) -> Result<Started, String> {
    #[cfg(not(target_arch = "wasm32"))]
    { begin_service(cfg, service, pages) }
    #[cfg(target_arch = "wasm32")]
    { begin_service_async(cfg, service, pages).await }
}

/// What a refusal from the verSHion server's hosted AI means for the teacher, in their words. Other AIs' errors pass
/// through unchanged (the Questions screen has its own sentences for those). Every sentence here starts
/// with one of [`ACCOUNT_MESSAGE_STARTS`], which the screen shows as it is.
/// How every sentence [`account_message`] writes begins, so one already written passes through.
pub(crate) const ACCOUNT_MESSAGE_STARTS: [&str; 5] = [
    "Sign in first: Settings, then Account",
    "The hosted AI ",
    "Your sign-in has ended",
    "Your account can't use the hosted AI",
    "Couldn't reach the verSHion server",
];

pub fn account_message(cfg: &AiCfg, err: &str) -> String {
    if cfg.provider != "account" { return err.to_string(); }
    if ACCOUNT_MESSAGE_STARTS.iter().any(|start| err.starts_with(start)) { return err.to_string(); }
    let status = err.find(" answered ").and_then(|i| err[i + 10..].get(..3)).and_then(|s| s.parse::<u16>().ok());
    let lower = err.to_ascii_lowercase();
    match status {
        Some(401) => "Your sign-in has ended. Sign in again: Settings, then Account.".into(),
        Some(403) => "Your account can't use the hosted AI yet. Open Settings, then Account, to see why.".into(),
        Some(402) if lower.contains("session") => "The hosted AI stopped partway through. Press Write again; it starts a fresh try.".into(),
        Some(429) if lower.contains("today") => "The hosted AI has reached today's limit for everyone. Try again tomorrow, or pick another AI in Settings, then AI.".into(),
        Some(429) => "The hosted AI is busy right now. Wait a minute and try again.".into(),
        Some(503) => "The hosted AI isn't ready to write questions right now. Try again later, or pick another AI in Settings, then AI.".into(),
        Some(500..=599) => "The hosted AI didn't answer this time. Wait a minute and try again.".into(),
        // A refused service carries the server's own count, without an " answered " prefix (credit_message).
        _ if lower.contains("credits") && lower.contains("you have") => "The hosted AI is out of credits for this week. Free credits come back every Monday, or you can buy more in Settings, then Account.".into(),
        _ if lower.starts_with("can't reach") => "Couldn't reach the verSHion server. Check your internet connection and try again.".into(),
        _ => err.to_string(),
    }
}

/// The relay's sentence for a refused service ("This needs 2 credits and you have 0 left this week.").
fn credit_message(err: &str) -> String {
    if let Some(i) = err.find("answered 402: ") {
        return err[i + "answered 402: ".len()..].trim().to_string();
    }
    err.to_string()
}

fn openai_chat_once(cfg: &AiCfg, prompt: &str, mime: &str, images: &[&[u8]], temp: f64) -> Result<String, String> {
    chat_turns(cfg, &[single_turn(prompt, mime, images)], temp)
}

/// How long a job may run, polled every JOB_POLL, before the app stops waiting.
#[allow(dead_code)] // the app reads pages over chat; kept for when the relay's jobs run on Workflows
#[cfg(not(target_arch = "wasm32"))]
const JOB_WAIT: Duration = Duration::from_secs(25 * 60);
#[allow(dead_code)] // the app reads pages over chat; kept for when the relay's jobs run on Workflows
#[cfg(not(target_arch = "wasm32"))]
const JOB_POLL: Duration = Duration::from_millis(1500);

/// Sends pages to the relay's import job (`POST {base}/import`, then `GET {base}/import/<id>`) and
/// waits for it. One entry per page: the model's reply text, or why that page has none. `Err`
/// means the job could not be started or followed at all (an older relay, a refused request, a job
/// that failed outright), and the caller falls back to the chat path.
#[allow(dead_code)] // the app reads pages over chat; kept for when the relay's jobs run on Workflows
#[cfg(not(target_arch = "wasm32"))]
fn job_texts(pages: &[(&[u8], &str)], hint: &str, cfg: &AiCfg, progress: &dyn Fn(usize, usize)) -> Result<Vec<Result<String, String>>, String> {
    let base = cfg.base.trim_end_matches('/');
    if base.is_empty() {
        return Err("Set the relay URL in Settings.".to_string());
    }
    let key = request_key(cfg);
    let body = json!({
        "hint": hint.trim().chars().take(500).collect::<String>(),
        "pages": pages.iter().map(|(b, m)| json!({"mime": m, "b64": base64_encode(b)})).collect::<Vec<_>>(),
    });
    let id = post_json(&format!("{base}/import"), body, key.as_deref())?
        .get("job_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "The relay did not start a job.".to_string())?;
    let url = format!("{base}/import/{id}");
    let started = std::time::Instant::now();
    loop {
        let job = get_json(&url, key.as_deref())?;
        progress(job.get("pages_done").and_then(Value::as_u64).unwrap_or(0) as usize, pages.len());
        match job.get("status").and_then(Value::as_str) {
            Some("done") => return Ok(job_pages(&job, pages.len())),
            Some("failed") => return Err(job.get("error").and_then(Value::as_str).unwrap_or("The import job failed.").to_string()),
            _ if started.elapsed() > JOB_WAIT => return Err("The import job took too long.".to_string()),
            _ => std::thread::sleep(JOB_POLL),
        }
    }
}

/// The per-page texts of a finished job, in page order; a missing page counts as unread.
#[allow(dead_code)] // the app reads pages over chat; kept for when the relay's jobs run on Workflows
#[cfg(not(target_arch = "wasm32"))]
fn job_pages(job: &Value, total: usize) -> Vec<Result<String, String>> {
    let mut out: Vec<Result<String, String>> = (0..total).map(|_| Err("no reply".to_string())).collect();
    for p in job.pointer("/result/pages").and_then(Value::as_array).into_iter().flatten() {
        let Some(i) = p.get("page").and_then(Value::as_u64).and_then(|n| (n as usize).checked_sub(1)).filter(|i| *i < total) else { continue };
        out[i] = match p.get("text").and_then(Value::as_str) {
            Some(t) => Ok(t.to_string()),
            None => Err(p.get("error").and_then(Value::as_str).unwrap_or("no reply").to_string()),
        };
    }
    out
}

/// One JSON GET, answered like [`post_json`].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn get_json(url: &str, key: Option<&str>) -> Result<Value, String> {
    let mut req = agent().get(url);
    if let Some(k) = key {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let mut resp = req.call().map_err(|e| format!("Can't reach {url}: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(|e| format!("Bad reply from {url}: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{url} did not answer with JSON ({e})."))?;
    if !(200..300).contains(&status) {
        return Err(format!("{url} answered {status}: {}", v.pointer("/error/message").and_then(Value::as_str).unwrap_or("request failed")));
    }
    Ok(v)
}

/// Pause before the single retry of a refused connection.
#[cfg(not(target_arch = "wasm32"))]
const REFUSED_RETRY_MS: u64 = 2000;

/// One JSON POST, with the same error shapes for both providers; answers with the body.
#[cfg(not(target_arch = "wasm32"))]
fn post_json(url: &str, body: Value, key: Option<&str>) -> Result<Value, String> {
    post_json_step(url, body, key, None)
}

/// [`post_json`] labelled with an import step: `Some` adds the [`STEP_HEADER`] header, `None`
/// sends exactly what [`post_json`] always sent.
#[cfg(not(target_arch = "wasm32"))]
fn post_json_step(url: &str, body: Value, key: Option<&str>, step: Option<&str>) -> Result<Value, String> {
    let timeout = call_timeout()?;
    let send = || {
        let mut req = agent_within(timeout).post(url).header("Content-Type", "application/json");
        if let Some(k) = key {
            req = req.header("Authorization", &format!("Bearer {k}"));
        }
        if let Some(step) = step {
            req = req.header(STEP_HEADER, step);
        }
        req.send(body.to_string())
    };
    // A refused connection never reached the server, so one retry after a short pause cannot
    // repeat or double-bill work. Every other failure is reported at once.
    let refused = |e: &ureq::Error| matches!(e, ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused);
    let first = send();
    let sent = match first {
        Err(e) if refused(&e) => {
            std::thread::sleep(std::time::Duration::from_millis(REFUSED_RETRY_MS));
            send()
        }
        other => other,
    };
    let mut resp = sent.map_err(|e| format!("Can't reach {url}: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(|e| format!("Bad reply from {url}: {e}"))?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{url} did not answer with JSON ({e})."))?;
    if !(200..300).contains(&status) {
        let msg = v.pointer("/error/message").and_then(Value::as_str).or_else(|| v.get("error").and_then(Value::as_str)).unwrap_or("request failed");
        return Err(format!("{url} answered {status}: {msg}"));
    }
    Ok(v)
}

/// The blocking path is not used in the browser; async callers use [`post_json_async`].
#[cfg(target_arch = "wasm32")]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn post_json(url: &str, _body: Value, _key: Option<&str>) -> Result<Value, String> {
    Err(format!("This build uses the async browser transport (cannot reach {url})"))
}

#[cfg(not(target_arch = "wasm32"))]
async fn post_json_async(url: &str, body: &Value, key: Option<&str>) -> Result<Value, String> {
    post_json(url, body.clone(), key)
}

#[cfg(not(target_arch = "wasm32"))]
async fn post_json_step_async(url: &str, body: &Value, key: Option<&str>, step: Option<&str>) -> Result<Value, String> {
    post_json_step(url, body.clone(), key, step)
}

/// The browser does not send the step header: a custom header makes the browser ask the server
/// first (a CORS preflight), and Ollama and the account server do not list it, so every labelled
/// request would be refused. Step routing is a desktop feature.
#[cfg(target_arch = "wasm32")]
async fn post_json_step_async(url: &str, body: &Value, key: Option<&str>, _step: Option<&str>) -> Result<Value, String> {
    post_json_async(url, body, key).await
}

/// Browser transport: one JSON POST with CORS and a 300 s timeout.
#[cfg(target_arch = "wasm32")]
async fn post_json_async(url: &str, body: &Value, key: Option<&str>) -> Result<Value, String> {
    use wasm_bindgen::JsCast as _;
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let headers = web_sys::Headers::new().map_err(js)?;
    headers.set("Content-Type", "application/json").map_err(js)?;
    if let Some(k) = key {
        headers.set("Authorization", &format!("Bearer {k}")).map_err(js)?;
    }
    let init = web_sys::RequestInit::new();
    init.set_method("POST");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_body(&wasm_bindgen::JsValue::from_str(&body.to_string()));
    init.set_headers(&headers);
    let signal = web_sys::AbortSignal::timeout_with_u32(300_000);
    init.set_signal(Some(&signal));
    let window = web_sys::window().ok_or("no window")?;
    let promise = window.fetch_with_str_and_init(url, &init);
    let resp = wasm_bindgen_futures::JsFuture::from(promise).await.map_err(|_| {
        // A page cannot tell a CORS refusal from a server that is not there.
        format!("Can't reach {url}. The server may be off, or it does not allow requests from this page (CORS).")
    })?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|_| "not a response".to_string())?;
    let status = resp.status();
    let text = wasm_bindgen_futures::JsFuture::from(resp.text().map_err(js)?).await.map_err(js)?.as_string().unwrap_or_default();
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{url} did not answer with JSON ({e})."))?;
    if !(200..300).contains(&status) {
        let msg = v.pointer("/error/message").and_then(Value::as_str).or_else(|| v.get("error").and_then(Value::as_str)).unwrap_or("request failed");
        return Err(format!("{url} answered {status}: {msg}"));
    }
    Ok(v)
}

pub async fn ask_images_async(images: &[&[u8]], cfg: &AiCfg, prompt: &str, temp: f64) -> Result<String, String> {
    chat_turns_async(cfg, &[single_turn(prompt, "image/png", images)], temp).await
}

async fn transcribe_at_async(bytes: &[u8], mime: &str, cfg: &AiCfg, prompt: &str, temp: f64) -> Result<String, String> {
    chat_turns_async(cfg, &[single_turn(prompt, mime, &[bytes])], temp).await
}

pub async fn transcribe_checked_async(bytes: &[u8], mime: &str, cfg: &AiCfg, prompt: &str) -> Result<String, String> {
    let mut last = Err("The AI returned no usable answer.".to_string());
    let mut instruction = prompt.to_string();
    for attempt in 0..=2 {
        match transcribe_at_async(bytes, mime, cfg, &instruction, 0.2 * attempt as f64).await {
            Ok(reply) => match crate::ditto::json_error(&reply) {
                None if !reply.trim().is_empty() => return Ok(reply),
                problem => last = Err(problem.unwrap_or_else(|| "The reply was empty.".into())),
            },
            Err(e) => {
                // Authentication, credit, connectivity and unsupported capability errors need user action.
                if !e.starts_with("Invalid AI result:") { return Err(e); }
                last = Err(e);
            }
        }
        instruction = format!("{prompt}\n\nYour previous reply could not be used. Return the complete valid JSON result, without commentary.");
    }
    last
}

/// One repair turn for questions the parser would otherwise drop for their structure: the model re-reads the page
/// with its previous reply and the reasons, and returns the whole page again. The repair is kept only when it is
/// valid, keeps every question, and leaves fewer such problems; otherwise the first reply stands (and the parser
/// reports the drops as before). No question is ever removed by this step.
async fn repair_structure(raw: String, bytes: &[u8], mime: &str, cfg: &AiCfg, prompt: &str) -> String {
    let problems = crate::ditto::structure_problems(&raw);
    if problems.is_empty() { return raw; }
    let list = problems.iter().map(|(_, label, why)| format!("- Question {label}: {why}")).collect::<Vec<_>>().join("\n");
    let instruction = format!("{prompt}\n\nYour previous reply is below. These questions could not be saved:\n{list}\n\
Look at each of them again on the page and return the COMPLETE JSON for the whole page, with those questions fixed by \
the rules above (a matching question gives every left-column item as a pair, with right \"\" when no key is printed, \
and every right-column item in `distractors`; a multipart gives its parts; a fill-in-the-blank has a ___ for each \
blank). Keep every other question exactly as it was. No commentary.\n\nPrevious reply:\n{raw}");
    let Ok(fixed) = transcribe_at_async(bytes, mime, &cfg.with_step("repair"), &instruction, 0.0).await else { return raw };
    if crate::ditto::json_error(&fixed).is_some()
        || crate::ditto::question_count(&fixed) < crate::ditto::question_count(&raw)
        || crate::ditto::structure_problems(&fixed).len() >= problems.len()
    {
        return raw;
    }
    fixed
}

/// Shared conversion workflow; desktop calls this on a worker, browser awaits it.
pub async fn convert_page_async(bytes: &[u8], mime: &str, hint: &str, cfg: &AiCfg, page_no: usize) -> Result<Converted, String> {
    let started;
    let cfg = if cfg.operation.is_none() {
        started = begin_service_async(cfg, "import", 1).await?;
        &started.cfg
    } else { cfg };
    convert_page_chat_async(bytes, mime, hint, cfg, page_no).await
}

pub async fn convert_page_chat_async(bytes: &[u8], mime: &str, hint: &str, cfg: &AiCfg, page_no: usize) -> Result<Converted, String> {
    convert_page_in_async(bytes, mime, hint, cfg, page_no, None).await
}

/// One page read together with the directions earlier pages of the same document printed. `None` reads the
/// page on its own (a single photo, or the page-only ablation).
pub async fn convert_page_in_async(bytes: &[u8], mime: &str, hint: &str, cfg: &AiCfg, page_no: usize, context: Option<&crate::ditto::DocContext>) -> Result<Converted, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let page_started = std::time::Instant::now();
    #[cfg(not(target_arch = "wasm32"))]
    PAGE_STARTED.with(|s| s.set(Some(page_started)));
    #[cfg(not(target_arch = "wasm32"))]
    let _deadline = CallDeadline::for_page(page_started);
    let prompt = page_prompt(hint, context, page_no);
    let raw = transcribe_checked_async(bytes, mime, &cfg.with_step("convert"), &prompt).await?;
    let raw = repair_structure(raw, bytes, mime, cfg, &prompt).await;
    let (raw, label_warning) = match question_labels::recover(&raw, bytes, mime, cfg).await {
        Ok(repaired) => (repaired.unwrap_or(raw), None),
        Err(error) => (raw, Some(format!("Printed question labels need review on source page {page_no}: {error}"))),
    };
    let raw = crate::ditto::split_part_figures(&raw);
    let (raw, direction_review) = directions::review(raw,bytes,mime,cfg,page_no,context).await;
    let (raw, review) = review_source_figure_boxes(raw, bytes, mime, cfg, page_no).await;
    let mut converted=finish_page_async(&raw, bytes, cfg, page_no, context, review).await?;
    if let Some(warning) = label_warning {
        converted.warnings.push(warning);
    }
    if let Some(task)=direction_review.as_ref().and_then(|r|r.page_task_recovery.as_ref()).filter(|r|!r.blocked_indices.is_empty()) {
        let source=crate::ditto::json_object(&raw);
        let labels=task.blocked_indices.iter().map(|index|{
            source.as_ref().and_then(|v|v["bank"]["questions"].get(*index))
                .and_then(|q|q.get("label")).and_then(Value::as_str)
                .map(str::to_string).unwrap_or_else(||(index+1).to_string())
        }).collect::<Vec<_>>().join(", ");
        let reason=task.error.as_deref().unwrap_or("The current page's task wording or applicability is uncertain.");
        converted.warnings.push(format!("Task directions need review for questions {labels} on source page {page_no}: {reason}"));
    }
    converted.direction_review=direction_review;
    Ok(converted)
}

/// Every page of ONE source document, in page order, each read with the directions the earlier pages of
/// that document printed. The context starts empty and exists only inside this call, so nothing carries
/// into another document. A page that fails leaves the context as it was.
pub async fn convert_document_async(pages: &[Vec<u8>], hint: &str, cfg: &AiCfg, document: &str, progress: &(dyn Fn(usize, usize) + Sync)) -> Vec<Result<Converted, String>> {
    let mut context = crate::ditto::DocContext { document: document.to_string(), directions: Vec::new() };
    let mut out = Vec::with_capacity(pages.len());
    for (i, png) in pages.iter().enumerate() {
        let r = convert_page_in_async(png, "image/png", hint, cfg, i + 1, Some(&context)).await;
        if let Ok(c) = &r {
            context = context.after_page(i + 1, &c.items).with_trailing(i + 1, &c.raw_reply);
        }
        out.push(r);
        progress(i + 1, pages.len());
    }
    for k in 1..out.len() {
        let (before, after) = out.split_at_mut(k);
        if let (Ok(prev), Ok(next)) = (&mut before[k - 1], &mut after[0]) {
            join_page_break(prev, next, k);
        }
    }
    out
}

/// Link content that continues a question begun on the previous page (the reply's `continued`
/// items, saved first on `next`) to that page's last question. One continuation is joined onto it,
/// so a problem split by a page break is one bank item with its number, data and task. When a join
/// would drop a picture or answers, or the continuation was split into one question per figure,
/// each continuation question instead takes the host's number and lead text, like a split part.
/// Returns whether anything was linked.
fn join_page_break(prev: &mut Converted, next: &mut Converted, prev_page: usize) -> bool {
    // A continuation is known by its review topic: a later check (the figure scope review) may
    // have replaced its saved_continued status with its own review state (holdout v13, SEC JC).
    let mut conts: Vec<(usize, usize)> = next.items.iter().enumerate()
        .filter_map(|(slot, i)| i.question_index.map(|qi| (qi, slot)))
        .filter(|&(qi, slot)| next.items[slot].status == "saved_continued"
            || next.doc.questions.get(qi).is_some_and(|q| q.topics.iter().any(|t| t == crate::ditto::CONTINUED_TOPIC)))
        .collect();
    conts.sort();
    // Only content leading the page continues the previous page's last question.
    let leading = conts.iter().enumerate().take_while(|(k, (qi, _))| k == qi).count();
    conts.truncate(leading);
    if conts.is_empty() || prev.doc.questions.is_empty() { return false; }
    // Only a continuation with no other review state is joined; one with an unresolved figure box
    // keeps that state on its own question.
    if conts.len() == 1 && next.items[conts[0].1].status == "saved_continued" && merge_continuation(prev, next, conts[0].1, prev_page) { return true; }
    adopt_continuations(prev, next, &conts, prev_page)
}

/// Each continuation question keeps its own picture and takes the host's printed number and its
/// lead text (the shared start of a split group, else the host's stem).
fn adopt_continuations(prev: &mut Converted, next: &mut Converted, conts: &[(usize, usize)], prev_page: usize) -> bool {
    let target = prev.doc.questions.len() - 1;
    let Some(number) = prev.items.iter().find(|i| i.question_index == Some(target)).and_then(|i| i.number) else { return false };
    let group: Vec<&str> = prev.items.iter()
        .filter(|i| i.number == Some(number))
        .filter_map(|i| i.question_index.and_then(|qi| prev.doc.questions.get(qi)).map(|q| q.stem.as_str()))
        .collect();
    let lead = if group.len() > 1 { shared_lead(&group) } else { prev.doc.questions[target].stem.trim().to_string() };
    for &(qi, slot) in conts {
        let item = &mut next.items[slot];
        let suffix: String = item.label.as_deref().unwrap_or("").trim().trim_matches(['(', ')', '[', ']']).trim()
            .get("continued".len()..).unwrap_or("").trim().trim_matches(['(', ')', '.', ' ']).to_string();
        let label = if suffix.is_empty() { format!("{number} (continued)") } else { format!("{number}{suffix}") };
        item.number = Some(number);
        item.label = Some(label.clone());
        // Another review state (an unresolved figure box) stays; only the continued flag is settled.
        if item.status == "saved_continued" { item.status = "saved".into(); }
        item.reason = Some(format!("continues question {number} from page {prev_page}; saved as its own question with that number and its lead text"));
        let q = &mut next.doc.questions[qi];
        // The host's lead text carries the task the continuation lacked.
        if !lead.is_empty() { settle_unresolved_task(q); }
        if !lead.is_empty() && !q.stem.trim_start().starts_with(&lead) { q.stem = format!("{lead}\n\n{}", q.stem.trim_start()).trim_end().to_string(); }
        q.topics.retain(|t| t != crate::ditto::CONTINUED_TOPIC);
        next.warnings.push(format!("Question {label}: continues question {number} from page {prev_page}; saved with that number and its lead text."));
    }
    next.warnings.retain(|w| !w.contains("continues a question begun on an earlier page"));
    true
}

/// Drop the "task not visible" placeholder and its review topic from a continuation linked to the
/// question whose task it continues (holdout v14, RMIT sine rule 1c).
fn settle_unresolved_task(q: &mut crate::model::Question) {
    if q.stem.contains(crate::ditto::UNRESOLVED_TASK) {
        q.stem = q.stem.replace(crate::ditto::UNRESOLVED_TASK, "").trim().to_string();
        while q.stem.contains("\n\n\n") { q.stem = q.stem.replace("\n\n\n", "\n\n"); }
    }
    q.topics.retain(|t| t != crate::ditto::UNRESOLVED_TOPIC);
}

/// The text a split group's questions share before their own part, cut back to a line or sentence end.
fn shared_lead(stems: &[&str]) -> String {
    let first = stems[0];
    let mut end = first.len();
    for s in &stems[1..] {
        end = end.min(first.char_indices().zip(s.chars()).take_while(|((_, a), b)| a == b).last().map(|((i, a), _)| i + a.len_utf8()).unwrap_or(0));
    }
    let common = &first[..end];
    let cut = common.rfind('\n').or_else(|| common.rfind(". ").map(|i| i + 1)).unwrap_or(0);
    common[..cut].trim().to_string()
}

/// [`join_page_break`]'s join: the continuation at `slot` appended to the previous page's last question.
fn merge_continuation(prev: &mut Converted, next: &mut Converted, slot: usize, prev_page: usize) -> bool {
    use crate::model::{Kind, PartKind};
    let target = prev.doc.questions.len() - 1;
    let cont = &next.doc.questions[0];
    let host = &prev.doc.questions[target];
    let choice_pictures = |q: &crate::model::Question| match &q.kind {
        Kind::Mc { answers } => answers.iter().any(|a| a.image.is_some() || a.figure.is_some()),
        Kind::Multipart { parts } => parts.iter().any(|p| matches!(&p.kind, PartKind::Mc { answers } if answers.iter().any(|a| a.image.is_some() || a.figure.is_some()))),
        _ => false,
    };
    let cont_picture = cont.image.is_some() || cont.figure.is_some();
    let open_host = matches!(&host.kind, Kind::Short { sample } if sample.trim().is_empty());
    // Picture choices move with their answers into a host that has none, so nothing is lost
    // (holdout v15, MCAP #12: stem and scatter plot on one page, four plot choices on the next).
    if (choice_pictures(cont) && !(open_host && matches!(cont.kind, Kind::Mc { .. })))
        || (cont_picture && (host.image.is_some() || host.figure.is_some())) { return false; }
    let kind = match (&host.kind, &cont.kind) {
        (Kind::Multipart { parts: a }, Kind::Multipart { parts: b }) => {
            Kind::Multipart { parts: a.iter().chain(b).cloned().collect() }
        }
        (Kind::Multipart { parts }, Kind::Short { sample }) if sample.trim().is_empty() && !parts.is_empty() => {
            let mut parts = parts.clone();
            let last = parts.last_mut().expect("nonempty parts");
            last.stem = join_text(&last.stem, &cont.stem);
            Kind::Multipart { parts }
        }
        (Kind::Short { sample: a }, Kind::Short { sample: b }) => {
            Kind::Short { sample: if a.trim().is_empty() { b.clone() } else { a.clone() } }
        }
        // A true/false statement cut by the page break: the rest of its sentence comes as plain
        // text and the host keeps its true/false form (holdout v22, Backer #23: "... the
        // quadrilateral is a" / "parallelogram." was saved twice instead of joined).
        (Kind::Tf { correct }, Kind::Short { sample }) if sample.trim().is_empty() => Kind::Tf { correct: *correct },
        (_, other) if open_host && !matches!(other, Kind::Short { .. }) => other.clone(),
        _ => return false,
    };
    let into_part = matches!((&host.kind, &cont.kind), (Kind::Multipart { .. }, Kind::Short { .. }));
    let mut cont = next.doc.questions.remove(0);
    settle_unresolved_task(&mut cont);
    let label = prev.items.iter().find(|i| i.question_index == Some(target)).and_then(|i| i.label.clone()).unwrap_or_else(|| format!("{}", target + 1));
    let host = &mut prev.doc.questions[target];
    if !into_part { host.stem = join_text(&host.stem, &cont.stem); }
    host.kind = kind;
    if host.points.is_none() { host.points = cont.points; }
    for topic in cont.topics {
        if topic != crate::ditto::CONTINUED_TOPIC && !host.topics.contains(&topic) { host.topics.push(topic); }
    }
    if host.explanation.is_none() { host.explanation = cont.explanation; }
    if cont_picture {
        host.image = cont.image;
        host.figure = cont.figure;
    }
    let mut kept = Vec::with_capacity(next.figure_runs.len());
    for mut run in next.figure_runs.drain(..) {
        if run.question_index == 0 {
            run.question_index = target;
            prev.figure_runs.push(run);
        } else {
            run.question_index -= 1;
            kept.push(run);
        }
    }
    next.figure_runs = kept;
    for item in &mut next.items {
        if let Some(qi) = item.question_index.as_mut() && *qi > 0 { *qi -= 1; }
    }
    if let Some(host_item) = prev.items.iter_mut().find(|i| i.question_index == Some(target))
        && host_item.status == "saved_choices_pending" && matches!(prev.doc.questions[target].kind, Kind::Mc { .. }) {
        host_item.status = "saved".into();
        prev.doc.questions[target].topics.retain(|t| t != crate::ditto::CHOICES_PENDING_TOPIC);
        prev.warnings.retain(|w| !w.contains("its choices are not on this page"));
    }
    let item = &mut next.items[slot];
    item.question_index = None;
    item.merged_into = Some(target);
    item.status = "merged_into_previous_page".into();
    item.reason = Some(format!("continues question {label} from page {prev_page}; joined to that question"));
    prev.warnings.push(format!("Question {label}: joined with its continuation printed at the top of page {}.", prev_page + 1));
    next.warnings.retain(|w| !w.contains("continues a question begun on an earlier page"));
    next.warnings.push(format!("The continuation at the top of this page was joined to question {label} on page {prev_page}."));
    true
}

/// Two halves of text split by a page break, joined with one space (a word hyphenated at the break is rejoined).
fn join_text(first: &str, second: &str) -> String {
    let (a, b) = (first.trim_end(), second.trim_start());
    if a.is_empty() { return b.to_string(); }
    if b.is_empty() { return a.to_string(); }
    let mut chars = a.chars().rev();
    if chars.next() == Some('-') && chars.next().is_some_and(char::is_alphabetic) && b.starts_with(|c: char| c.is_lowercase()) {
        return format!("{}{b}", &a[..a.len() - 1]);
    }
    format!("{a} {b}")
}

/// Several documents, each read in page order, up to `VERSHION_AI_PARALLEL` documents at the same time.
/// Results come back per document, in the order given.
#[cfg(not(target_arch = "wasm32"))]
pub fn convert_documents(documents: &[(String, Vec<Vec<u8>>)], hint: &str, cfg: &AiCfg, progress: &(dyn Fn(usize, usize) + Sync)) -> Vec<Vec<Result<Converted, String>>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let total: usize = documents.iter().map(|d| d.1.len()).sum();
    let started = match begin_service(cfg, "import", total) {
        Ok(s) => s,
        Err(e) => return documents.iter().map(|d| d.1.iter().map(|_| Err(e.clone())).collect()).collect(),
    };
    let cfg = &started.cfg;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<Vec<Result<Converted, String>>>>> = documents.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|sc| {
        for _ in 0..page_parallel().min(documents.len()) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some((name, pages)) = documents.get(i) else { break };
                // A panic while reading one document fails that document's pages, not the whole batch.
                let results = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| block_on(convert_document_async(pages, hint, cfg, name, &|_, _| {
                    progress(done.fetch_add(1, Ordering::SeqCst) + 1, total);
                })))).unwrap_or_else(|p| {
                    let e = format!("The page import crashed ({}).", panic_text(&*p));
                    pages.iter().map(|_| Err(e.clone())).collect()
                });
                *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(results);
            });
        }
    });
    slots.into_iter().zip(documents).map(|(m, d)| m.into_inner().unwrap_or_else(|e| e.into_inner()).unwrap_or_else(|| d.1.iter().map(|_| Err("page was not read".to_string())).collect())).collect()
}

/// Strips an accidental markdown fence (with its language tag) and outer whitespace; the
/// `formats` parsers tolerate everything else a model might add around the import text.
pub fn extract_import_text(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(rest) = s.strip_prefix("```")
        && let Some((_, body)) = rest.split_once('\n')
    {
        let body = body.trim_end();
        let body = body.strip_suffix("```").map_or(body, str::trim_end);
        s = body;
    }
    s.trim().to_string()
}

/// Standard base64 (RFC 4648, with padding). Small local encoder; base64 is not a crate here.
fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let a = u32::from(chunk[0]);
        let b = chunk.get(1).copied().map_or(0, u32::from);
        let c = chunk.get(2).copied().map_or(0, u32::from);
        let n = (a << 16) | (b << 8) | c;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn page_question(stem: &str, kind: crate::model::Kind) -> crate::model::Question {
        crate::model::Question { id: crate::model::new_id(), stem: stem.into(), kind, points: None, difficulty: None, topics: Vec::new(), image: None, explanation: None, figure: None, created: 0, modified: 0 }
    }
    fn page_of(questions: Vec<crate::model::Question>, items: Vec<crate::ditto::SourceItem>) -> Converted {
        Converted { doc: crate::formats::ImportDoc { name: String::new(), questions, exams: Vec::new() }, warnings: Vec::new(), cropped: 0, redrawn: 0, raw_reply: String::new(), figure_runs: Vec::new(), items, context: None, source_box_review: None, direction_review: None }
    }
    fn saved(index: usize, label: &str, number: Option<u32>, status: &str, qi: usize) -> crate::ditto::SourceItem {
        crate::ditto::SourceItem { index, label: Some(label.into()), number, status: status.into(), question_index: Some(qi), figure: "none".into(), ..Default::default() }
    }
    fn short() -> crate::model::Kind { crate::model::Kind::Short { sample: String::new() } }
    fn figure_run(question_index: usize) -> FigureImportTrace {
        FigureImportTrace { executions: Vec::new(), question_index, choice: None, sees: None, steps: Vec::new(), spec: None, review: None, accepted: true, note: String::new(), error: None, failure: None }
    }

    #[test]
    fn no_redraw_starts_after_the_page_deadline_and_the_crops_are_kept() {
        let job = |question: usize| RedrawJob { question, choice: None, crop: Vec::new(), context: String::new(), printed_label: Some("1".into()), label: "1".into() };
        let past = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(900)).unwrap();
        PAGE_STARTED.with(|s| s.set(Some(past)));
        // An unreachable model: had any redraw started, it would have waited on the network or failed differently.
        let cfg = AiCfg { provider: "custom".into(), base: "http://127.0.0.1:9".into(), model: "none".into(), ..AiCfg::default() };
        let started = std::time::Instant::now();
        let out = block_on(run_redraws(&[job(0), job(1)], &cfg));
        PAGE_STARTED.with(|s| s.set(None));
        assert!(started.elapsed().as_secs_f64() < 1.0);
        assert_eq!(out.len(), 2);
        for ((redraw, trace), secs) in &out {
            assert!(redraw.is_none() && *secs == 0.0);
            assert_eq!(trace.failure.as_ref().map(|f| f.kind), Some("page_time_limit"));
        }
    }

    #[test]
    fn one_printed_picture_shared_by_several_questions_is_redrawn_once_and_reused() {
        // Holdout v25, Kent State: one graph serves 29 questions.
        let job = |question: usize, crop: &[u8], choice: Option<ChoiceRef>| RedrawJob { question, choice, crop: crop.to_vec(), context: String::new(), printed_label: Some((question + 1).to_string()), label: (question + 1).to_string() };
        let jobs = [job(0, b"graph", None), job(1, b"graph", None), job(2, b"other", None), job(3, b"graph", None), job(4, b"", None), job(5, b"", None),
            job(6, b"graph", Some(ChoiceRef { part: None, choice: 0 }))];
        assert_eq!(shared_crop_owners(&jobs), [0, 0, 2, 0, 4, 5, 6], "empty crops and answer pictures are never shared");
        let spec = crate::model::FigureSpec { id: "coordinate-grid".into(), params: Default::default() };
        let mut ok = figure_run(0);
        ok.spec = Some(spec.clone());
        let reused = reused_redraw(&(Some((crate::model::ImageRef::default(), spec.clone())), ok), &jobs[3], "1");
        assert!(reused.0.is_some() && reused.1.accepted && reused.1.question_index == 3 && reused.1.note.contains("question 1"));
        let failed = (None, out_of_time_redraw(&jobs[0]));
        let reused = reused_redraw(&failed, &jobs[1], "1");
        assert!(reused.0.is_none() && !reused.1.accepted);
        assert_eq!(reused.1.failure.as_ref().map(|f| f.kind), Some("page_time_limit"));
    }

    #[test]
    fn model_calls_stop_at_the_page_call_deadline_and_the_deadline_is_restored() {
        use std::time::{Duration, Instant};
        assert_eq!(call_timeout(), Ok(TIMEOUT), "no page, no deadline");
        {
            // A page started 1000 s ago: 110 s are left, so a call may take 110 s, not 300.
            let _page = CallDeadline::for_page(Instant::now() - Duration::from_secs(1000));
            let left = call_timeout().unwrap();
            assert!(left <= Duration::from_secs(110) && left > Duration::from_secs(100), "{left:?}");
            {
                // A worker thread's redraw near the end: no call starts, and nothing is sent.
                let _late = CallDeadline::for_page(Instant::now() - Duration::from_secs(PAGE_CALL_LIMIT_SECS - 5));
                assert_eq!(call_timeout(), Err(PAGE_TIME_LIMIT_CALL.to_string()));
                let started = Instant::now();
                let err = post_json("http://127.0.0.1:9/v1/chat/completions", serde_json::json!({}), None).unwrap_err();
                assert!(err.contains("time limit") && started.elapsed() < Duration::from_secs(1), "{err}");
            }
            assert!(call_timeout().unwrap() > Duration::from_secs(100), "the outer deadline is back");
        }
        assert_eq!(call_timeout(), Ok(TIMEOUT));
    }

    #[test]
    fn failed_pictures_get_one_more_wave_within_the_page_budget_siblings_first() {
        let job = |question: usize, label: Option<&str>| RedrawJob { question, choice: None, crop: Vec::new(), context: String::new(), printed_label: label.map(str::to_string), label: String::new() };
        let ok = |q: usize, secs: f64| ((Some((crate::model::ImageRef::default(), crate::model::FigureSpec { id: "x".into(), params: Default::default() })), figure_run(q)), secs);
        let bad = |q: usize, secs: f64| ((None, figure_run(q)), secs);
        // Question 1 split into three saved questions (1a, 1b, 1c), one failed; question 2 alone failed;
        // question 3's own picture redrew but its slow choice picture failed.
        let jobs = vec![job(0, Some("1")), job(1, Some("1")), job(2, Some("1")), job(3, Some("2")), job(4, None), job(4, None)];
        let results = vec![ok(0, 40.0), bad(1, 60.0), ok(2, 50.0), bad(3, 30.0), ok(4, 20.0), bad(4, 200.0)];
        // Page at 400 s of a 900 s budget: all three failures fit (question 2's lone picture too).
        assert_eq!(failed_retries(&jobs, &results, 400.0, 900.0), [1, 3, 5]);
        assert_eq!(failed_retries(&jobs, &results, 750.0, 900.0), [1, 3], "only retries that still fit the page budget");
        assert!(failed_retries(&jobs, &results, 880.0, 900.0).is_empty(), "a page near its budget spends no more time");
        // More than three failures: the wave keeps the ones with redrawn siblings first.
        let jobs = vec![job(0, Some("7")), job(1, Some("8")), job(2, Some("9")), job(3, Some("10")), job(4, Some("10")), job(5, Some("10"))];
        let results = vec![bad(0, 10.0), bad(1, 10.0), bad(2, 10.0), bad(3, 10.0), ok(4, 10.0), bad(5, 10.0)];
        assert_eq!(failed_retries(&jobs, &results, 100.0, 900.0), [0, 3, 5]);
    }

    #[test]
    fn a_problem_split_by_a_page_break_is_joined_into_one_question() {
        let mut prev = page_of(vec![page_question("First.", short()), page_question("Assume the sons of professional men ... Set up", short())],
            vec![saved(0, "10", Some(10), "saved", 0), saved(1, "11", Some(11), "saved", 1)]);
        let mut cont = page_question("the matrix of transition probabilities. Find the probability.", short());
        cont.topics.push(crate::ditto::CONTINUED_TOPIC.into());
        let mut next = page_of(vec![cont, page_question("Twelve.", short()), page_question("Thirteen.", short())],
            vec![saved(0, "continued", None, "saved_continued", 0), saved(1, "12", Some(12), "saved", 1), saved(2, "13", Some(13), "saved", 2)]);
        next.warnings.push("Question continued: continues a question begun on an earlier page; its number and task are not printed here, so review it with that page.".into());
        next.figure_runs.push(figure_run(2));
        assert!(join_page_break(&mut prev, &mut next, 1));
        assert_eq!(prev.doc.questions[1].stem, "Assume the sons of professional men ... Set up the matrix of transition probabilities. Find the probability.");
        assert!(prev.doc.questions[1].topics.is_empty());
        assert_eq!(next.doc.questions.iter().map(|q| q.stem.as_str()).collect::<Vec<_>>(), ["Twelve.", "Thirteen."]);
        assert_eq!(next.items.iter().map(|i| i.question_index).collect::<Vec<_>>(), [None, Some(0), Some(1)]);
        assert_eq!((next.items[0].status.as_str(), next.items[0].merged_into), ("merged_into_previous_page", Some(1)));
        assert_eq!(next.figure_runs[0].question_index, 1);
        assert!(next.warnings.iter().all(|w| !w.contains("continues a question begun")));
        assert!(prev.warnings.iter().any(|w| w.contains("Question 11: joined")));
        let json = serde_json::to_value(&next.items).unwrap();
        assert_eq!(json[0]["merged_into"], 1);
        assert!(json[1].get("merged_into").is_none());
    }

    #[test]
    fn continued_parts_and_a_moved_picture_join_but_a_second_picture_does_not() {
        use crate::model::{Kind, Part, PartKind};
        let part = |s: &str| Part { stem: s.into(), kind: PartKind::Short { sample: String::new() } };
        let mut prev = page_of(vec![page_question("Use the table.", Kind::Multipart { parts: vec![part("a"), part("b")] })], vec![saved(0, "4", Some(4), "saved", 0)]);
        let mut cont = page_question("", Kind::Multipart { parts: vec![part("c")] });
        cont.image = Some(crate::model::ImageRef { file: "media/x.png".into(), width: 1, height: 1, worksheet_alt: None });
        let mut next = page_of(vec![cont], vec![saved(0, "continued", None, "saved_continued", 0)]);
        next.figure_runs.push(figure_run(0));
        assert!(join_page_break(&mut prev, &mut next, 1));
        let Kind::Multipart { parts } = &prev.doc.questions[0].kind else { panic!() };
        assert_eq!(parts.iter().map(|p| p.stem.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(prev.doc.questions[0].stem, "Use the table.");
        assert!(prev.doc.questions[0].image.is_some());
        assert_eq!((prev.figure_runs.len(), prev.figure_runs[0].question_index, next.figure_runs.len()), (1, 0, 0));
        // Text continuing the last part goes to that part.
        let mut prev = page_of(vec![page_question("Lead.", Kind::Multipart { parts: vec![part("a) Find the"), part("b) Show that the prob-")] })], vec![saved(0, "4", Some(4), "saved", 0)]);
        let mut next = page_of(vec![page_question("ability is one half.", short())], vec![saved(0, "continued", None, "saved_continued", 0)]);
        assert!(join_page_break(&mut prev, &mut next, 1));
        let Kind::Multipart { parts } = &prev.doc.questions[0].kind else { panic!() };
        assert_eq!(parts[1].stem, "b) Show that the probability is one half.");
        // Both halves carry a picture (holdout v12, SCSA #6): no join; the continuation keeps its
        // picture and takes the host's number and lead text.
        let mut host = page_question("The graph is shown below.", short());
        host.image = Some(crate::model::ImageRef::default());
        let mut cont = page_question(&format!("(b) Use the second graph.\n\n{}", crate::ditto::UNRESOLVED_TASK), short());
        cont.image = Some(crate::model::ImageRef::default());
        cont.topics.push(crate::ditto::CONTINUED_TOPIC.into());
        cont.topics.push(crate::ditto::UNRESOLVED_TOPIC.into());
        let mut prev = page_of(vec![host], vec![saved(0, "6", Some(6), "saved", 0)]);
        let mut next = page_of(vec![cont], vec![saved(0, "continued", None, "saved_continued", 0)]);
        assert!(join_page_break(&mut prev, &mut next, 1));
        assert_eq!(prev.doc.questions[0].stem, "The graph is shown below.");
        assert_eq!(next.doc.questions[0].stem, "The graph is shown below.\n\n(b) Use the second graph.");
        assert!(next.doc.questions[0].image.is_some() && next.doc.questions[0].topics.is_empty());
        let item = &next.items[0];
        assert_eq!((item.number, item.label.as_deref(), item.status.as_str(), item.question_index), (Some(6), Some("6 (continued)"), "saved", Some(0)));
        // No continuation on the next page: nothing changes.
        let mut next = page_of(vec![page_question("Three.", short())], vec![saved(0, "3", Some(3), "saved", 0)]);
        assert!(!join_page_break(&mut prev, &mut next, 1));
        // A host with no printed number: the continuation stays flagged.
        let mut prev = page_of(vec![page_question("Intro.", short())], vec![saved(0, "", None, "saved", 0)]);
        let mut next = page_of(vec![page_question("more", Kind::Mc { answers: vec![crate::model::Answer::new("x", true)] })], vec![saved(0, "continued", None, "saved_continued", 0)]);
        next.doc.questions[0].image = Some(crate::model::ImageRef::default());
        prev.doc.questions[0].image = Some(crate::model::ImageRef::default());
        assert!(!join_page_break(&mut prev, &mut next, 1));
        assert_eq!(next.items[0].status, "saved_continued");
    }

    #[test]
    fn a_continuation_whose_status_a_later_review_replaced_is_still_linked_and_keeps_that_state() {
        // Holdout v13, SEC JC #6: the scope review set saved_figure_box_unresolved on the continuation.
        use crate::model::{Kind, Part, PartKind};
        let part = |s: &str| Part { stem: s.into(), kind: PartKind::Short { sample: String::new() } };
        let mut host = page_question("John looked up the figures.", Kind::Multipart { parts: vec![part("(a)"), part("(b)")] });
        host.image = Some(crate::model::ImageRef::default());
        let mut prev = page_of(vec![host], vec![saved(0, "6", Some(6), "saved", 0)]);
        let mut cont = page_question("", Kind::Multipart { parts: vec![part("(c) Draw two bars."), part("(d)")] });
        cont.topics.push(crate::ditto::CONTINUED_TOPIC.into());
        let mut next = page_of(vec![cont], vec![saved(0, "continued", None, "saved_figure_box_unresolved", 0)]);
        assert!(join_page_break(&mut prev, &mut next, 1));
        let item = &next.items[0];
        assert_eq!((item.number, item.label.as_deref(), item.status.as_str()), (Some(6), Some("6 (continued)"), "saved_figure_box_unresolved"));
        assert_eq!(next.doc.questions[0].stem, "John looked up the figures.");
        assert!(next.doc.questions[0].topics.is_empty());
        // Without the continued topic, an unresolved first item is not taken for a continuation.
        let mut next = page_of(vec![page_question("Seven.", short())], vec![saved(0, "7", Some(7), "saved_figure_box_unresolved", 0)]);
        assert!(!join_page_break(&mut prev, &mut next, 1));
    }

    #[test]
    fn picture_choices_on_the_next_page_join_a_stem_that_had_none() {
        // Holdout v15, MCAP #12: stem and scatter plot end page 1; the four plot choices open page 2.
        use crate::model::{Answer, Kind};
        let mut host = page_question("Which graph shows the best model?", short());
        host.image = Some(crate::model::ImageRef::default());
        host.topics.push(crate::ditto::CHOICES_PENDING_TOPIC.into());
        let mut prev = page_of(vec![page_question("Eleven.", short()), host],
            vec![saved(0, "11", Some(11), "saved", 0), saved(1, "12", Some(12), "saved_choices_pending", 1)]);
        let pictured = |t: &str| { let mut a = Answer::new(t, false); a.image = Some(crate::model::ImageRef::default()); a };
        let mut cont = page_question(crate::ditto::UNRESOLVED_TASK, Kind::Mc { answers: vec![pictured("A"), pictured("B"), pictured("C"), pictured("D")] });
        cont.topics.extend([crate::ditto::CONTINUED_TOPIC.into(), crate::ditto::UNRESOLVED_TOPIC.into()]);
        let mut next = page_of(vec![cont, page_question("Thirteen.", short())],
            vec![saved(0, "continued", None, "saved_continued", 0), saved(1, "13", Some(13), "saved", 1)]);
        let mut choice_run = figure_run(0);
        choice_run.choice = Some(ChoiceRef { part: None, choice: 2 });
        next.figure_runs.push(choice_run);
        assert!(join_page_break(&mut prev, &mut next, 1));
        let host = &prev.doc.questions[1];
        assert_eq!(host.stem, "Which graph shows the best model?");
        let Kind::Mc { answers } = &host.kind else { panic!("{:?}", host.kind) };
        assert_eq!(answers.len(), 4);
        assert!(answers.iter().all(|a| a.image.is_some()) && host.image.is_some());
        assert!(host.topics.is_empty());
        assert_eq!(prev.items[1].status, "saved");
        assert_eq!((prev.figure_runs.len(), prev.figure_runs[0].question_index, prev.figure_runs[0].choice.map(|c| c.choice)), (1, 1, Some(2)));
        assert_eq!((next.items[0].status.as_str(), next.items[0].merged_into, next.items[1].question_index), ("merged_into_previous_page", Some(1), Some(0)));
        // A host that already has its own choices keeps them: the pictured choices are not merged in.
        let mut prev = page_of(vec![page_question("Pick one.", Kind::Mc { answers: vec![Answer::new("x", true), Answer::new("y", false)] })], vec![saved(0, "4", Some(4), "saved", 0)]);
        let mut cont = page_question("", Kind::Mc { answers: vec![pictured("A"), pictured("B")] });
        cont.topics.push(crate::ditto::CONTINUED_TOPIC.into());
        let mut next = page_of(vec![cont], vec![saved(0, "continued", None, "saved_continued", 0)]);
        assert!(join_page_break(&mut prev, &mut next, 1));
        assert_eq!(next.items[0].status, "saved", "linked by number instead");
        assert!(matches!(&prev.doc.questions[0].kind, Kind::Mc { answers } if answers.len() == 2));
    }

    #[test]
    fn a_continued_problem_split_per_figure_takes_the_host_number_and_shared_lead() {
        // Holdout v12, Utah grade 8: 1a-1d (one grid each) on page 1, parts e-h on page 2.
        let lead = "Solve the system of linear equations graphically.\nIf there is one solution, verify it.";
        let pictured = |stem: String| { let mut q = page_question(&stem, short()); q.image = Some(crate::model::ImageRef::default()); q };
        let mut prev = page_of(["a", "b", "c", "d"].iter().map(|p| pictured(format!("{lead}\n{p}. y = x"))).collect(),
            ["1a", "1b", "1c", "1d"].iter().enumerate().map(|(i, l)| saved(i, l, Some(1), "saved", i)).collect());
        let mut next = page_of(["e", "f", "g", "h"].iter().map(|p| pictured(format!("{p}. y = 2x"))).collect(),
            ["e", "f", "g", "h"].iter().enumerate().map(|(i, p)| saved(i, &format!("continued{p}"), None, "saved_continued", i)).collect());
        next.items.push(saved(4, "2", Some(2), "saved", 4));
        next.doc.questions.push(page_question("Two.", short()));
        assert!(join_page_break(&mut prev, &mut next, 1));
        assert_eq!(next.items.iter().map(|i| i.label.clone().unwrap()).collect::<Vec<_>>(), ["1e", "1f", "1g", "1h", "2"]);
        assert!(next.items[..4].iter().all(|i| i.number == Some(1) && i.status == "saved"));
        assert_eq!(next.doc.questions[0].stem, format!("{lead}\n\ne. y = 2x"));
        assert_eq!(next.doc.questions[4].stem, "Two.");
        assert_eq!(shared_lead(&["Find it.\na) one", "Find it.\nb) two"]), "Find it.");
        assert_eq!(shared_lead(&["a) one", "b) two"]), "");
    }

    #[test]
    fn a_true_false_statement_cut_by_the_page_break_is_joined_and_stays_true_false() {
        // Holdout v22, Backer #23: "... then the quadrilateral is a" / "parallelogram."
        use crate::model::Kind;
        let mut prev = page_of(vec![page_question("True or False\n\nA square is a parallelogram.", Kind::Tf { correct: false }),
                page_question("True or False\n\nIf two consecutive angles of a quadrilateral are right angles, then the quadrilateral is a", Kind::Tf { correct: false })],
            vec![saved(0, "22", Some(22), "saved", 0), saved(1, "23", Some(23), "saved", 1)]);
        let mut cont = page_question("parallelogram.", short());
        cont.topics.push(crate::ditto::CONTINUED_TOPIC.into());
        let mut next = page_of(vec![cont, page_question("If a diagonal ...", Kind::Tf { correct: false })],
            vec![saved(0, "continued", None, "saved_continued", 0), saved(1, "24", Some(24), "saved", 1)]);
        assert!(join_page_break(&mut prev, &mut next, 1));
        let host = &prev.doc.questions[1];
        assert!(matches!(host.kind, Kind::Tf { .. }), "{:?}", host.kind);
        assert!(host.stem.ends_with("the quadrilateral is a parallelogram."), "{}", host.stem);
        assert_eq!(next.items[0].status, "merged_into_previous_page");
        assert_eq!(next.doc.questions.len(), 1);
    }

    fn settings(provider: &str, model: &str, base: &str) -> Settings {
        Settings { ai_provider: provider.into(), ai_model: model.into(), ai_base: base.into(), dark: bool::default(), ..Default::default() }
    }

    #[test]
    fn legacy_settings_keep_provider_model_and_compatible_output() {
        let settings:Settings=serde_json::from_value(json!({"ai_provider":"custom","ai_base":"https://my.example/v1","ai_model":"own-model"})).unwrap();
        let cfg=AiCfg::from(&settings);
        assert_eq!((cfg.provider.as_str(),cfg.base.as_str(),cfg.model.as_str()),("custom","https://my.example/v1","own-model"));
        assert_eq!(cfg.output_mode,OutputMode::Json); assert!(!cfg.native_tools); assert!(cfg.operation.is_none());
        assert_eq!(AiCfg::from(&Settings::default()).provider,"ollama");
    }

    #[test]
    fn prompt_names_every_type_and_the_figure_rules() {
        let p = transcription_prompt("");
        for ty in ["multiple-choice", "true-false", "matching", "fill-in-the-blank", "short-answer", "multipart"] {
            assert!(p.contains(ty), "prompt must name {ty}");
        }
        for must in ["___", "\"box\"", "queshion/ditto", "No markdown fences", "[ymin, xmin, ymax, xmax]", "0 to 1000 grid"] {
            assert!(p.contains(must), "prompt must mention {must}");
        }
    }

    #[test]
    fn prompt_appends_the_user_hint() {
        let p = transcription_prompt("page 2 is multiple choice");
        assert!(p.contains("User note about this source:\npage 2 is multiple choice"), "{p}");
        // Empty hint changes nothing.
        assert_eq!(transcription_prompt("  "), TRANSCRIBE_PROMPT);
    }

    #[test]
    fn extract_strips_fences_and_whitespace() {
        assert_eq!(extract_import_text("  \n```text\nMC\nQ?\n*a. 1\n```\n  "), "MC\nQ?\n*a. 1");
        assert_eq!(extract_import_text("```\nMC\nQ?\n*a. 1\n```"), "MC\nQ?\n*a. 1");
        assert_eq!(extract_import_text(" MC\nQ? "), "MC\nQ?");
        // No content line after the fence: left as-is for the parsers to report.
        assert_eq!(extract_import_text("```junk"), "```junk");
    }

    #[test]
    #[ignore = "requires VERSHION_SOURCE_SCOPE_FIXTURES with pinned local source replies and output paths"]
    fn write_source_scope_contact_sheets() {
        let path=std::env::var("VERSHION_SOURCE_SCOPE_FIXTURES").unwrap();
        let fixtures:Vec<Value>=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for fixture in fixtures {
            let page=std::fs::read(fixture["source_png"].as_str().unwrap()).unwrap();
            let previews=crate::ditto::source_figure_previews(fixture["raw_reply"].as_str().unwrap(),&page,fixture["page_no"].as_u64().unwrap() as usize);
            assert_eq!(previews.len(),fixture["expected_crops"].as_u64().unwrap() as usize);
            let sheet=source_review_contact_sheet(&previews).unwrap();
            let output=std::path::Path::new(fixture["output"].as_str().unwrap());
            std::fs::create_dir_all(output.parent().unwrap()).unwrap();std::fs::write(output,sheet).unwrap();
        }
    }

    #[test]
    fn many_source_crops_stay_in_one_readable_sheet_with_their_original_pixels() {
        let previews:Vec<_>=(0..12).map(|i|{
            let color=if i%2==0 {image::Rgb([255,0,0])} else {image::Rgb([0,0,255])};
            let image=image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(80,60,color));
            let mut png=Vec::new();image.write_to(&mut std::io::Cursor::new(&mut png),image::ImageFormat::Png).unwrap();
            (i,(i+1).to_string(),png)
        }).collect();
        let png=source_review_contact_sheet(&previews).unwrap();
        let image=image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(image.dimensions(),(1260,1440));
        for i in 0..12 {
            let color=image.get_pixel((i%3)*420+210,(i/3)*360+190).0;
            assert_eq!(color,if i%2==0 {[255,0,0]} else {[0,0,255]},"source crop {i} must remain visible in its own labeled tile");
        }
    }

    /// A one-connection-per-request stub relay: answers `replies` in order, records each request line
    /// and body, and stops when they run out.
    #[test]
    fn a_refused_connection_is_retried_once_and_then_reaches_the_server() {
        use std::io::{Read, Write};
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        // Nothing listens for the first attempt; a server starts during the retry pause.
        let server = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf);
            let body = r#"{"ok":true}"#;
            write!(sock, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let got = super::post_json(&format!("http://127.0.0.1:{port}/v1/chat/completions"), serde_json::json!({}), None);
        server.join().unwrap();
        assert_eq!(got.unwrap(), serde_json::json!({"ok":true}));
        // Still refused after the retry: one honest error, not a loop.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let started = std::time::Instant::now();
        let err = super::post_json(&format!("http://127.0.0.1:{closed}/x"), serde_json::json!({}), None).unwrap_err();
        assert!(err.contains("Can't reach") && started.elapsed() < std::time::Duration::from_secs(10), "{err}");
    }
    pub(crate) fn stub_relay(replies: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<(String, String)>>) {
        stub_relay_seen(replies, false)
    }
    /// [`stub_relay`] that records each request's whole head (request line and every header line,
    /// as sent) instead of only its request line.
    pub(crate) fn stub_relay_heads(replies: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<(String, String)>>) {
        stub_relay_seen(replies, true)
    }
    /// The step a request head recorded by [`stub_relay_heads`] was labelled with, if any.
    pub(crate) fn sent_step(head: &str) -> Option<String> {
        let name = format!("{}:", STEP_HEADER.to_ascii_lowercase());
        let mut steps = head.lines().filter(|l| l.to_ascii_lowercase().starts_with(&name)).map(|l| l[name.len()..].trim().to_string());
        let step = steps.next();
        assert!(steps.next().is_none(), "one step header at most: {head}");
        step
    }
    fn stub_relay_seen(replies: Vec<(u16, String)>, heads: bool) -> (String, std::thread::JoinHandle<Vec<(String, String)>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/ai", listener.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, body) in replies {
                let (mut sock, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head_end, want) = loop {
                    let n = sock.read(&mut chunk).unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..p]).to_ascii_lowercase();
                        let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                        break (p + 4, len);
                    }
                };
                while buf.len() < head_end + want {
                    let n = sock.read(&mut chunk).unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                }
                let line = if heads { String::from_utf8_lossy(&buf[..head_end - 4]).to_string() } else { String::from_utf8_lossy(&buf).lines().next().unwrap_or("").to_string() };
                seen.push((line, String::from_utf8_lossy(&buf[head_end..]).to_string()));
                let reply = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                sock.write_all(reply.as_bytes()).unwrap();
            }
            seen
        });
        (base, h)
    }

    fn relay_cfg(base: &str) -> AiCfg {
        AiCfg { provider: "workers".into(), base: base.into(), model: String::new(), ..AiCfg::default() }
    }

    /// Review finding 1: the import page's Buy credits notice showed only for the QA hook. A real refusal, as the
    /// relay answers a service start and the import's poll receives it, now raises it.
    #[test]
    fn a_real_refusal_for_lack_of_credits_raises_the_import_buy_credits_notice() {
        let refusal = json!({ "error": { "code": "insufficient_credits", "message": format!("{} This needs 1 credits; you have 0 first-month, 0 plan and 0 pack credits left.", vershion_ai_core::OUT_OF_CREDITS) }, "needed": 1, "missing": 1 });
        let (base, server) = stub_relay(vec![(402, refusal.to_string())]);
        let err = block_on(operation::start_controlled(&relay_cfg(&base), "import", 1, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)))).unwrap_err();
        server.join().unwrap();
        let tmp = std::env::temp_dir().join(format!("vs-credits-notice-{}", std::process::id()));
        crate::store::init(Box::new(crate::store::FsBackend::new(tmp)));
        let mut app = crate::App::new_from(&egui::Context::default());
        let (line, notice) = crate::importui::fail_a_read_for_test(&mut app, err);
        assert!(line.starts_with(vershion_ai_core::OUT_OF_CREDITS), "{line}");
        assert!(notice, "the Buy credits notice shows");
        // an ordinary failure keeps its wording and no notice
        let (line, notice) = crate::importui::fail_a_read_for_test(&mut app, "The model timed out.".into());
        assert_eq!((line.as_str(), notice), ("The AI couldn't read that: The model timed out.", false));
        // wrapped by a page prefix, the refusal is still recognised
        let (_, notice) = crate::importui::fail_a_read_for_test(&mut app, format!("Page 2: {} This needs 1 credits.", vershion_ai_core::OUT_OF_CREDITS));
        assert!(notice);
    }

    #[test]
    fn the_servers_refusal_for_lack_of_credits_reaches_the_app_by_its_prefix() {
        let refusal = json!({ "error": { "code": "insufficient_credits", "message": format!("{} This needs 2 credits; you have 0 first-month, 0 plan and 0 pack credits left.", vershion_ai_core::OUT_OF_CREDITS) }, "needed": 2, "missing": 2 });
        let (base, server) = stub_relay(vec![(402, refusal.to_string())]);
        let err = block_on(operation::start_controlled(&relay_cfg(&base), "figure", 0, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)))).unwrap_err();
        server.join().unwrap();
        assert!(err.starts_with(vershion_ai_core::OUT_OF_CREDITS), "{err}");
        let run = crate::figure_agent::AgentRun { error: Some(err), ..Default::default() };
        assert!(matches!(crate::airedraw::decide(&run, None, false), crate::airedraw::Outcome::OutOfCredits { .. }));
    }

    #[test]
    fn an_account_import_keeps_its_crops_and_an_own_key_import_redraws_them() {
        let account = AiCfg::from(&Settings { ai_provider: "account".into(), ..Default::default() });
        assert!(!redraws_on_import(&account), "the account server's import is text plus crops");
        if !crate::ai::cheap::cheap_flag(crate::ai::cheap::NO_REDRAW) {
            assert!(redraws_on_import(&AiCfg::default()), "the own key still redraws");
        }
    }

    #[test]
    fn a_stronger_redraw_opens_figure_strong_and_reports_its_outcome_on_that_session() {
        let session = "0123456789abcdef0123456789abcdef";
        let (base, server) = stub_relay(vec![
            (200, json!({ "session": session, "credits": 5, "paid": 5, "calls": 40 }).to_string()),
            (200, json!({ "recorded": true, "refunded": true, "credits": 5 }).to_string()),
        ]);
        let cfg = relay_cfg(&base);
        let started = block_on(operation::start_controlled(&cfg, "figure_strong", 0, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)))).unwrap();
        let session_seen = started.cfg.operation.as_ref().and_then(|o| o.session.clone());
        assert_eq!(session_seen.as_deref(), Some(session), "the session id comes back on the operation");
        let done = CatalogRedraw { run: Default::default(), leak: None, passed: false, session: session_seen, cfg: started.cfg };
        let reply = report_redraw_outcome(&done, "no_fit").unwrap().expect("reported on the relay");
        assert_eq!(reply["refunded"], true);
        let seen = server.join().unwrap();
        assert!(seen[0].0.starts_with("POST /ai/service"), "{:?}", seen[0].0);
        let opened: Value = serde_json::from_str(&seen[0].1).unwrap();
        assert_eq!((opened["service"].as_str(), opened["pages"].as_i64()), (Some("figure_strong"), Some(0)));
        assert!(seen[1].0.starts_with("POST /ai/outcome"), "{:?}", seen[1].0);
        let told: Value = serde_json::from_str(&seen[1].1).unwrap();
        assert_eq!(told, json!({ "session": session, "outcome": "no_fit" }));
        // the own key has no session and reports nothing
        let own = CatalogRedraw { run: Default::default(), leak: None, passed: false, session: None, cfg: AiCfg::default() };
        assert_eq!(report_redraw_outcome(&own, "no_fit").unwrap(), None);
    }

    #[test]
    fn the_hosted_ai_goes_to_the_account_server_with_the_accounts_token() {
        let mut st = Settings { ai_provider: "account".into(), ..Default::default() };
        st.ai_base = "https://typed.example/ignored".into();
        set_account_ai(Some(("https://pool.example/".into(), std::sync::Arc::new(|| Some("tok-1".to_string())))));
        let cfg = AiCfg::from(&st);
        assert_eq!((cfg.provider.as_str(), cfg.base.as_str()), ("account", "https://pool.example/ai"));
        assert!(cfg.is_relay() && !cfg.uses_key() && cfg.has_key_or_needs_none());
        assert_eq!(request_key(&cfg).as_deref(), Some("tok-1"));
        assert!(account_ai_ready());
        // signed out: no address and no token, so nothing is sent for anybody else's account
        set_account_ai(None);
        let cfg = AiCfg::from(&st);
        assert!(cfg.base.is_empty() && request_key(&cfg).is_none() && !account_ai_ready());
    }

    #[test]
    fn a_job_is_started_followed_and_read_in_page_order() {
        let done = r#"{"status":"done","pages_done":3,"pages_total":3,"error":null,"result":{"pages":[{"page":2,"error":"model_failed"},{"page":1,"text":"ONE"},{"page":3,"text":"THREE"}]}}"#;
        let (base, h) = stub_relay(vec![
            (202, r#"{"job_id":"abc"}"#.into()),
            (200, r#"{"status":"running","pages_done":1,"pages_total":3,"result":{"pages":[]}}"#.into()),
            (200, done.into()),
        ]);
        let seen_progress = std::sync::Mutex::new(Vec::new());
        let pages: [(&[u8], &str); 3] = [(b"p1", "image/png"), (b"p2", "image/png"), (b"p3", "image/png")];
        let out = job_texts(&pages, "  Quiz 4  ", &relay_cfg(&base), &|d, t| seen_progress.lock().unwrap().push((d, t))).unwrap();
        // Page order, not the order the worker listed them in; a failed page says why.
        assert_eq!(out, vec![Ok("ONE".to_string()), Err("model_failed".to_string()), Ok("THREE".to_string())]);
        assert_eq!(*seen_progress.lock().unwrap(), vec![(1, 3), (3, 3)]);
        let seen = h.join().unwrap();
        assert_eq!(seen[0].0, "POST /ai/import HTTP/1.1");
        assert_eq!(seen[1].0, "GET /ai/import/abc HTTP/1.1");
        let sent: Value = serde_json::from_str(&seen[0].1).unwrap();
        assert_eq!(sent["hint"], "Quiz 4");
        assert_eq!(sent["pages"].as_array().unwrap().len(), 3);
        assert_eq!(sent["pages"][0]["mime"], "image/png");
        assert_eq!(sent["pages"][0]["b64"], base64_encode(b"p1"));
    }

    #[test]
    fn a_job_the_relay_refuses_or_fails_is_an_error_so_the_caller_can_fall_back() {
        let pages: [(&[u8], &str); 1] = [(b"p", "image/png")];
        // An older relay without the job routes.
        let (base, h) = stub_relay(vec![(404, r#"{"error":{"message":"not found"}}"#.into())]);
        assert!(job_texts(&pages, "", &relay_cfg(&base), &|_, _| {}).unwrap_err().contains("404"));
        h.join().unwrap();
        // A quota refusal names itself.
        let (base, h) = stub_relay(vec![(429, r#"{"error":{"code":"quota_exhausted","message":"The AI allowance for today is used up."}}"#.into())]);
        assert!(job_texts(&pages, "", &relay_cfg(&base), &|_, _| {}).unwrap_err().contains("used up"));
        h.join().unwrap();
        // A job that failed outright.
        let (base, h) = stub_relay(vec![(202, r#"{"job_id":"j"}"#.into()), (200, r#"{"status":"failed","error":"No page could be read.","result":{"pages":[]}}"#.into())]);
        assert_eq!(job_texts(&pages, "", &relay_cfg(&base), &|_, _| {}).unwrap_err(), "No page could be read.");
        h.join().unwrap();
        // No URL set.
        assert!(job_texts(&pages, "", &relay_cfg(""), &|_, _| {}).unwrap_err().contains("relay URL"));
    }

    #[test]
    fn a_page_the_job_did_not_return_counts_as_unread() {
        let job: Value = serde_json::from_str(r#"{"result":{"pages":[{"page":1,"text":"A"},{"page":9,"text":"stray"},{"page":0,"text":"zero"}]}}"#).unwrap();
        assert_eq!(job_pages(&job, 2), vec![Ok("A".to_string()), Err("no reply".to_string())]);
    }

    #[test]
    fn cfg_maps_the_relay_provider() {
        let c = AiCfg::from(&settings("workers", "", "https://relay.example/ai/"));
        assert_eq!(c.provider, "workers");
        assert_eq!(c.base, "https://relay.example/ai");
        assert_eq!(c.model, WORKERS_DEFAULT_MODEL);
        assert!(c.uses_key(), "the relay needs its relay key");
        assert!(c.key_source_help().contains("relay"));
        // The aliases map to the same provider; an empty base stays empty so chat_turns says to set it.
        assert_eq!(AiCfg::from(&settings("relay", "", "")).provider, "workers");
        assert_eq!(AiCfg::from(&settings("workers-ai", "", "")).base, "");
    }

    #[test]
    fn a_self_hosted_ollama_url_is_used_and_a_bad_one_falls_back() {
        let mut st = settings("ollama", "", "https://not-for-ollama.example/v1");
        assert_eq!(AiCfg::from(&st).base, OLLAMA_DEFAULT_BASE, "the Custom URL must not leak into Ollama");
        st.ollama_base = " http://gpu-box.lan:11434/ ".into();
        assert_eq!(AiCfg::from(&st).base, "http://gpu-box.lan:11434");
        st.ollama_base = "gpu-box.lan".into();
        assert_eq!(AiCfg::from(&st).base, OLLAMA_DEFAULT_BASE, "a URL without a scheme is ignored");
    }

    #[test]
    fn a_server_that_refuses_json_mode_is_asked_again_without_it_and_remembered() {
        let refusal = r#"{"error":"'response_format.type' must be 'json_schema' or 'text'"}"#;
        let ok = r#"{"choices":[{"message":{"content":"{\"ok\":true}"}}]}"#;
        let (base, h) = stub_relay(vec![(400, refusal.into()), (200, ok.into()), (200, ok.into())]);
        let cfg = AiCfg { provider: "custom".into(), base: base.clone(), model: "m".into(), ..AiCfg::default() };
        assert_eq!(openai_chat_once(&cfg, "p", "image/png", &[], 0.0).unwrap(), "{\"ok\":true}");
        assert_eq!(openai_chat_once(&cfg, "p", "image/png", &[], 0.0).unwrap(), "{\"ok\":true}");
        let seen = h.join().unwrap();
        assert_eq!(seen.len(), 3);
        assert!(seen[0].1.contains("response_format"));
        assert!(!seen[1].1.contains("response_format"), "the retry drops JSON mode");
        assert!(!seen[2].1.contains("response_format"), "and so does the next call");
    }

    #[test]
    fn json_mode_is_only_dropped_for_a_400_that_names_it() {
        let (base, h) = stub_relay(vec![(400, r#"{"error":"model not found"}"#.into())]);
        let cfg = AiCfg { provider: "custom".into(), base, model: "m".into(), ..AiCfg::default() };
        assert!(openai_chat_once(&cfg, "p", "image/png", &[], 0.0).is_err());
        assert_eq!(h.join().unwrap().len(), 1, "no retry for an unrelated 400");
    }

    #[test]
    fn openrouter_is_asked_not_to_reason_and_to_report_cost() {
        let ok = r#"{"choices":[{"message":{"content":"{}"}}]}"#;
        let (base, h) = stub_relay(vec![(200, ok.into())]);
        let cfg = AiCfg { provider: "openrouter".into(), base, model: "m".into(), ..AiCfg::default() };
        openai_chat_once(&cfg, "p", "image/png", &[], 0.0).unwrap();
        let body = &h.join().unwrap()[0].1;
        assert!(body.contains(r#""reasoning":{"enabled":false}"#) && body.contains(r#""usage":{"include":true}"#));
    }

    #[test]
    fn the_hosted_ai_with_nobody_signed_in_says_so_and_sends_nothing() {
        // The address comes from the signed-in account; without it the old code posted to a relative "/service".
        let cfg = AiCfg { provider: "account".into(), base: String::new(), model: "m".into(), ..AiCfg::default() };
        let err = begin_service(&cfg, "import", 1).unwrap_err();
        // It names a place the teacher can find: Settings, then Account.
        assert!(err.starts_with("Sign in first: Settings, then Account"), "{err}");
    }

    #[test]
    fn a_service_session_is_started_and_rides_on_later_calls() {
        let ok = r#"{"choices":[{"message":{"content":"{}"}}]}"#;
        let started = r#"{"session":"abc123","credits":2,"left":38}"#;
        let (base, h) = stub_relay(vec![(200, started.into()), (200, ok.into())]);
        let cfg = AiCfg { provider: "workers".into(), base, model: String::new(), ..AiCfg::default() };
        let c = begin_service(&cfg, "import", 4).unwrap();
        assert_eq!((c.credits,c.left), (2,Some(38)));
        chat_turns(&c.cfg, &[Turn::new("user","p")],0.0).unwrap();
        let seen = h.join().unwrap();
        assert!(seen[0].0.contains("/ai/service"));
        assert!(seen[0].1.contains(r#""service":"import""#) && seen[0].1.contains(r#""pages":4"#));
        assert!(seen[1].1.contains(r#""session":"abc123""#));
        let (base, h) = stub_relay(vec![(200, r#"{"session":null,"credits":0,"unlimited":true}"#.into()), (200, ok.into())]);
        let cfg = AiCfg { provider: "workers".into(), base, model: String::new(), ..AiCfg::default() };
        let started=begin_service(&cfg, "import", 1).unwrap();
        openai_chat_once(&started.cfg, "p", "image/png", &[], 0.0).unwrap();
        assert!(!h.join().unwrap()[1].1.contains("session"));
    }

    #[test]
    fn dad_ai_refusals_read_as_teacher_sentences() {
        let dad = AiCfg { provider: "account".into(), base: "http://x/ai".into(), model: String::new(), ..AiCfg::default() };
        let m = |e: &str| account_message(&dad, e);
        assert!(m("This needs 1 credits and you have 0 left this week and 0 purchased.").starts_with("The hosted AI is out of credits for this week."));
        assert!(m("http://x/ai/chat/completions answered 401: Sign in first, or use the relay key.").starts_with("Your sign-in has ended."));
        assert!(m("http://x/ai/chat/completions answered 402: This AI session has ended or used its calls.").contains("Press Write again"));
        assert!(m("http://x/ai/service answered 429: The AI allowance for today is used up.").contains("today's limit"));
        assert!(m("http://x/ai/chat/completions answered 503: This deployment has no OpenRouter key.").starts_with("The hosted AI isn't ready"));
        assert!(m("Can't reach http://x/ai/service: Connection refused").starts_with("Couldn't reach the verSHion server"));
        // Every one is shown as written, not replaced by the general "out of credit with your AI provider" line.
        for e in ["This needs 1 credits and you have 0 left this week and 0 purchased.", "x answered 401: no", "x answered 503: no", "Can't reach x: y"] {
            assert_eq!(crate::mom::form::plain_error(&m(e)), m(e));
        }
        // Another AI's errors are not touched here.
        let other = AiCfg { provider: "openrouter".into(), ..dad.clone() };
        assert_eq!(account_message(&other, "x answered 401: bad key"), "x answered 401: bad key");
    }

    #[test]
    fn relay_chat_asks_for_text_when_it_wants_text_and_carries_the_session() {
        let dad = AiCfg { provider: "account".into(), base: "http://x/ai".into(), model: String::new(), ..AiCfg::default() };
        let turns = [Turn::new("user", "hi".to_string())];
        let text = engine::free_request(&dad, &turns, 0.2, None);
        assert_eq!(text["response_format"], json!({"type": "text"}));
        let json_req = engine::body(&dad, engine::messages(&turns, false), 0.2);
        assert_eq!(json_req["response_format"], json!({"type": "json_object"}));
        let other = AiCfg { provider: "openrouter".into(), ..dad };
        assert!(engine::free_request(&other, &turns, 0.2, None).get("response_format").is_none());
    }

    #[test]
    fn a_refused_service_says_what_the_relay_said() {
        let body = r#"{"error":{"code":"insufficient_credits","message":"This needs 2 credits and you have 0 left this week."}}"#;
        let (base, h) = stub_relay(vec![(402, body.into())]);
        let cfg = AiCfg { provider: "workers".into(), base, model: String::new(), ..AiCfg::default() };
        assert_eq!(begin_service(&cfg, "import", 1).unwrap_err(), "This needs 2 credits and you have 0 left this week.");
        h.join().unwrap();
        assert_eq!(begin_service(&AiCfg { provider: "ollama".into(), base: String::new(), model: String::new(), ..AiCfg::default() }, "import", 1).unwrap().credits, 0);
    }

    fn chat_reply(text: &str) -> (u16, String) {
        (200, json!({"choices":[{"message":{"content":text},"finish_reason":"stop"}]}).to_string())
    }

    fn ditto_page(first: &str, instruction: &str, inherited: Option<u64>) -> String {
        let mut section = json!({"title":"","instructions":instruction});
        if let Some(p) = inherited { section["inheritedFromPage"] = json!(p); }
        json!({"format":"queshion/ditto","formatVersion":"0.1.0","bank":{"name":"Fractions","questions":[{"id":"q1","label":first,"type":"short-answer","stem":format!("$({first})/(5)$")}]},
            "exams":[{"name":"Fractions","sections":[section],"positions":[{"question":"q1","section":0}]}]}).to_string()
    }

    #[test]
    fn a_document_reads_each_page_with_the_earlier_directions_and_the_next_document_starts_clean() {
        let (base, h) = stub_relay(vec![
            chat_reply(&ditto_page("1", "Evaluate each expression.", None)),
            chat_reply(&ditto_page("2", "Evaluate each expression.", Some(1))),
            chat_reply(&ditto_page("1", "Find the volume of each figure.", None)),
        ]);
        let cfg = AiCfg { provider: "custom".into(), base, ..AiCfg::default() };
        let a = block_on(convert_document_async(&[vec![1], vec![2]], "", &cfg, "doc-a", &|_, _| {}));
        let b = block_on(convert_document_async(&[vec![3]], "", &cfg, "doc-b", &|_, _| {}));
        let sent = h.join().unwrap();
        assert!(!sent[0].1.contains("Earlier pages of THIS document"), "the first page of a document is read on its own");
        assert!(sent[1].1.contains("Earlier pages of THIS document") && sent[1].1.contains("printed on page 1") && sent[1].1.contains("Evaluate each expression."));
        assert!(!sent[2].1.contains("Earlier pages of THIS document") && !sent[2].1.contains("Evaluate each expression."), "nothing crosses into another document");
        let second = a[1].as_ref().unwrap();
        assert_eq!(second.doc.questions[0].stem, "Evaluate each expression.\n\n$(2)/(5)$");
        let d = second.items[0].directions.as_ref().unwrap();
        assert_eq!((d.origin.as_str(), d.from_page, d.document.as_deref()), ("inherited_from_document_context", Some(1), Some("doc-a")));
        assert!(second.context.as_ref().is_some_and(|c| c.document == "doc-a"));
        assert!(b[0].as_ref().unwrap().context.as_ref().is_some_and(|c| c.is_empty()));
    }

    #[test]
    fn a_title_that_copies_the_question_text_is_a_leaked_title_but_a_real_one_is_not() {
        let spec = |title: &str, mode: &str| crate::model::FigureSpec { id: "coordinate-grid".into(), params: [("title".to_string(), json!(title)), ("title_mode".to_string(), json!(mode)), ("xtitle".to_string(), json!("Time (s)"))].into() };
        let stem = "$y > 4x - 3$\n$y \u{2265} \u{2212}2x + 3$";
        assert!(copied_question_text(&spec("y \u{2265} \u{2212}2x + 3", "Text"), stem).is_some());
        assert!(copied_question_text(&spec("y>4x-3", "Text"), stem).is_some(), "spacing and the minus sign do not hide a copy");
        assert!(copied_question_text(&spec("y \u{2265} \u{2212}2x + 3", "None"), stem).is_none(), "a title that is switched off is not drawn");
        assert!(copied_question_text(&spec("Projectile height", "Text"), stem).is_none(), "an unrelated printed title is kept");
        assert!(copied_question_text(&spec("", "Text"), stem).is_none());
        let table = "Twenty students reported their siblings.\nNumber of Siblings\nValue | Frequency\n1 | ___\nNumber of Siblings";
        let only_title = "Number of Siblings\nValue | Frequency\n1 | ___";
        assert!(copied_question_text(&spec("Number of Siblings", "Text"), only_title).is_none(), "a data table's printed title appears above its pipe table and in its figure");
        assert!(copied_question_text(&spec("Number of Siblings", "Text"), table).is_some(), "the same words as an ordinary stem line still count as copied");
        let two_way = "The two-way table shows whether 100 students have a job.\nPart-time Jobs\nHas a job\nClass | Yes | No\nJuniors | 36 | 24";
        assert!(copied_question_text(&spec("Part-time Jobs", "Text"), two_way).is_none(), "a title above a spanning header is table text");
        assert!(copied_question_text(&spec("The two-way table shows whether 100 students have a job.", "Text"), two_way).is_some(), "a sentence above a table is question text");
    }

    #[test]
    fn label_check_flag_states_one_caption_rule_on_every_side_and_off_keeps_todays_request() {
        let stem = "Water moves between these stages.\n(c) Fill in each blank stage.";
        let caption = "(c) Fill in each blank stage.";
        // Off: exactly today's request.
        let today = figure_request_for_item_with(stem, "", Some("3"), false);
        assert!(!today.contains(crate::figure_agent::CAPTION_RULE));
        assert!(today.starts_with(&figure_request(stem, "")) && today.contains("do not print that item marker"));
        // On: the maker is told to leave such a caption out ...
        let on = figure_request_for_item_with(stem, "", Some("3"), true);
        assert!(on.contains(crate::figure_agent::CAPTION_RULE));
        assert_eq!(on.replacen(&format!("\n{}", crate::figure_agent::CAPTION_RULE), "", 1), today);
        // ... the code text check does not require it, while a real printed title still is ...
        let facts = json!({"structure": "A water cycle diagram.", "labels": [caption, "Ocean"]});
        let ctx = crate::figure_agent::CheapContext::new(Some(&facts), &question_lines(stem), false, true);
        assert_eq!(ctx.labels, Some(vec!["Ocean".to_string()]));
        // ... and a figure title that repeats it is still rejected as copied question text.
        let titled = crate::model::FigureSpec { id: "flowchart".into(), params: [("title".to_string(), json!(caption))].into() };
        assert!(copied_question_text(&titled, stem).is_some());
    }

    #[test]
    fn external_item_number_is_rejected_even_after_a_positive_model_review() {
        let fixture: Value = serde_json::from_str(include_str!("../tests/worksheet_banks/fixtures/figure_item_marker.json")).unwrap();
        let spec: crate::model::FigureSpec = serde_json::from_value(fixture["spec"].clone()).unwrap();
        let label = fixture["source_printed_label"].as_str();
        let mut run = crate::figure_agent::AgentRun { spec:Some(spec), png:Some(vec![1]),
            review:Some(crate::figure_agent::Verdict {matches:true,problems:Vec::new()}),..Default::default() };
        let mut executions = Vec::new();
        let rejection = record_figure_execution(&mut run,"Find the volume.",label,&mut executions).unwrap();
        assert!(rejection.contains("5)"));
        assert_eq!(executions[0].rejection_reason.as_deref(),Some(rejection.as_str()));
        let failure = figure_failure::from_run(&run,&executions,Some(&rejection));
        assert!(failure.warning("5").contains("external worksheet item number"));
        assert!(figure_request_for_item("Find the volume.",&rejection,label).contains("do not print that item marker"));
    }

    #[test]
    fn item_guard_preserves_dimensions_variables_hidden_titles_and_internal_ids() {
        let diagram=json!({"nodes":{"5)":[20,20],"B":[80,20]},"segments":[{"from":"5)","to":"B","label":"5"}],"labels":[{"at":[40,40],"text":"5 cm"},{"at":[40,60],"text":"(5)"},{"at":[40,80],"text":"x + 5"}]});
        let spec=crate::model::FigureSpec {id:"geometry-diagram".into(),params:[("diagram".into(),json!(diagram.to_string())),("title".into(),json!("5)")),("title_mode".into(),json!("None"))].into()};
        assert!(copied_source_item_marker(&spec,Some("5")).is_none());
        assert!(copied_source_item_marker(&spec,None).is_none(),"an unknown source label is never guessed from a bank offset");
        assert!(copied_source_item_marker(&spec,Some("Puzzle #5")).is_none());
    }

    #[test]
    fn title_retry_keeps_the_discarded_execution_when_the_next_run_fails_before_making() {
        struct Maker(Vec<String>);
        impl crate::figure_agent::Chat for Maker {
            fn chat(&mut self,_:&[Turn])->Result<String,String>{Ok(self.0.remove(0))}
        }
        let stem="Read the printed figure.";
        let params=json!({"title_mode":"Text","title":stem});
        let mut maker=Maker(vec![
            json!({"tool":"get_figure","args":{"id":"coordinate-grid"}}).to_string(),
            json!({"tool":"render_figure","args":{"id":"coordinate-grid","params":params}}).to_string(),
            json!({"final":{"id":"coordinate-grid","params":params,"note":"Copied a figure."}}).to_string(),
        ]);
        let mut run=crate::figure_agent::run_with_retries(&figure_request(stem,""),Some(b"source"),&mut maker,None,3);
        assert!(run.spec.is_some());
        let mut executions=Vec::new();
        let rejection=record_figure_execution(&mut run,stem,None,&mut executions).expect("copied title rejected");
        let first_turns=executions[0].attempts[0].turns.len();
        let mut failed=crate::figure_agent::AgentRun{error:Some("service start failed before source observation".into()),..Default::default()};
        assert!(record_figure_execution(&mut failed,stem,None,&mut executions).is_none());
        assert_eq!(executions.len(),2);
        assert_eq!(executions[0].rejection_reason.as_deref(),Some(rejection.as_str()));
        assert_eq!((executions[0].selected_attempt,first_turns),(1,3));
        assert!(executions[0].attempts[0].spec.is_some());
        assert_eq!(executions[1].selected_attempt,0);
        assert!(executions[1].attempts.is_empty());
        assert_eq!(executions[1].error,failed.error);
        if let Ok(dir)=std::env::var("VERSHION_TRACE_FIXTURES_OUT") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(std::path::Path::new(&dir).join("title-retry-startup-failure.json"),serde_json::to_vec_pretty(&executions).unwrap()).unwrap();
        }
    }

    #[test]
    fn the_figure_request_marks_the_question_text_as_context_and_forbids_added_answers() {
        let r = figure_request("$y > 4x - 3$", "");
        assert!(r.contains("NOT part of the picture") && r.contains("keep blank graph axes blank") && r.contains("solution shading"));
        assert!(figure_request(crate::ditto::UNRESOLVED_TASK, "").contains("not visible on the page"));
        assert!(figure_request("x", "its title copies the stem").contains("previous figure was rejected: its title copies the stem"));
    }

    #[test]
    fn import_figures_need_render_execution_and_a_positive_review() {
        let mut run = crate::figure_agent::AgentRun::default();
        run.spec = Some(crate::model::FigureSpec { id: "coordinate-grid".into(), params: Default::default() });
        run.png = Some(vec![1]);
        assert!(!figure_import_verified(&run));
        run.review = Some(crate::figure_agent::Verdict { matches: true, problems: Vec::new() });
        assert!(!figure_import_verified(&run));
        run.steps.push(crate::figure_agent::StepLog { tool: "render_figure".into(), summary: "rendered".into() });
        assert!(figure_import_verified(&run));
        run.review.as_mut().unwrap().matches = false;
        assert!(!figure_import_verified(&run));
        run.review.as_mut().unwrap().matches = true;
        run.error = Some("renderer failed".into());
        assert!(!figure_import_verified(&run));
    }

    #[test]
    fn cfg_maps_the_three_providers() {
        let c = AiCfg::from(&settings("ollama", "", ""));
        assert_eq!(c.provider, "ollama");
        assert_eq!(c.base, OLLAMA_DEFAULT_BASE);
        assert_eq!(c.model, OLLAMA_DEFAULT_MODEL);

        let c = AiCfg::from(&settings("openrouter", "vendor/my-model", ""));
        assert_eq!(c.provider, "openrouter");
        assert_eq!(c.base, OPENROUTER_BASE);
        assert_eq!(c.model, "vendor/my-model");

        let c = AiCfg::from(&settings("custom", "", "https://api.example.com/v1/"));
        assert_eq!(c.provider, "custom");
        assert_eq!(c.base, "https://api.example.com/v1");
        assert_eq!(c.model, CUSTOM_DEFAULT_MODEL);

        // Empty or unknown provider settings fall back to local Ollama.
        let c = AiCfg::from(&Settings::default());
        assert_eq!(c.provider, "ollama");
        assert_eq!(c.model, OLLAMA_DEFAULT_MODEL);
    }

    #[test]
    fn key_help_names_the_env_var() {
        assert!(AiCfg::from(&settings("openrouter", "", "")).key_source_help().contains(OPENROUTER_KEY_ENV));
        assert!(AiCfg::from(&settings("custom", "", "")).key_source_help().contains(CUSTOM_KEY_ENV));
        assert!(AiCfg::from(&settings("ollama", "", "")).key_source_help().contains("no API key"));
    }

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn poll_reports_a_job_that_ended_without_a_result() {
        let (tx, rx) = channel::<(AiCfg,Result<Converted, String>)>();
        drop(tx);
        let mut ai = Ai { job: Some(rx), ..Ai::default() };
        assert!(matches!(ai.poll(), Some(Err(_))), "a dropped sender is an error, not silence");
        assert!(ai.poll().is_none(), "the ended job must not stick");
    }

    #[test]
    fn failed_or_cancelled_pdf_pages_leave_the_last_successful_context_for_retry() {
        let mut ai = Ai::default();
        let key = String::from("unique-staging-id");
        let reply = serde_json::json!({
            "format": crate::ditto::FORMAT, "bank": {"questions": []},
            "exams": [{"sections":[{"instructions":"Show your work."}], "positions":[]}],
            "report":{"unconverted":[]}
        }).to_string();
        let page = |raw_reply: String| Converted {
            doc: crate::ditto::import_text(&raw_reply, None, 1, "test").unwrap().doc,
            warnings: vec![], cropped: 0, redrawn: 0, raw_reply,
            figure_runs: vec![], items: vec![], context: Some(crate::ditto::DocContext::default()),
            source_box_review: None, direction_review: None,
        };
        ai.reading = Some((key.clone(), 1));
        ai.finish_for_test(AiCfg::default(), Ok(page(reply)));
        assert!(ai.poll().unwrap().unwrap().directions_only());
        let saved = ai.context.clone();
        assert_eq!(saved.as_ref().unwrap().2.directions[0].text, "Show your work.");
        let empty = serde_json::json!({"format":crate::ditto::FORMAT, "bank":{"questions":[]}}).to_string();
        ai.reading = Some((key.clone(), 2));
        ai.finish_for_test(AiCfg::default(), Ok(page(empty)));
        assert!(!ai.poll().unwrap().unwrap().directions_only());
        assert_eq!(ai.context, saved);
        ai.reading = Some((key, 2));
        ai.cancel();
        assert!(ai.reading.is_none());
        assert_eq!(ai.context, saved);
        // A different import can complete between failure and retry.
        let previous = ai.context_after("unique-staging-id", 1).cloned();
        ai.resume_page(Some(("other".into(), 2)), previous.clone());
        assert!(ai.context.is_none());
        ai.end_batch();
        assert_eq!(ai.resume_page(Some(("unique-staging-id".into(), 2)), previous), 2);
        assert_eq!(ai.context, saved);
        ai.end_batch();
        assert!(ai.context.is_none());
    }

    #[test]
    fn poll_silently_waits_for_a_running_job() {
        let (tx, rx) = channel::<(AiCfg,Result<Converted, String>)>();
        let mut ai = Ai { job: Some(rx), ..Ai::default() };
        assert!(ai.poll().is_none());
        assert!(ai.job.is_some());
        let doc = crate::formats::detect_and_parse(b"MC\nQ?\n*a. 1\nb. 2\n", "x").unwrap();
        tx.send((AiCfg::default(),Ok(Converted { doc, warnings: Vec::new(), cropped: 0, redrawn: 0, raw_reply: String::new(), figure_runs: Vec::new(), items: Vec::new(), context: None, source_box_review:None, direction_review:None }))).unwrap();
        let _ = tx; // keep the channel alive until the reply is read
        assert_eq!(ai.poll().unwrap().unwrap().doc.questions.len(), 1);
        assert!(ai.poll().is_none(), "the job is consumed once read");
    }

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("vershion-keytest-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_pasted_key_keeps_only_the_key() {
        for raw in ["  Key: sk-or-v1-abc123  ", "OPENROUTER_API_KEY=sk-or-v1-abc123", "\"sk-or-v1-abc123\"\n",
                    "Your key is `sk-or-v1-abc123`.", "Bearer sk-or-v1-abc123", "sk-or-v1-abc123"] {
            assert_eq!(clean_key(raw), "sk-or-v1-abc123", "{raw:?}");
        }
        // Base64-style keys keep their padding; a colon inside a key that has no label stays.
        assert_eq!(clean_key("abcDEF123=="), "abcDEF123==");
        assert_eq!(key_shape_problem("openrouter", "Key: sk-or-v1-abc"), None);
        assert!(key_shape_problem("openrouter", "sk-ant-abc").unwrap().contains("sk-or-"));
        assert_eq!(key_shape_problem("cloud", "anything"), None);
    }

    #[test]
    fn a_key_from_another_site_is_named_in_the_ollama_cloud_box_and_an_ollama_key_is_not() {
        // The council's C06: an OpenRouter key, with a label and spaces, pasted into the Ollama Cloud box.
        let msg = key_shape_problem("cloud", "  Key: sk-or-v1-0000demo00000000").unwrap();
        assert!(msg.contains("OpenRouter key") && msg.contains("choose OpenRouter instead"), "{msg}");
        let msg = key_shape_problem("cloud", "sk-ant-api03-abcdefgh").unwrap();
        assert!(msg.contains("Anthropic key") && !msg.contains("instead"), "no switch offered to an AI verSHion doesn't list: {msg}");
        assert!(key_shape_problem("cloud", "sk-proj-abcdefgh").unwrap().contains("OpenAI key"));
        // Ollama keys have no fixed start: anything else passes untouched.
        for ok in ["0123456789abcdef0123456789abcdef.ABCdef0123456789", "ollama_abc123xyz", "abcDEF123=="] {
            assert_eq!(key_shape_problem("cloud", ok), None, "{ok}");
        }
        // Another site's key in the OpenRouter box names that site.
        assert!(key_shape_problem("openrouter", "sk-ant-abc").unwrap().contains("Anthropic key, not an OpenRouter key"));
        assert!(key_shape_problem("openrouter", "abcdefgh").unwrap().contains("doesn't look like an OpenRouter key"));
        assert_eq!(key_shape_problem("openai", "sk-proj-abc"), None);
        assert!(key_shape_problem("openai", "sk-or-v1-abc").unwrap().contains("OpenRouter key, not an OpenAI key"));
    }

    #[test]
    fn an_ollama_cloud_key_is_tried_with_a_one_token_chat_not_the_public_model_list() {
        // Ollama Cloud's model list answers any key, so testing against it said "accepted" for every key.
        let cfg = AiCfg { provider: "cloud".into(), base: OLLAMA_CLOUD_BASE.into(), model: "gpt-oss:20b".into(), ..AiCfg::default() };
        let (url, body) = probe(&cfg, OLLAMA_CLOUD_BASE);
        assert_eq!(url, format!("{OLLAMA_CLOUD_BASE}/chat/completions"));
        let body = body.expect("a POST with a body");
        assert_eq!(body["max_tokens"], 1);
        assert_eq!(body["model"], "gpt-oss:20b");
        assert_eq!(body["stream"], false);
        // The others are unchanged: OpenRouter's /key route, everyone else's model list, all GETs.
        let or = AiCfg { provider: "openrouter".into(), base: "https://openrouter.ai/api/v1".into(), model: "m".into(), ..AiCfg::default() };
        assert_eq!(probe(&or, "https://openrouter.ai/api/v1"), ("https://openrouter.ai/api/v1/key".to_string(), None));
        let custom = AiCfg { provider: "custom".into(), base: "http://x/v1".into(), model: "m".into(), ..AiCfg::default() };
        assert_eq!(probe(&custom, "http://x/v1"), ("http://x/v1/models".to_string(), None));
    }

    #[test]
    fn a_key_test_status_becomes_the_right_outcome() {
        assert_eq!(probe_result(200, Some("m")), Ok(()));
        // "Key rejected" is what takes a bad key back off (momui's key check matches on it).
        for status in [401, 403] {
            assert!(probe_result(status, Some("m")).unwrap_err().starts_with("Key rejected"));
            assert!(probe_result(status, None).unwrap_err().starts_with("Key rejected"));
        }
        // Not the key's fault: the key stays, and the reason is shown.
        assert_eq!(probe_result(404, Some("gpt-oss:20b")), Err("the server has no model called gpt-oss:20b".into()));
        assert!(probe_result(404, None).unwrap_err().contains("/models"));
        assert!(probe_result(429, Some("m")).unwrap_err().contains("usage limit"));
        assert_eq!(probe_result(500, None), Err("The server answered 500.".into()));
    }

    #[test]
    fn key_store_roundtrip_remove_and_perms() {
        let d = tmpdir("rt");
        assert!(load_keys_in(&d).get("cloud").is_none());
        set_key_in(&d, "cloud", Some("  sk-dummy-1 ")).unwrap();
        set_key_in(&d, "openrouter", Some("sk-dummy-2")).unwrap();
        let k = load_keys_in(&d);
        assert_eq!(k.get("cloud"), Some("sk-dummy-1"));
        assert_eq!(k.get("openrouter"), Some("sk-dummy-2"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let m = std::fs::metadata(d.join(KEYS_FILE)).unwrap().permissions().mode();
            assert_eq!(m & 0o777, 0o600);
        }
        assert!(!d.join("ai-keys.json.tmp").exists());
        set_key_in(&d, "cloud", None).unwrap();
        assert!(load_keys_in(&d).get("cloud").is_none());
        assert_eq!(load_keys_in(&d).get("openrouter"), Some("sk-dummy-2"));
        assert!(!format!("{:?}", load_keys_in(&d)).contains("sk-dummy"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn key_resolution_order_saved_env_file() {
        let home = tmpdir("home");
        std::fs::create_dir_all(home.join(".config/ollama-cloud")).unwrap();
        std::fs::write(home.join(CLOUD_KEY_FILE), r#"{"apiKey":"from-file"}"#).unwrap();
        let cfg = AiCfg::from(&settings("cloud", "", ""));
        let env_set = |v: &str| (v == CLOUD_KEY_ENV).then(|| "from-env".to_string());
        let env_none = |_: &str| None;
        let mut saved = Keys::default();
        // file only
        let r = resolve_key(&cfg, &saved, &env_none, Some(&home)).unwrap();
        assert_eq!((r.0.as_str(), r.1), ("from-file", KeySource::CredentialsFile));
        // env beats file
        let r = resolve_key(&cfg, &saved, &env_set, Some(&home)).unwrap();
        assert_eq!((r.0.as_str(), r.1), ("from-env", KeySource::Env(CLOUD_KEY_ENV)));
        // saved beats env
        saved.0.insert("cloud".into(), "from-app".into());
        let r = resolve_key(&cfg, &saved, &env_set, Some(&home)).unwrap();
        assert_eq!((r.0.as_str(), r.1), ("from-app", KeySource::Saved));
        // openrouter ignores the credentials file; local ollama never has a key
        let or = AiCfg::from(&settings("openrouter", "", ""));
        assert!(resolve_key(&or, &Keys::default(), &env_none, Some(&home)).is_none());
        let local = AiCfg::from(&settings("ollama", "", ""));
        assert!(resolve_key(&local, &saved, &env_set, Some(&home)).is_none());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn parses_model_lists() {
        let openai = json!({"data":[{"id":"b"},{"id":"a"},{"id":"a"}]});
        assert_eq!(parse_models("cloud", &openai), vec!["a".to_string(), "b".to_string()]);
        let ollama = json!({"models":[{"name":"z"},{"name":"y"}]});
        assert_eq!(parse_models("ollama", &ollama), vec!["y".to_string(), "z".to_string()]);
        assert!(parse_models("openrouter", &json!({})).is_empty());
    }

    #[test]
    fn why_not_names_the_reason_in_a_few_words() {
        let e = |s: u16, m: &str| format!("https://ollama.com/v1/chat/completions answered {s}: {m}");
        assert_eq!(why_not(&e(402, "This model is not in the Free plan. Pro is $20/month")), "not on your plan");
        assert_eq!(why_not(&e(403, "This model is currently being rolled out and is not yet available to you.")), "not available yet");
        assert_eq!(why_not(&e(403, "forbidden")), "not available to you");
        assert_eq!(why_not(&e(400, "this model does not support image input (ref: x)")), "text only");
        assert_eq!(why_not(&e(400, "clef:27b is a decision model and only supports /v1/systemone")), "not a chat model");
        assert_eq!(why_not(&e(401, "bad key")), "key refused");
        assert_eq!(why_not(&e(429, "slow down")), "busy, try again");
        assert_eq!(why_not("Can't reach https://x/v1/chat/completions: timed out"), "no answer");
        assert_eq!(why_not(&e(500, "oops")), "error 500");
    }

    #[test]
    fn find_models_keeps_only_the_models_that_answered() {
        let refused = |s: u16, m: &str| Err(format!("u answered {s}: {m}"));
        let c = assemble_checked(
            5,
            vec![
                ("gemma4:31b".into(), Ok(())),
                ("kimi-k3".into(), refused(402, "not in the Free plan")),
                ("beam".into(), refused(400, "does not support image input")),
                ("minimax-m3.1-flash".into(), Ok(())),
                ("clef:27b".into(), refused(400, "decision model")),
            ],
        );
        assert_eq!(c.ok, ["gemma4:31b", "minimax-m3.1-flash"]);
        assert_eq!(c.left_out[0], ("kimi-k3".to_string(), "not on your plan".to_string()));
        assert_eq!(c.left_out.len(), 3);
        let note = checked_note(&c);
        assert!(note.starts_with("2 of 5 models can read images with your account. Only those are listed."), "{note}");
        assert!(note.contains("kimi-k3 (not on your plan)") && note.contains("beam (text only)"), "{note}");
    }

    #[test]
    fn the_note_says_when_everything_answered_and_caps_the_left_out_list() {
        let all = Checked { ok: vec!["a".into(), "b".into()], left_out: vec![], total: 2 };
        assert_eq!(checked_note(&all), "2 of 2 models can read images with your account. All are listed.");
        let many = Checked {
            ok: vec!["a".into()],
            left_out: (0..7).map(|i| (format!("m{i}"), "not on your plan".to_string())).collect(),
            total: 8,
        };
        let note = checked_note(&many);
        assert!(note.contains("m3 (not on your plan)") && !note.contains("m4 (") && note.ends_with("and 3 more."), "{note}");
    }

    #[test]
    fn nothing_answering_is_an_error_that_names_a_refused_key() {
        let refused = vec![("a".to_string(), "key refused".to_string())];
        assert!(nothing_answered(3, &refused).contains("refused the key"));
        assert!(nothing_answered(3, &[("a".to_string(), "no answer".to_string())]).contains("connection"));
    }

    #[test]
    fn openrouter_modalities_and_local_capabilities_decide_vision_without_pinging() {
        let v = json!({"data": [
            {"id": "a/vision", "architecture": {"input_modalities": ["text", "image"]}},
            {"id": "b/text", "architecture": {"input_modalities": ["text"]}},
            {"id": "c/unknown"},
        ]});
        let infos = parse_model_info("openrouter", &v);
        assert_eq!(infos.iter().map(|m| m.vision).collect::<Vec<_>>(), [Some(true), Some(false), None]);
        // Only OpenRouter's listing carries modalities; other servers' flags stay unknown.
        assert!(parse_model_info("cloud", &v).iter().all(|m| m.vision.is_none()));
        let c = checked_from_flags(3, infos.into_iter().map(|m| (m.id, m.vision)).collect());
        assert_eq!(c.ok, ["a/vision", "c/unknown"]);
        assert_eq!(c.left_out, [("b/text".to_string(), "text only".to_string())]);
        assert_eq!(show_vision(&json!({"capabilities": ["completion", "vision"]})), Some(true));
        assert_eq!(show_vision(&json!({"capabilities": ["completion"]})), Some(false));
        assert_eq!(show_vision(&json!({"details": {}})), None);
    }


    #[test]
    fn think_setting_reaches_the_request() {
        let turns = [Turn::new("user", "hi")];
        let mut cfg = AiCfg { provider: "ollama".into(), base: "http://x".into(), model: "m".into(), ..AiCfg::default() };
        let request = |cfg: &AiCfg| engine::free_request(cfg, &turns, 0.2, None);
        assert!(request(&cfg).get("think").is_none());
        cfg.think = Some("off".into());
        assert_eq!(request(&cfg)["think"], json!(false));
        cfg.think = Some("low".into());
        assert_eq!(request(&cfg)["think"], json!("low"));
        cfg.provider = "custom".into();
        assert_eq!(request(&cfg)["reasoning_effort"], json!("low"));
        cfg.think = Some("off".into());
        assert_eq!(request(&cfg)["reasoning_effort"], json!("none"));
    }

    #[test]
    fn tool_turns_and_calls_in_both_wire_shapes() {
        let call = ToolCall { id: "c1".into(), name: "lookup".into(), args: json!({"kind": "macro", "query": "rand"}) };
        let turns = [Turn::new("user", "q"), Turn::calling("", vec![call.clone()]), Turn::tool_result(&call, "doc")];
        let tools = json!([{"type": "function", "function": {"name": "lookup"}}]);
        let mut cfg = AiCfg { provider: "ollama".into(), base: "http://x".into(), model: "m".into(), ..AiCfg::default() };
        let req = engine::free_request(&cfg, &turns, 0.2, Some(&tools));
        assert_eq!(req["tools"], tools);
        assert_eq!(req["messages"][1]["tool_calls"][0]["function"]["arguments"]["query"], "rand");
        assert_eq!((req["messages"][2]["role"].as_str(), req["messages"][2]["tool_name"].as_str()), (Some("tool"), Some("lookup")));
        let r = engine::free_reply(true, &json!({"message": {"content": "", "tool_calls": [{"function": {"name": "lookup", "arguments": {"kind": "check", "query": "x"}}}]}})).unwrap();
        assert_eq!((r.calls[0].id.as_str(), r.calls[0].args["kind"].as_str()), ("call_0", Some("check")));
        cfg.provider = "custom".into();
        let req = engine::free_request(&cfg, &turns, 0.2, Some(&tools));
        assert_eq!(req["messages"][1]["tool_calls"][0]["function"]["arguments"], json!(call.args.to_string()));
        assert!(req["messages"][1]["content"].is_null());
        assert_eq!(req["messages"][2]["tool_call_id"], "c1");
        let r = engine::free_reply(false, &json!({"choices": [{"message": {"content": null, "tool_calls": [{"id": "z", "function": {"name": "lookup", "arguments": "{\"kind\":\"topic\",\"query\":\"syntax\"}"}}]}}]})).unwrap();
        assert_eq!((r.calls[0].id.as_str(), r.calls[0].args["query"].as_str()), ("z", Some("syntax")));
        assert!(engine::free_reply(false, &json!({"choices": [{"message": {"content": null}}]})).is_err());
    }
    #[test]
    fn the_ping_is_one_tiny_picture_and_a_short_reply() {
        let cloud = AiCfg { provider: "cloud".into(), base: "https://ollama.com/v1/".into(), model: "x".into(), ..AiCfg::default() };
        let (url, body) = probe_request(&cloud, "gemma4:31b");
        assert_eq!(url, "https://ollama.com/v1/chat/completions");
        assert_eq!(body["model"], "gemma4:31b");
        assert_eq!(body["max_tokens"], 8);
        assert!(body.pointer("/messages/0/content/1/image_url/url").and_then(Value::as_str).is_some_and(|u| u.starts_with("data:image/png;base64,")));
        let local = AiCfg { provider: "ollama".into(), base: "http://127.0.0.1:11434".into(), model: "x".into(), ..AiCfg::default() };
        let (url, body) = probe_request(&local, "m");
        assert_eq!(url, "http://127.0.0.1:11434/api/chat");
        assert_eq!(body["options"]["num_predict"], 8);
        assert_eq!(body.pointer("/messages/0/images").and_then(Value::as_array).map(Vec::len), Some(1));
        assert!(probe_png().starts_with(b"\x89PNG"));
    }

    #[test]
    fn a_panicking_redraw_fails_only_its_figure() {
        let done = super::redraw_guarded(|| panic!("index out of bounds: the len is 3 but the index is 3"));
        let err = done.run.error.expect("a crash is a failed redraw");
        assert!(err.contains("crashed") && err.contains("index out of bounds"), "{err}");
        assert!(done.run.spec.is_none() && done.run.png.is_none() && !done.timed_out);
        let ok = super::redraw_guarded(|| super::FigureDone { run: Default::default(), executions: Vec::new(), leak: None, timed_out: false });
        assert!(ok.run.error.is_none());
    }
}

/// AI command-line tools on the teacher's own computer, used as the AI: Claude Code (`claude -p`)
/// and Codex (`codex exec`). A teacher with a Claude or ChatGPT subscription needs no API key, and
/// nothing runs on our servers. Each call is non-interactive, with no saved session, in a private
/// scratch folder containing only request attachments and the CLI's reply file.
#[cfg(not(target_arch = "wasm32"))]
pub mod cli {
    use super::{AiCfg, Turn};
    use std::io::Write as _;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// The longest one answer may take (a long question file from a big model).
    const TIMEOUT: Duration = Duration::from_secs(300);

    pub fn is_cli(cfg: &AiCfg) -> bool {
        matches!(cfg.provider.as_str(), "claude-cli" | "codex-cli")
    }

    /// `name` on PATH (with Windows' .cmd/.exe), if installed.
    pub fn find(name: &str) -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        let exts: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat", ""] } else { &[""] };
        std::env::split_paths(&path)
            .flat_map(|d| exts.iter().map(move |e| d.join(format!("{name}{e}"))))
            .find(|p| p.is_file())
            .or_else(|| {
                // Claude Code's own installer puts it in ~/.local/bin, which a desktop app's PATH may lack.
                let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
                let p = PathBuf::from(home).join(".local").join("bin").join(if cfg!(windows) { format!("{name}.exe") } else { name.to_string() });
                p.is_file().then_some(p)
            })
    }

    /// Which AI tools this computer has, as provider names ("claude-cli", "codex-cli").
    pub fn installed() -> Vec<&'static str> {
        [("claude", "claude-cli"), ("codex", "codex-cli")].into_iter().filter(|(bin, _)| find(bin).is_some()).map(|(_, p)| p).collect()
    }

    /// The conversation as one prompt: a CLI run takes a single message.
    pub fn transcript(turns: &[Turn]) -> (String, String) {
        let system = turns.iter().filter(|t| t.role == "system").map(|t| t.text.as_str()).collect::<Vec<_>>().join("\n\n");
        let rest: Vec<&Turn> = turns.iter().filter(|t| t.role != "system").collect();
        if rest.len() == 1 {
            return (system, rest[0].text.clone());
        }
        let mut p = String::from("This is a conversation so far. Reply to the last message, as the assistant.\n");
        for t in rest {
            let who = match t.role { "assistant" => "YOUR EARLIER REPLY", "tool" => "LOOKUP RESULT", _ => "MESSAGE" };
            p.push_str(&format!("\n===== {who} =====\n{}\n", t.text));
        }
        (system, p)
    }

    pub fn chat(cfg: &AiCfg, turns: &[Turn]) -> Result<String, String> {
        let images = turns.iter().flat_map(|t| &t.images);
        if cfg.provider == "claude-cli" && images.clone().next().is_some() {
            return Err("For PDFs or photos, choose Codex or a vision-capable AI in Your AI.".into());
        }
        let (system, prompt) = transcript(turns);
        let dir = tempfile::Builder::new().prefix("dad-ai-").tempdir()
            .map_err(|e| format!("Could not create a temporary AI workspace: {e}"))?;
        match cfg.provider.as_str() {
            "claude-cli" => {
                let bin = find("claude").ok_or("Claude Code isn't installed on this computer.")?;
                let mut cmd = Command::new(bin);
                cmd.args(["-p", "--output-format", "json", "--tools", "", "--no-session-persistence", "--strict-mcp-config", "--disable-slash-commands"]);
                if !system.is_empty() { cmd.args(["--system-prompt", &system]); }
                if !cfg.model.trim().is_empty() { cmd.args(["--model", cfg.model.trim()]); }
                let out = run(cmd, dir.path(), &prompt)?;
                let v: serde_json::Value = serde_json::from_str(out.trim())
                    .map_err(|_| format!("Claude Code gave an unexpected answer: {}", out.chars().take(200).collect::<String>()))?;
                if v["is_error"] == true {
                    return Err(format!("Claude Code: {}", v["result"].as_str().unwrap_or("it failed")));
                }
                v["result"].as_str().map(str::to_string).ok_or_else(|| "Claude Code gave no answer.".into())
            }
            _ => {
                let bin = find("codex").ok_or("Codex isn't installed on this computer.")?;
                let last = dir.path().join("reply.txt");
                let mut cmd = Command::new(bin);
                cmd.args(["exec", "--skip-git-repo-check", "--ephemeral", "-s", "read-only", "--color", "never", "-o"]).arg(&last);
                if !cfg.model.trim().is_empty() { cmd.args(["-m", cfg.model.trim()]); }
                for (index, image) in images.enumerate() {
                    let name = format!("worksheet-{}.png", index + 1);
                    std::fs::write(dir.path().join(&name), image)
                        .map_err(|e| format!("Could not attach the worksheet image: {e}"))?;
                    cmd.args(["--image", &name]);
                }
                cmd.args(["--", "-"]);
                let full = if system.is_empty() { prompt } else { format!("{system}\n\n{prompt}") };
                run(cmd, dir.path(), &full)?;
                std::fs::read_to_string(&last).map_err(|_| "Codex gave no answer.".to_string())
            }
        }
    }

    /// Runs the tool with `input` on stdin; its stdout, or a plain error.
    fn run(mut cmd: Command, dir: &std::path::Path, input: &str) -> Result<String, String> {
        cmd.current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Could not start the AI tool: {e}"))?;
        fn drain(mut stream: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = stream.read_to_end(&mut bytes);
                bytes
            })
        }
        let stdout = drain(child.stdout.take().expect("piped stdout"));
        let stderr = drain(child.stderr.take().expect("piped stderr"));
        if let Some(mut stdin) = child.stdin.take() {
            let input = input.to_string();
            std::thread::spawn(move || { let _ = stdin.write_all(input.as_bytes()); });
        }
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? { break status; }
            if start.elapsed() > TIMEOUT {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The AI on this computer took too long to answer.".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let stdout = String::from_utf8_lossy(&stdout.join().unwrap_or_default()).into_owned();
        let stderr = stderr.join().unwrap_or_default();
        if !status.success() && stdout.trim().is_empty() {
            let err = String::from_utf8_lossy(&stderr);
            let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it stopped with an error");
            // Checked first: Codex's usage-limit message comes with other stderr lines that mention
            // "auth", and it read as "isn't signed in".
            if err.to_ascii_lowercase().contains("usage limit") {
                return Err(format!("The AI tool has reached its usage limit. ({line})"));
            }
            if err.contains("login") || err.contains("auth") || err.contains("API key") {
                return Err(format!("The AI tool isn't signed in. Open a terminal and run it once to sign in. ({line})"));
            }
            return Err(format!("The AI tool failed: {line}"));
        }
        Ok(stdout)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn one_message_goes_as_is_and_a_conversation_is_laid_out() {
            let (s, p) = transcript(&[Turn::new("system", "S"), Turn::new("user", "Q")]);
            assert_eq!((s.as_str(), p.as_str()), ("S", "Q"));
            let (_, p) = transcript(&[Turn::new("system", "S"), Turn::new("user", "Q"), Turn::new("assistant", "A"), Turn::new("user", "fix it")]);
            assert!(p.contains("===== MESSAGE =====\nQ") && p.contains("===== YOUR EARLIER REPLY =====\nA") && p.trim_end().ends_with("fix it"), "{p}");
        }

        /// Needs Claude Code signed in: `cargo test --lib ai::cli -- --ignored`.
        #[test]
        #[ignore]
        fn claude_code_answers() {
            let cfg = AiCfg { provider: "claude-cli".into(), base: String::new(), model: "haiku".into(), ..AiCfg::default() };
            let r = chat(&cfg, &[Turn::new("system", "Reply with only a number."), Turn::new("user", "17*23?")]).unwrap();
            assert!(r.contains("391"), "{r}");
        }
    }
}
