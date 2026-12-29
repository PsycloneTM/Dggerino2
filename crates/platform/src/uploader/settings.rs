// SPDX-License-Identifier: MIT
//! Clipboard settings from src/util/ImageUploader.cpp.
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

/// Custom uploader settings. Headers can contain private tokens.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// Destination for the POST.
    pub url: String,
    /// The host's multipart file field.
    pub form_field: String,
    /// Semicolon-separated request headers.
    pub headers: String,
    /// Response template or empty for a raw link.
    pub link: String,
    /// Optional template for the private deletion URL.
    pub deletion_link: String,
}

fn pattern(url: &str) -> String {
    if url.eq_ignore_ascii_case("{response}") {
        return String::new();
    }
    static TOKEN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"(?i)\{json:([^{}]*(?:\{[^{}]*\}[^{}]*)*)\}*").ok());
    static INDEX: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\[([0-9]+)\]").ok());
    let (Some(token), Some(index)) = (TOKEN.as_ref(), INDEX.as_ref()) else {
        return url.to_owned();
    };
    token
        .replace_all(url, |m: &regex::Captures<'_>| {
            let path = m[1].rsplit('|').next().unwrap_or_default().trim();
            format!("{{{}}}", index.replace_all(path, ".$1"))
        })
        .into_owned()
}

/// Validate the clipboard before asking the user to replace their settings.
pub fn validate_import(text: &str) -> Result<Value, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Clipboard must not be empty");
    }
    let value: Value =
        serde_json::from_str(text).map_err(|_| "Clipboard did not contain valid JSON")?;
    if !value.is_object() {
        return Err("JSON must be an object");
    }
    if value.get("Version").is_none() {
        return Err("JSON must contain the 'Version' key");
    }
    if value.get("RequestURL").is_none() {
        return Err("JSON must contain the 'RequestURL' key");
    }
    Ok(value)
}

impl Config {
    /// Import a Chatterino or ShareX object. Absent optional keys clear old credentials.
    pub fn import(v: &Value) -> Option<Self> {
        let mut headers: Vec<_> = v["Headers"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| Some((key, value.as_str()?)))
            .collect();
        headers.sort_by_key(|(key, _)| *key);
        Some(Self {
            url: v["RequestURL"].as_str()?.into(),
            form_field: v["FileFormName"].as_str()?.into(),
            link: pattern(v["URL"].as_str()?),
            deletion_link: pattern(v["DeletionURL"].as_str().unwrap_or_default()),
            headers: headers
                .into_iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join(";"),
        })
    }

    /// Export in the same JSON format as the C++ settings page.
    pub fn export(&self) -> Value {
        let mut out = json!({"Version":"1.0.0","Name":"Chatterino Image Uploader Settings","RequestMethod":"POST","RequestURL":self.url,"Body":"MultipartFormData","FileFormName":self.form_field,"URL":self.link,"DeletionURL":self.deletion_link});
        let mut headers = Map::new();
        for line in self.headers.split(';') {
            let parts: Vec<_> = line.split(':').filter(|s| !s.is_empty()).collect();
            if let [name, _, ..] = parts.as_slice() {
                headers.insert(name.trim().to_owned(), parts[1..].join(":").trim().into());
            }
        }
        if !headers.is_empty() {
            out["Headers"] = Value::Object(headers);
        }
        out
    }
}
