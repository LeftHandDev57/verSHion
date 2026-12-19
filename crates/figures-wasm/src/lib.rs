//! verSHion's figure generators as a WebAssembly module.
//!
//! Five functions, all taking and returning plain strings (JSON where there is structure), so any page can call them:
//!
//! | function | returns |
//! |---|---|
//! | `list_figures()` | JSON `[{"id","subject","title","blurb"}, …]`, one per figure |
//! | `param_schema(id)` | JSON controls schema of one figure (see `vershion_figures::figures::schema`) |
//! | `render_svg(id, params_json)` | the figure's standalone SVG with its accessible role, title and description |
//! | `render_raw(id, params_json)` | the generator's own SVG, byte for byte what the desktop app draws |
//! | `version()` | this crate's version |
//!
//! `params_json` is a JSON object of the values that differ from the figure's opening state (what a verSHion share
//! link carries); `""`, `null` and `{}` all mean "the opening state". A failure is a thrown string.
//!
//! The logic lives in [`api`] as plain functions returning `Result<_, String>` so `cargo test` can run it natively;
//! the `#[wasm_bindgen]` functions below only convert the error into a `JsValue`.

use wasm_bindgen::prelude::*;

pub mod api {
    use serde_json::{Value as Json, json};
    use vershion_figures::figures::{self, FigureDef, schema};

    fn find(id: &str) -> Result<FigureDef, String> {
        figures::registry().into_iter().find(|d| d.id == id).ok_or_else(|| format!("no figure {id:?}"))
    }

    /// `params_json` as the object of overrides it must be.
    fn overrides(params_json: &str) -> Result<Json, String> {
        if params_json.trim().is_empty() {
            return Ok(json!({}));
        }
        match serde_json::from_str::<Json>(params_json).map_err(|e| format!("bad params: {e}"))? {
            Json::Null => Ok(json!({})),
            o @ Json::Object(_) => Ok(o),
            other => Err(format!("params must be a JSON object, not {}", kind_name(&other))),
        }
    }

    fn kind_name(v: &Json) -> &'static str {
        match v {
            Json::Null => "null",
            Json::Bool(_) => "a boolean",
            Json::Number(_) => "a number",
            Json::String(_) => "a string",
            Json::Array(_) => "an array",
            Json::Object(_) => "an object",
        }
    }

    pub fn list_figures() -> String {
        let rows: Vec<Json> = figures::registry()
            .iter()
            .map(|d| json!({"id": d.id, "subject": format!("{:?}", d.subject), "title": d.title, "blurb": d.blurb}))
            .collect();
        Json::Array(rows).to_string()
    }

    pub fn param_schema(id: &str) -> Result<String, String> {
        Ok(schema::param_schema(&find(id)?).to_string())
    }

    pub fn render_svg(id: &str, params_json: &str) -> Result<String, String> {
        let def = find(id)?;
        let p = figures::params_from_json(&def, &overrides(params_json)?);
        Ok(def.svg(&p))
    }

    pub fn render_raw(id: &str, params_json: &str) -> Result<String, String> {
        let def = find(id)?;
        let p = figures::params_from_json(&def, &overrides(params_json)?);
        Ok((def.render)(&p))
    }

    pub fn version() -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }
}

fn js(e: String) -> JsValue {
    JsValue::from_str(&e)
}

/// Every figure: `[{"id","subject","title","blurb"}, …]`.
#[wasm_bindgen]
pub fn list_figures() -> String {
    api::list_figures()
}

/// One figure's controls, as JSON.
#[wasm_bindgen]
pub fn param_schema(id: &str) -> Result<String, JsValue> {
    api::param_schema(id).map_err(js)
}

/// The figure's standalone SVG for the changed params in `params_json`.
#[wasm_bindgen]
pub fn render_svg(id: &str, params_json: &str) -> Result<String, JsValue> {
    api::render_svg(id, params_json).map_err(js)
}

/// The generator's own SVG (no accessible annotation), for the changed params in `params_json`.
#[wasm_bindgen]
pub fn render_raw(id: &str, params_json: &str) -> Result<String, JsValue> {
    api::render_raw(id, params_json).map_err(js)
}

/// This module's version.
#[wasm_bindgen]
pub fn version() -> String {
    api::version()
}

#[cfg(test)]
mod tests {
    use super::api;
    use serde_json::Value as Json;
    use vershion_figures::figures::{registry, start_params};

    fn parse(s: &str) -> Json {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn lists_every_figure_with_its_subject() {
        let list = parse(&api::list_figures());
        let rows = list.as_array().unwrap();
        assert_eq!(rows.len(), registry().len());
        assert!(rows.iter().filter(|r| r["subject"] == "Chemistry").count() >= 30);
        let vr = rows.iter().find(|r| r["id"] == "volume-reading").unwrap();
        assert_eq!(vr["title"], "Volume Reading");
    }

    #[test]
    fn the_schema_matches_the_generator() {
        let s = parse(&api::param_schema("volume-reading").unwrap());
        assert_eq!(s["id"], "volume-reading");
        assert_eq!(s["params"].as_array().unwrap().len(), 13);
    }

    #[test]
    fn raw_is_what_the_generator_draws_and_svg_adds_the_annotation() {
        for def in registry() {
            let opening = (def.render)(&start_params(&def));
            assert_eq!(api::render_raw(def.id, "").unwrap(), opening, "{}", def.id);
            assert_eq!(api::render_raw(def.id, "{}").unwrap(), opening, "{}", def.id);
            assert_eq!(api::render_raw(def.id, "null").unwrap(), opening, "{}", def.id);
        }
        let svg = api::render_svg("volume-reading", "{}").unwrap();
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("role=\"img\""));
    }

    #[test]
    fn changed_params_change_the_drawing() {
        let a = api::render_raw("volume-reading", "{}").unwrap();
        let b = api::render_raw("volume-reading", r#"{"size":"25 mL","reading":24.3}"#).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn floats_are_parsed_exactly() {
        // Without serde_json's float_roundtrip, 7.48 reads back as 7.4799999999999995 and a share link would not draw the
        // values it was made from (two golden tests in vershion-figures failed that way before the feature was set).
        assert_eq!(serde_json::from_str::<f64>("7.48").unwrap(), 7.48_f64);
        assert_eq!(serde_json::from_str::<f64>("24.3").unwrap(), 24.3_f64);
    }

    #[test]
    fn failures_are_clear_strings() {
        assert_eq!(api::render_svg("nope", "{}").unwrap_err(), "no figure \"nope\"");
        assert_eq!(api::param_schema("nope").unwrap_err(), "no figure \"nope\"");
        assert!(api::render_svg("volume-reading", "{not json").unwrap_err().starts_with("bad params: "));
        assert_eq!(api::render_svg("volume-reading", "[1]").unwrap_err(), "params must be a JSON object, not an array");
    }

    #[test]
    fn extreme_values_still_draw() {
        let svg = api::render_svg("volume-reading", r#"{"reading":1e300,"size":"zzz"}"#).unwrap();
        assert!(svg.starts_with("<svg"));
    }
}
