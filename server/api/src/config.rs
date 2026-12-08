//! Configuration: environment variables only, the same names the Worker used for its vars and secrets.
//! Secrets are read here and nowhere else, never printed, and never put in argv.
use crate::ai::credits::{Plan, default_plans};
use crate::ai::policy::Limits;
use crate::ai::upstream::{CHEAPERINFERENCE_DEFAULT_MODEL, CHEAPERINFERENCE_URL, DEFAULT_MODEL, ServiceModels, Upstream};
use std::path::PathBuf;
use std::time::Duration;

pub struct Config {
    pub db: PathBuf,
    pub blobs: PathBuf,
    pub migrations: PathBuf,
    pub listen: String,
    pub relay_key: Option<String>,
    pub allowed_origins: Vec<String>,
    pub limits: Limits,
    pub job_ttl_ms: i64,
    pub upstream: Option<Upstream>,
    /// The model each priced service runs on (AI_MODEL_IMPORT, AI_MODEL_FIGURE, AI_MODEL_FIGURE_STRONG).
    pub models: ServiceModels,
    /// Set when no upstream is configured but the OTHER provider's key is present (a mismatched `AI_UPSTREAM`).
    pub upstream_note: Option<&'static str>,
    /// "1" turns buying credits on; the webhook works whenever its secret is set.
    pub billing_enabled: bool,
    pub stripe_key: Option<String>,
    pub stripe_webhook_secret: Option<String>,
    pub stripe_publishable_key: Option<String>,
    /// The paid monthly plans (BILLING_PLANS, else plan A $5/125 and plan B $12/350), each billed by the
    /// recurring Stripe Price STRIPE_PRICE_PLAN_<ID> (a plan without one cannot be subscribed to).
    pub plans: Vec<Plan>,
    /// Where Stripe Checkout and the customer portal send the teacher back (BILLING_RETURN_URL, else
    /// APP_URL + /account/credits.html).
    pub billing_return_url: Option<String>,
    /// `STRIPE_PORTAL_CONFIGURATION`: the customer-portal configuration (`bpc_...`) whose plan changes invoice at once.
    pub stripe_portal_configuration: Option<String>,
    /// 32+ characters. Without it nobody can sign in: the AI relay and billing see only the relay key and the native app.
    pub auth_secret: Option<String>,
    /// 32+ characters (POOL_HASH_KEY). Without it the pool is not mounted: it never hashes unkeyed.
    pub pool_hash_key: Option<String>,
    /// Cloudflare Web Analytics for the admin's growth report: a read-only Analytics token (secret), the account id
    /// and the Web Analytics site tag. Visit counts are shown only when all three are set.
    pub cf_analytics_token: Option<String>,
    pub cf_account_id: Option<String>,
    pub cf_site_tag: Option<String>,
}

/// A positive whole number, or None (so the default stands) when unset or not one.
fn pos_int(v: Option<String>) -> Option<i64> {
    v?.trim().parse::<i64>().ok().filter(|n| *n > 0)
}

/// A positive number (dollars may be fractional), or None when unset or not one.
fn pos_num(v: Option<String>) -> Option<f64> {
    v?.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
}

/// A whole number of zero or more, or None when unset or not one (a free tier may be switched off).
fn nonneg_int(v: Option<String>) -> Option<i64> {
    v?.trim().parse::<i64>().ok().filter(|n| *n >= 0)
}

fn nonempty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

impl Config {
    pub fn from_env() -> Config {
        Config::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Config {
        let or_default = |k: &str, d: &str| nonempty(get(k)).unwrap_or_else(|| d.to_string());
        let mut limits = Limits::default();
        if let Some(n) = pos_int(get("AI_CHAT_PER_HOUR")) {
            limits.chat_per_hour = n;
        }
        if let Some(n) = pos_int(get("AI_IMPORT_PER_DAY")) {
            limits.import_per_day = n;
        }
        if let Some(n) = pos_int(get("AI_MAX_PAGES")) {
            limits.max_pages = n;
        }
        if let Some(n) = pos_num(get("AI_DAILY_USD")) {
            limits.daily_usd = n;
        }
        if let Some(n) = pos_num(get("AI_FIGURE_STRONG_USD")) {
            limits.figure_strong_usd = n;
        }
        if let Some(n) = nonneg_int(get("AI_FREE_IMPORT_PAGES_MONTH")) {
            limits.free_import_pages_month = n;
        }
        if let Some(n) = nonneg_int(get("AI_FREE_REDRAWS_MONTH")) {
            limits.free_redraws_month = n;
        }
        // an import session's budget (calls and tokens per page, calls beyond the pages): see `policy::import_budget`
        if let Some(n) = nonneg_int(get("AI_IMPORT_CALLS_PER_PAGE")).filter(|n| *n > 0) {
            limits.import_calls_per_page = n;
        }
        if let Some(n) = nonneg_int(get("AI_IMPORT_CALLS_EXTRA")) {
            limits.import_calls_extra = n;
        }
        if let Some(n) = nonneg_int(get("AI_IMPORT_TOKENS_PER_PAGE")).filter(|n| *n > 0) {
            limits.import_tokens_per_page = n;
        }
        if let Some(n) = nonneg_int(get("AI_REFUNDS_PER_DAY")) {
            limits.refunds_per_day = n;
        }
        if let Some(n) = nonneg_int(get("AI_TRIAL_CREDITS")) {
            limits.trial_credits = n;
        }
        if let Some(n) = pos_int(get("AI_TRIAL_DAYS")) {
            limits.trial_days = n;
        }
        // The plans: BILLING_PLANS='[{"id":"a","usd":5,"credits":125}, ...]' replaces the defaults; each plan's
        // Stripe Price comes from its own entry ("price") or STRIPE_PRICE_PLAN_<ID>.
        let mut plans = get("BILLING_PLANS")
            .and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(&t).ok())
            .map(|list| {
                list.iter()
                    .filter_map(|p| {
                        let id = p.get("id")?.as_str()?.trim().to_string();
                        let (usd, credits) = (p.get("usd")?.as_i64()?, p.get("credits")?.as_i64()?);
                        (!id.is_empty() && usd > 0 && credits > 0).then(|| Plan { id, usd, credits, stripe_price: p.get("price").and_then(|v| v.as_str()).map(str::to_string) })
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|l| !l.is_empty())
            .unwrap_or_else(default_plans);
        for p in &mut plans {
            if let Some(price) = nonempty(get(&format!("STRIPE_PRICE_PLAN_{}", p.id.to_ascii_uppercase()))) {
                p.stripe_price = Some(price);
            }
        }
        // the balance offers only plans that can be bought: billing on, and a Stripe Price set
        let billing_on = get("BILLING_ENABLED").as_deref().map(str::trim) == Some("1");
        limits.plans = if billing_on { plans.iter().filter(|p| p.stripe_price.is_some()).cloned().collect() } else { Vec::new() };
        // CheaperInference is the default upstream (its own key, URL and model names). AI_UPSTREAM=openrouter picks OpenRouter instead.
        // How long one upstream call may take (default 60 s). A model that writes long answers slowly needs more.
        let timeout = Duration::from_secs(pos_int(get("AI_TIMEOUT_SECS")).map_or(60, |n| n as u64));
        let cheaper = get("AI_UPSTREAM").as_deref().map(|s| s.trim().to_ascii_lowercase()).as_deref() != Some("openrouter");
        let upstream = if cheaper {
            nonempty(get("CHEAPERINFERENCE_API_KEY")).map(|key| Upstream {
                name: "cheaperinference",
                key,
                // Any OpenAI-compatible chat-completions address can stand in (a local model for testing).
                url: nonempty(get("CHEAPERINFERENCE_URL")).unwrap_or_else(|| CHEAPERINFERENCE_URL.to_string()),
                plain: true,
                structured_outputs: get("AI_STRUCTURED_OUTPUTS").as_deref()==Some("1"),
                tools: get("AI_NATIVE_TOOLS").as_deref()==Some("1"),
                // Reasoning off by default (measured: same quality, far fewer tokens); CHEAPERINFERENCE_EXTRA overrides.
                extra: get("CHEAPERINFERENCE_EXTRA")
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .and_then(|v| v.as_object().cloned())
                    .or_else(|| serde_json::json!({"reasoning_effort": "none"}).as_object().cloned()),
                model: nonempty(get("CHEAPERINFERENCE_MODEL")).unwrap_or_else(|| CHEAPERINFERENCE_DEFAULT_MODEL.to_string()),
                fallback_model: nonempty(get("CHEAPERINFERENCE_FALLBACK_MODEL")),
                privacy: true,
                timeout,
            })
        } else {
            nonempty(get("OPENROUTER_API_KEY")).map(|key| Upstream {
                key,
                structured_outputs: get("AI_STRUCTURED_OUTPUTS").as_deref()==Some("1"),
                tools: get("AI_NATIVE_TOOLS").as_deref()==Some("1"),
                model: nonempty(get("OPENROUTER_MODEL")).unwrap_or_else(|| DEFAULT_MODEL.to_string()),
                fallback_model: nonempty(get("OPENROUTER_FALLBACK_MODEL")),
                // Providers that may keep prompts are only allowed when the deployment says so.
                privacy: get("OPENROUTER_PRIVACY").as_deref() != Some("0"),
                timeout,
                ..Upstream::openrouter("")
            })
        };
        // The easy mistake: only the other provider's key is set, so the relay would answer 503 with no clue why.
        let upstream_note = match (&upstream, cheaper) {
            (None, true) if nonempty(get("OPENROUTER_API_KEY")).is_some() => {
                Some("OPENROUTER_API_KEY is set but AI_UPSTREAM is not \"openrouter\": set AI_UPSTREAM=openrouter, or set CHEAPERINFERENCE_API_KEY")
            }
            (None, false) if nonempty(get("CHEAPERINFERENCE_API_KEY")).is_some() => {
                Some("CHEAPERINFERENCE_API_KEY is set but AI_UPSTREAM=openrouter: remove AI_UPSTREAM, or set OPENROUTER_API_KEY")
            }
            _ => None,
        };
        // Each priced service's model: the owner's defaults for this upstream, AI_MODEL_* to change
        // one, "default" for the upstream's own model.
        let mut models = ServiceModels::defaults(upstream.as_ref().map(|u| u.name).unwrap_or("cheaperinference"));
        for (key, slot) in [("AI_MODEL_IMPORT", &mut models.import), ("AI_MODEL_FIGURE", &mut models.figure), ("AI_MODEL_FIGURE_STRONG", &mut models.figure_strong)] {
            if let Some(v) = nonempty(get(key)) {
                *slot = if v.eq_ignore_ascii_case("default") { None } else { Some(v) };
            }
        }
        Config {
            db: or_default("VERSHION_DB", "./data/pool.db").into(),
            blobs: or_default("VERSHION_BLOBS", "./data/blobs").into(),
            migrations: or_default("VERSHION_MIGRATIONS", "./migrations").into(),
            listen: or_default("VERSHION_LISTEN", "127.0.0.1:8787"),
            relay_key: nonempty(get("AI_RELAY_KEY")),
            allowed_origins: get("ALLOWED_ORIGINS").unwrap_or_default().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            limits,
            job_ttl_ms: pos_int(get("AI_JOB_TTL_HOURS")).unwrap_or(72) * 3_600_000,
            upstream,
            models,
            upstream_note,
            billing_enabled: get("BILLING_ENABLED").as_deref().map(str::trim) == Some("1"),
            stripe_key: nonempty(get("STRIPE_SECRET_KEY")),
            stripe_webhook_secret: nonempty(get("STRIPE_WEBHOOK_SECRET")),
            stripe_publishable_key: nonempty(get("STRIPE_PUBLISHABLE_KEY")),
            plans,
            stripe_portal_configuration: nonempty(get("STRIPE_PORTAL_CONFIGURATION")),
            billing_return_url: nonempty(get("BILLING_RETURN_URL")).or_else(|| nonempty(get("APP_URL")).map(|u| format!("{}/account/credits.html", u.trim_end_matches('/')))),
            auth_secret: nonempty(get("AUTH_SECRET")),
            pool_hash_key: nonempty(get("POOL_HASH_KEY")),
            cf_analytics_token: nonempty(get("CF_ANALYTICS_TOKEN")),
            cf_account_id: nonempty(get("CF_ACCOUNT_ID")),
            cf_site_tag: nonempty(get("CF_SITE_TAG")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Config {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Config::from_lookup(|k| m.get(k).cloned())
    }

    #[test]
    fn each_priced_service_runs_on_its_own_model_with_the_owners_defaults() {
        let c = cfg(&[("CHEAPERINFERENCE_API_KEY", "ci")]);
        // CheaperInference's own spelling (its catalog, 2026-12-02): "claude-haiku-5.5", never "claude-haiku-5-5"
        assert_eq!(c.models.for_service("import"), Some("claude-haiku-5.5"));
        assert_eq!(c.models.for_service("figure"), Some("inkling-2-small"));
        assert_eq!(c.models.for_service("figure_strong"), Some("claude-sonnet-5.5"));
        assert_eq!(c.models.for_service("grade"), None, "other services keep the upstream's model");
        let o = cfg(&[("AI_UPSTREAM", "openrouter"), ("OPENROUTER_API_KEY", "or")]);
        assert_eq!((o.models.for_service("import"), o.models.for_service("figure_strong")), (Some("anthropic/claude-haiku-5.5"), Some("anthropic/claude-sonnet-5.5")));
        let set = cfg(&[("CHEAPERINFERENCE_API_KEY", "ci"), ("AI_MODEL_FIGURE", "  other-model "), ("AI_MODEL_IMPORT", "default")]);
        assert_eq!((set.models.for_service("figure"), set.models.for_service("import")), (Some("other-model"), None));
    }

    #[test]
    fn the_free_tier_first_month_and_refund_limit_come_from_the_environment() {
        let d = cfg(&[]);
        assert_eq!((d.limits.free_import_pages_month, d.limits.free_redraws_month, d.limits.refunds_per_day, d.limits.trial_credits, d.limits.trial_days), (20, 3, 5, 40, 30));
        let c = cfg(&[("AI_FREE_IMPORT_PAGES_MONTH", "0"), ("AI_FREE_REDRAWS_MONTH", "5"), ("AI_REFUNDS_PER_DAY", "x"), ("AI_TRIAL_CREDITS", "0"), ("AI_TRIAL_DAYS", "14")]);
        assert_eq!((c.limits.free_import_pages_month, c.limits.free_redraws_month, c.limits.refunds_per_day, c.limits.trial_credits, c.limits.trial_days), (0, 5, 5, 0, 14));
        // the import budget: crop-only defaults, set by the environment, never zero calls or tokens a page
        assert_eq!((d.limits.import_calls_per_page, d.limits.import_calls_extra, d.limits.import_tokens_per_page), (8, 2, 150_000));
        assert_eq!(d.limits.import_budget(3), (26, 450_000));
        let b = cfg(&[("AI_IMPORT_CALLS_PER_PAGE", "5"), ("AI_IMPORT_CALLS_EXTRA", "0"), ("AI_IMPORT_TOKENS_PER_PAGE", "120000")]);
        assert_eq!(b.limits.import_budget(2), (10, 240_000));
        let z = cfg(&[("AI_IMPORT_CALLS_PER_PAGE", "0"), ("AI_IMPORT_TOKENS_PER_PAGE", "-5")]);
        assert_eq!((z.limits.import_calls_per_page, z.limits.import_tokens_per_page), (8, 150_000), "0 or nonsense keeps the default");
    }

    #[test]
    fn the_plans_default_to_the_owners_and_take_their_stripe_prices_from_the_environment() {
        let d = cfg(&[]);
        assert_eq!(d.plans.iter().map(|p| (p.id.as_str(), p.usd, p.credits, p.stripe_price.clone())).collect::<Vec<_>>(), [("a", 5, 125, None), ("b", 12, 350, None)]);
        assert!(d.limits.plans.is_empty(), "billing off: no plan is offered");
        let on = cfg(&[("BILLING_ENABLED", "1"), ("STRIPE_PRICE_PLAN_B", "price_b")]);
        assert_eq!(on.limits.plans.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["b"], "only a plan with a Stripe Price");
        let c = cfg(&[("STRIPE_PRICE_PLAN_A", "price_a"), ("STRIPE_PRICE_PLAN_B", " price_b ")]);
        assert_eq!(c.plans.iter().map(|p| p.stripe_price.clone()).collect::<Vec<_>>(), [Some("price_a".to_string()), Some("price_b".to_string())]);
        let own = cfg(&[("BILLING_PLANS", r#"[{"id":"x","usd":9,"credits":200,"price":"price_x"},{"id":"","usd":1,"credits":1},{"id":"bad","usd":0,"credits":1}]"#)]);
        assert_eq!(own.plans, vec![Plan { id: "x".into(), usd: 9, credits: 200, stripe_price: Some("price_x".into()) }]);
        assert_eq!(cfg(&[("BILLING_PLANS", "not json")]).plans, default_plans());
        assert_eq!(cfg(&[("APP_URL", "https://app.example/")]).billing_return_url.as_deref(), Some("https://app.example/account/credits.html"));
        assert_eq!(cfg(&[("APP_URL", "https://a"), ("BILLING_RETURN_URL", "https://b/x")]).billing_return_url.as_deref(), Some("https://b/x"));
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        let c = cfg(&[]);
        assert_eq!((c.listen.as_str(), c.db.to_str().unwrap(), c.job_ttl_ms), ("127.0.0.1:8787", "./data/pool.db", 72 * 3_600_000));
        assert!(c.upstream.is_none() && c.relay_key.is_none() && c.allowed_origins.is_empty());
        let d = Limits::default();
        assert_eq!((c.limits.chat_per_hour, c.limits.trial_credits, c.limits.daily_usd), (d.chat_per_hour, d.trial_credits, d.daily_usd));
    }

    #[test]
    fn the_plain_upstream_address_and_the_call_timeout_can_be_set() {
        let c = cfg(&[("CHEAPERINFERENCE_API_KEY", "ci"), ("CHEAPERINFERENCE_URL", "http://127.0.0.1:11434/v1/chat/completions"), ("AI_TIMEOUT_SECS", "300")]).upstream.unwrap();
        assert_eq!((c.url.as_str(), c.timeout), ("http://127.0.0.1:11434/v1/chat/completions", Duration::from_secs(300)));
        let d = cfg(&[("CHEAPERINFERENCE_API_KEY", "ci"), ("AI_TIMEOUT_SECS", "soon")]).upstream.unwrap();
        assert_eq!((d.url.as_str(), d.timeout), (CHEAPERINFERENCE_URL, Duration::from_secs(60)));
    }

    #[test]
    fn cheaperinference_is_chosen_by_name_and_uses_its_own_key_url_and_model() {
        let c = cfg(&[("AI_UPSTREAM", "cheaperinference"), ("OPENROUTER_API_KEY", "or"), ("CHEAPERINFERENCE_API_KEY", "ci"), ("CHEAPERINFERENCE_MODEL", "deepseek-v4.1-flash")]).upstream.unwrap();
        assert_eq!((c.key.as_str(), c.url.as_str(), c.model.as_str(), c.plain), ("ci", CHEAPERINFERENCE_URL, "deepseek-v4.1-flash", true));
        assert_eq!(cfg(&[("OPENROUTER_API_KEY", "or")]).upstream.is_none(), true, "the OpenRouter key is not borrowed");
        assert_eq!(cfg(&[("AI_UPSTREAM", "cheaperinference"), ("CHEAPERINFERENCE_API_KEY", "ci")]).upstream.unwrap().model, CHEAPERINFERENCE_DEFAULT_MODEL);
        let d = cfg(&[("CHEAPERINFERENCE_API_KEY", "ci")]).upstream.unwrap();
        assert_eq!((d.plain, d.model.as_str(), d.extra.as_ref().and_then(|e| e.get("reasoning_effort")).and_then(|v| v.as_str())), (true, "deepseek-v4.1-flash-1017", Some("none")), "CheaperInference is the default, reasoning off");
        assert!(!cfg(&[("AI_UPSTREAM", "openrouter"), ("OPENROUTER_API_KEY", "or"), ("CHEAPERINFERENCE_API_KEY", "ci")]).upstream.unwrap().plain, "AI_UPSTREAM=openrouter picks OpenRouter");
    }

    #[test]
    fn each_upstream_carries_its_real_name() {
        assert_eq!(cfg(&[("CHEAPERINFERENCE_API_KEY", "ci")]).upstream.unwrap().name, "cheaperinference");
        assert_eq!(cfg(&[("AI_UPSTREAM", "openrouter"), ("OPENROUTER_API_KEY", "or")]).upstream.unwrap().name, "openrouter");
    }

    #[test]
    fn only_the_other_providers_key_set_is_named_not_left_as_a_silent_503() {
        // Default is CheaperInference: an OpenRouter key alone configures nothing, and says why.
        let c = cfg(&[("OPENROUTER_API_KEY", "or")]);
        assert!(c.upstream.is_none() && c.upstream_note.unwrap().contains("AI_UPSTREAM=openrouter"));
        // The reverse: AI_UPSTREAM=openrouter with only a CheaperInference key.
        let c = cfg(&[("AI_UPSTREAM", "openrouter"), ("CHEAPERINFERENCE_API_KEY", "ci")]);
        assert!(c.upstream.is_none() && c.upstream_note.unwrap().contains("remove AI_UPSTREAM"));
        // No key at all, a blank key, or a working configuration: no note.
        assert!(cfg(&[]).upstream_note.is_none());
        assert!(cfg(&[("OPENROUTER_API_KEY", "  ")]).upstream_note.is_none());
        assert!(cfg(&[("CHEAPERINFERENCE_API_KEY", "ci"), ("OPENROUTER_API_KEY", "or")]).upstream_note.is_none());
    }

    #[test]
    fn openrouter_needs_a_key_and_keeps_privacy_on_unless_told_otherwise() {
        assert!(cfg(&[("AI_UPSTREAM", "openrouter"), ("OPENROUTER_API_KEY", "   ")]).upstream.is_none());
        let o = cfg(&[("AI_UPSTREAM", "openrouter"), ("OPENROUTER_API_KEY", " or-key ")]).upstream.unwrap();
        assert_eq!((o.key.as_str(), o.model.as_str(), o.privacy, o.fallback_model), ("or-key", DEFAULT_MODEL, true, None));
        let o = cfg(&[("AI_UPSTREAM", "openrouter"), ("OPENROUTER_API_KEY", "k"), ("OPENROUTER_MODEL", "m/one"), ("OPENROUTER_FALLBACK_MODEL", "m/two"), ("OPENROUTER_PRIVACY", "0")]).upstream.unwrap();
        assert_eq!((o.model.as_str(), o.fallback_model.as_deref(), o.privacy), ("m/one", Some("m/two"), false));
        assert!(cfg(&[("AI_UPSTREAM", "openrouter"), ("OPENROUTER_API_KEY", "k"), ("OPENROUTER_PRIVACY", "false")]).upstream.unwrap().privacy, "only the exact value 0 relaxes it");
    }

    #[test]
    fn limits_take_positive_values_and_ignore_the_rest() {
        let c = cfg(&[("AI_CHAT_PER_HOUR", "7"), ("AI_IMPORT_PER_DAY", "0"), ("AI_TRIAL_DAYS", "-3"), ("AI_MAX_PAGES", "ten"), ("AI_DAILY_USD", "0.25"), ("AI_JOB_TTL_HOURS", "24")]);
        let d = Limits::default();
        assert_eq!(c.limits.chat_per_hour, 7);
        assert_eq!((c.limits.import_per_day, c.limits.trial_days, c.limits.max_pages), (d.import_per_day, d.trial_days, d.max_pages));
        assert_eq!((c.limits.daily_usd, c.job_ttl_ms), (0.25, 24 * 3_600_000));
        assert_eq!(d.figure_strong_usd, 0.25);
        assert_eq!(cfg(&[("AI_FIGURE_STRONG_USD", "0.4")]).limits.figure_strong_usd, 0.4);
        assert_eq!(cfg(&[("AI_FIGURE_STRONG_USD", "-1")]).limits.figure_strong_usd, d.figure_strong_usd, "nonsense keeps the default");
        assert_eq!(cfg(&[("AI_DAILY_USD", "NaN")]).limits.daily_usd, d.daily_usd);
        assert_eq!(cfg(&[("AI_DAILY_USD", "inf")]).limits.daily_usd, d.daily_usd);
    }

    #[test]
    fn billing_is_off_unless_exactly_one_and_the_stripe_values_are_trimmed() {
        let c = cfg(&[]);
        assert!(!c.billing_enabled && c.stripe_key.is_none() && c.stripe_webhook_secret.is_none() && c.stripe_publishable_key.is_none());
        for v in ["0", "true", "yes", ""] {
            assert!(!cfg(&[("BILLING_ENABLED", v)]).billing_enabled, "{v:?}");
        }
        let c = cfg(&[("BILLING_ENABLED", " 1 "), ("STRIPE_SECRET_KEY", " sk_test_x "), ("STRIPE_WEBHOOK_SECRET", "whsec_x"), ("STRIPE_PUBLISHABLE_KEY", "  ")]);
        assert_eq!((c.billing_enabled, c.stripe_key.as_deref(), c.stripe_webhook_secret.as_deref(), c.stripe_publishable_key), (true, Some("sk_test_x"), Some("whsec_x"), None));
    }

    #[test]
    fn the_cloudflare_analytics_settings_are_optional_and_trimmed() {
        let c = cfg(&[]);
        assert!(c.cf_analytics_token.is_none() && c.cf_account_id.is_none() && c.cf_site_tag.is_none());
        let c = cfg(&[("CF_ANALYTICS_TOKEN", " tok "), ("CF_ACCOUNT_ID", "acct"), ("CF_SITE_TAG", "  ")]);
        assert_eq!((c.cf_analytics_token.as_deref(), c.cf_account_id.as_deref(), c.cf_site_tag), (Some("tok"), Some("acct"), None));
    }

    #[test]
    fn origins_are_a_trimmed_comma_list_and_the_relay_key_is_trimmed() {
        let c = cfg(&[("ALLOWED_ORIGINS", " https://a.example , https://b.example,, "), ("AI_RELAY_KEY", " secret ")]);
        assert_eq!(c.allowed_origins, ["https://a.example", "https://b.example"]);
        assert_eq!(c.relay_key.as_deref(), Some("secret"));
    }
}
