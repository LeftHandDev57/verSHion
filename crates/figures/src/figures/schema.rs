//! A figure's controls as plain JSON, for hosts that are not egui: a web page builds its form from this.
//!
//! The shape is a contract (the CHEM 11 editor's schema snapshots and tests read it), so change it only with a version
//! bump in `SCHEMA_VERSION`:
//!
//! ```json
//! { "version": 1, "id": "volume-reading", "title": "...", "blurb": "...",
//!   "params": [ { "key": "size", "label": "Size", "hint": "", "default": "100 mL",
//!                 "kind": { "type": "choice", "options": ["10 mL", ...] } }, ... ] }
//! ```
//!
//! `kind.type` is one of `float` (`min`, `max`, `step`), `int` (`min`, `max`), `bool`, `choice` (`options`), `text`,
//! `long`, `list`, `data` (`columns`) and `color` (`palette`). `params` keeps the generator's own order.
//!
//! `default` is the value the figure OPENS with (`start_params`: the `ParamDef` default with `start::overrides` laid
//! over it), because that is what a host gets for a setting it leaves out: `render(id, {})` draws the opening state. A
//! host that sends only the values that differ from these defaults (a share link's shape) draws what its controls show.
//! Version 1 reported the bare `ParamDef` defaults, which differ for figures with an opening override (the bar chart's
//! title, for one), so a value set back to that default was dropped and drawn as the opening value instead.

use super::{FigureDef, Kind, Value, start_params};
use serde_json::{Value as Json, json};

/// Bumped when the JSON shape or meaning changes (2: `default` is the opening value).
pub const SCHEMA_VERSION: u32 = 2;

fn value_json(v: &Value) -> Json {
    match v {
        Value::F(x) => json!(x),
        Value::I(x) => json!(x),
        Value::B(x) => json!(x),
        Value::S(x) => json!(x),
    }
}

fn kind_json(k: &Kind) -> Json {
    match k {
        Kind::Float { min, max, step } => json!({"type": "float", "min": min, "max": max, "step": step}),
        Kind::Int { min, max } => json!({"type": "int", "min": min, "max": max}),
        Kind::Bool => json!({"type": "bool"}),
        Kind::Choice(options) => json!({"type": "choice", "options": options}),
        Kind::Text => json!({"type": "text"}),
        Kind::Long => json!({"type": "long"}),
        Kind::List => json!({"type": "list"}),
        Kind::Data { columns } => json!({"type": "data", "columns": columns}),
        Kind::Color(palette) => json!({"type": "color", "palette": palette}),
    }
}

/// The controls of `def` as JSON (see the module docs for the shape).
pub fn param_schema(def: &FigureDef) -> Json {
    let opening = start_params(def);
    let params: Vec<Json> = (def.params)()
        .iter()
        .map(|d| {
            let default = opening.0.get(d.key).unwrap_or(&d.default);
            json!({"key": d.key, "label": d.label, "hint": d.hint, "kind": kind_json(&d.kind), "default": value_json(default)})
        })
        .collect();
    json!({"version": SCHEMA_VERSION, "id": def.id, "title": def.title, "blurb": def.blurb, "params": params})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figures::{params_from_json, registry, start_params};

    #[test]
    fn every_figure_has_a_schema_that_matches_its_params_in_order() {
        for def in registry() {
            let schema = param_schema(&def);
            assert_eq!(schema["version"], SCHEMA_VERSION);
            assert_eq!(schema["id"], def.id);
            let keys: Vec<&str> = schema["params"].as_array().unwrap().iter().map(|p| p["key"].as_str().unwrap()).collect();
            let want: Vec<&str> = (def.params)().iter().map(|d| d.key).collect();
            assert_eq!(keys, want, "{}", def.id);
        }
    }

    #[test]
    fn every_kind_names_a_type_a_form_can_build() {
        let known = ["float", "int", "bool", "choice", "text", "long", "list", "data", "color"];
        for def in registry() {
            for p in param_schema(&def)["params"].as_array().unwrap() {
                let t = p["kind"]["type"].as_str().unwrap();
                assert!(known.contains(&t), "{}.{}: {t}", def.id, p["key"]);
            }
        }
    }

    #[test]
    fn an_empty_override_is_the_opening_state() {
        // a host that sends only changed values relies on {} meaning "the defaults the schema shows"
        for def in registry() {
            let opening = start_params(&def);
            let from_empty = params_from_json(&def, &json!({}));
            assert_eq!(format!("{:?}", opening.0), format!("{:?}", from_empty.0), "{}", def.id);
        }
    }

    #[test]
    fn every_reported_default_is_what_leaving_the_setting_out_draws() {
        // a host that sends a setting at its reported default must get the opening drawing: the same SVG as sending nothing
        for def in registry() {
            let schema = param_schema(&def);
            let all: serde_json::Map<String, Json> = schema["params"].as_array().unwrap().iter()
                .map(|p| (p["key"].as_str().unwrap().to_string(), p["default"].clone())).collect();
            let explicit = params_from_json(&def, &Json::Object(all));
            let opening = start_params(&def);
            assert_eq!((def.render)(&explicit), (def.render)(&opening), "{}", def.id);
        }
    }

    #[test]
    fn an_opening_override_is_the_reported_default() {
        let def = registry().into_iter().find(|d| d.id == "bar-chart").unwrap();
        let schema = param_schema(&def);
        let title = schema["params"].as_array().unwrap().iter().find(|p| p["key"] == "title").unwrap();
        assert_eq!(title["default"], "How we get to school", "start::overrides, not the ParamDef's empty default");
    }

    #[test]
    fn the_schema_shape_is_pinned_for_volume_reading() {
        let def = registry().into_iter().find(|d| d.id == "volume-reading").unwrap();
        let schema = param_schema(&def);
        let size = schema["params"].as_array().unwrap().iter().find(|p| p["key"] == "size").unwrap();
        assert_eq!(size["kind"]["type"], "choice");
        assert_eq!(size["default"], "100 mL");
        assert!(size["kind"]["options"].as_array().unwrap().iter().any(|o| o == "25 mL"));
        let reading = schema["params"].as_array().unwrap().iter().find(|p| p["key"] == "reading").unwrap();
        assert_eq!(reading["kind"], json!({"type": "float", "min": 0.0, "max": 1000.0, "step": 0.05}));
    }
}
