// SPDX-License-Identifier: MIT
//! Custom image upload protocol and log (src/singletons/ImageUploader.cpp).

mod images;
mod settings;

use chat_net::{NetworkClient, NetworkRequestType, NetworkResult, parse_header_list};
pub use images::{Image, Source};
use regex::Regex;
use serde_json::{Value, json};
pub use settings::{Config, validate_import};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::LazyLock,
    time::SystemTime,
};

/// Only the image link is inserted into the draft. The deletion link stays local.
#[derive(Debug, PartialEq, Eq)]
pub struct Links {
    /// Uploaded file URL.
    pub image: String,
    /// Optional URL to remove the upload.
    pub deletion: String,
}

fn json_value<'a>(mut value: &'a Value, path: &str) -> &'a str {
    for key in path.split('.') {
        match value {
            Value::Object(_) => value = &value[key],
            Value::Array(_) => {
                if let Ok(index) = key.trim().parse::<i64>() {
                    let Ok(index) = usize::try_from(index) else {
                        return "";
                    };
                    value = &value[index];
                }
            }
            _ => break,
        }
    }
    value.as_str().unwrap_or_default()
}

fn expand(root: &Value, pattern: &str) -> String {
    static TOKEN: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\{(.+?)\}").ok());
    let Some(token) = TOKEN.as_ref() else {
        return pattern.to_owned();
    };
    let mut out = pattern.to_owned();
    // Like Qt, expand placeholders in replacement strings too. A hostile response
    // must not loop forever or cause unbounded expansion.
    for _ in 0..128 {
        let Some(m) = token.captures(&out) else {
            return out;
        };
        let text = json_value(root, &m[1]);
        let count = out.matches(&m[0]).count();
        if text.contains(&m[0])
            || out.len().saturating_add(text.len().saturating_mul(count)) > 4 * 1024 * 1024
        {
            return String::new();
        }
        out = out.replace(&m[0], text);
    }
    String::new()
}

impl Config {
    /// Post a single image. The original filename is never sent to the host.
    pub async fn upload(&self, client: &NetworkClient, image: Image) -> Result<Links, String> {
        let mut request = client.request(NetworkRequestType::Post, &self.url);
        for (key, value) in parse_header_list(&self.headers) {
            request = request.header(&key, &value);
        }
        let result = request
            .multipart_file(
                &self.form_field,
                &format!("control_v.{}", image.format),
                &format!("image/{}", image.format),
                image.bytes,
            )
            .map_err(|e| e.to_string())?
            .send()
            .await
            .map_err(|e| e.to_string())?;
        self.links(&result)
    }

    fn links(&self, result: &NetworkResult) -> Result<Links, String> {
        let root = result.parse_json().unwrap_or_default();
        if !result.is_success() {
            let mut error = result
                .status()
                .map_or_else(|| result.format_error(), |s| s.to_string());
            if let Some(code) = root.get("code") {
                let code = match code {
                    Value::String(s) => s.clone(),
                    Value::Bool(_) | Value::Number(_) => code.to_string(),
                    _ => String::new(),
                };
                error.push_str(&format!(" - code: {}", truncate(&code, 20)));
            }
            if let Some(reason) = root["error"].as_str().filter(|s| !s.is_empty()) {
                error.push_str(&format!(" - error: {}", truncate(reason, 300).trim()));
            }
            return Err(error);
        }
        Ok(Links {
            image: if self.link.is_empty() {
                String::from_utf8_lossy(result.get_data()).into_owned()
            } else {
                expand(&root, &self.link)
            },
            deletion: expand(&root, &self.deletion_link),
        })
    }
}

fn truncate(text: &str, n: usize) -> String {
    String::from_utf16_lossy(&text.encode_utf16().take(n).collect::<Vec<_>>())
}

impl Links {
    /// Atomically append a successful upload to ImageUploader.json in the log directory.
    pub fn log(&self, dir: &Path, channel: &str, local: Option<&Path>) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let path = dir.join("ImageUploader.json");
        let mut entries: Vec<Value> = match fs::read(&path) {
            Ok(data) if !data.is_empty() => serde_json::from_slice(&data)?,
            Ok(_) => Vec::new(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let timestamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        entries.push(json!({
            "channelName":channel,
            "imageLink":self.image,
            "deletionLink":(!self.deletion.is_empty()).then_some(&self.deletion),
            "localPath":local.map(|p|p.to_string_lossy().replace('\\',"/")),
            "timestamp":timestamp,
        }));
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut file, &entries)?;
        file.write_all(b"\n")?;
        file.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
