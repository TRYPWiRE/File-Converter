//! Finding a page's pictures and naming them sensibly.

pub mod names;
pub mod url;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const COLLECT_JS: &str = include_str!("collect.js");
pub const SCROLL_JS: &str = include_str!("scroll.js");

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Item {
    /// The address to show (full size when known).
    pub u: String,
    /// Naming clues: alt, title, caption, aria, link, imgname, cell (string or list of strings).
    #[serde(default)]
    pub h: Map<String, Value>,
    /// Other addresses of the same picture (e.g. the page's thumbnail), tried if the first fails.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alts: Vec<String>,
}

/// Merge thumbnails into their full-size files (one entry per picture), keeping every clue.
pub fn prepare(items: Vec<Item>) -> (Vec<Item>, Vec<String>) {
    let mut out: Vec<Item> = Vec::new();
    let mut index = std::collections::HashMap::new();
    for it in items {
        if it.u.is_empty() {
            continue;
        }
        let full = url::full_size(&it.u);
        let i = *index.entry(full.clone()).or_insert_with(|| {
            out.push(Item { u: full.clone(), h: Map::new(), alts: Vec::new() });
            out.len() - 1
        });
        let e = &mut out[i];
        if it.u != full && !e.alts.contains(&it.u) {
            e.alts.push(it.u.clone());
        }
        for a in it.alts {
            if a != full && !e.alts.contains(&a) {
                e.alts.push(a);
            }
        }
        for (k, v) in it.h {
            e.h.entry(k).or_insert(v);
        }
    }
    let words: Vec<Vec<String>> = out.iter().map(|i| names::name_words(&i.u, &i.h)).collect();
    let mut shared: Vec<String> = names::shared_words(&words).into_iter().collect();
    shared.sort();
    (out, shared)
}
