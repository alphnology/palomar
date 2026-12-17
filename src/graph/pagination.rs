//! Owner-scoped keyset pages over bounded collections. Deleted anchors remain usable;
//! links carry only explicitly allowed filters and the configured public origin.

use crate::{engine::EngineError, params::Params, state::AppState};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};

pub(super) struct Collection<'a> {
    pub version: &'a str,
    pub owner: &'a str,
    pub edge: &'a str,
    pub maximum: Option<u64>,
    pub filters: &'a [&'a str],
}

impl Collection<'_> {
    fn cursor(&self, key: &str) -> String {
        URL_SAFE_NO_PAD.encode(format!("{}:{}:{key}", self.edge, self.owner))
    }

    fn anchor(&self, value: &str) -> Result<String, EngineError> {
        let invalid = || EngineError::Invalid("Invalid collection pagination cursor.");
        if value.len() > 512 {
            return Err(invalid());
        }
        let decoded = URL_SAFE_NO_PAD.decode(value).map_err(|_| invalid())?;
        let decoded = String::from_utf8(decoded).map_err(|_| invalid())?;
        let prefix = format!("{}:{}:", self.edge, self.owner);
        let key = decoded.strip_prefix(&prefix).ok_or_else(invalid)?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == b'.')
        {
            return Err(invalid());
        }
        Ok(key.into())
    }

    pub fn page(
        &self,
        state: &AppState,
        params: &Params,
        mut entries: Vec<(String, Value)>,
    ) -> Result<Value, EngineError> {
        let limit = params
            .value("limit")
            .map(|value| {
                crate::params::unsigned(value)
                    .filter(|limit| *limit > 0 && self.maximum.is_none_or(|max| *limit <= max))
                    .ok_or(EngineError::Invalid("Invalid collection page limit."))
            })
            .transpose()?
            .unwrap_or(25);
        let after = params
            .string("after")?
            .map(|value| self.anchor(value))
            .transpose()?;
        let before = params
            .string("before")?
            .map(|value| self.anchor(value))
            .transpose()?;
        if after.is_some() && before.is_some() {
            return Err(EngineError::Invalid("Supply after or before, not both."));
        }
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        let start = after
            .as_ref()
            .map_or(0, |key| entries.partition_point(|item| &item.0 <= key));
        let end = before.as_ref().map_or(entries.len(), |key| {
            entries.partition_point(|item| &item.0 < key)
        });
        // Limits larger than the collection require no additional allocation.
        let size = usize::try_from(limit)
            .unwrap_or(usize::MAX)
            .min(end - start);
        let (start, end) = if before.is_some() {
            (end - size, end)
        } else {
            (start, start + size)
        };
        let items = &entries[start..end];
        let mut result = json!({"data":items.iter().map(|(_, value)| value).collect::<Vec<_>>()});
        if let (Some(first), Some(last)) = (items.first(), items.last()) {
            result["paging"] =
                json!({"cursors":{"before":self.cursor(&first.0),"after":self.cursor(&last.0)}});
            for (present, relation, direction, key) in [
                (start > 0, "previous", "before", &first.0),
                (end < entries.len(), "next", "after", &last.0),
            ] {
                if present {
                    let mut url = reqwest::Url::parse(&format!(
                        "{}/{}/{}/{}",
                        state.inner.config.base_url(),
                        self.version,
                        self.owner,
                        self.edge
                    ))
                    .map_err(|_| EngineError::Invalid("Invalid pagination origin."))?;
                    let mut pairs = url.query_pairs_mut();
                    pairs
                        .append_pair(direction, &self.cursor(key))
                        .append_pair("limit", &limit.to_string());
                    for filter in self.filters {
                        if let Some(value) = params.string(filter)? {
                            pairs.append_pair(filter, value);
                        }
                    }
                    drop(pairs);
                    result["paging"][relation] = json!(url.as_str());
                }
            }
        }
        Ok(result)
    }
}
