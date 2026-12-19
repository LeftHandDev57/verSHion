//! The one model type the figures need.

use serde::{Deserialize, Serialize};

/// Which generated figure (figures registry id) and parameter values produced a question's image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FigureSpec {
    pub id: String,
    #[serde(default)] pub params: std::collections::BTreeMap<String, serde_json::Value>,
}
