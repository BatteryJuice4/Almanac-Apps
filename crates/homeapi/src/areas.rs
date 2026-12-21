//! Areas ("Kitchen", "Upstairs"): Home Assistant's REST API has no list of them, but its
//! template endpoint (`POST /api/template`) can write one. The answer is plain text, a line
//! per area: its name, a tab, then its entities' ids separated by commas.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::quote;

/// The template, one line per area. Names have their tabs and line ends taken out so the
/// answer stays one line per area.
pub const TEMPLATE: &str = "{% for a in areas() %}{{ area_name(a) | replace('\\t', ' ') | replace('\\n', ' ') }}\t{{ area_entities(a) | join(',') }}\n{% endfor %}";

/// The request's body: `{"template": "..."}`.
pub fn request_body() -> String {
    let mut s = String::from("{\"template\": ");
    s.push_str(&quote(TEMPLATE));
    s.push('}');
    s
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub name: String,
    pub entities: Vec<String>,
}

/// The answer read; areas with no entities are left out.
pub fn parse(text: &str) -> Vec<Area> {
    let mut v = Vec::new();
    for line in text.lines() {
        let Some((name, ids)) = line.split_once('\t') else { continue };
        let name = name.trim();
        let entities: Vec<String> =
            ids.split(',').map(|s| s.trim()).filter(|s| s.contains('.')).map(|s| s.to_string()).collect();
        if !name.is_empty() && !entities.is_empty() {
            v.push(Area { name: name.to_string(), entities });
        }
    }
    v
}
