// SPDX-License-Identifier: MIT
//! The hashed images of the site (`<name>.<hash>.png`: stock profile pictures, the icon sheet,
//! ...). The hashes change when the site is rebuilt, so they are read from its pages. Port of
//! `dggLearnSiteImages`, `dggSiteImage` and `dggPhotoUrl`; the C++ global map is a value here,
//! owned by whoever fetches the pages.

use std::collections::HashMap;

use url::Url;

/// The learned images, by name without hash and extension.
#[derive(Debug, Clone, Default)]
pub struct SiteImages {
    images: HashMap<String, Url>,
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Splits `text` before its longest suffix of characters matching `keep`.
fn split_suffix(text: &str, keep: impl Fn(char) -> bool) -> (&str, &str) {
    let start = text
        .char_indices()
        .rev()
        .take_while(|&(_, c)| keep(c))
        .last()
        .map_or(text.len(), |(index, _)| index);
    text.split_at(start)
}

/// The path or URL in front of a file name: a URL, an absolute path or a relative one. Empty if
/// there is none.
fn path_prefix(before: &str) -> &str {
    if !before.ends_with('/') {
        return "";
    }
    let (_, token) = split_suffix(before, |c| !c.is_whitespace() && !"\"'()<>".contains(c));
    // where a relative path (`img/`, `a/b/`) could start
    let (_, relative) = split_suffix(token, |c| is_name_char(c) || c == '.' || c == '/');
    let relative = relative.rsplit("//").next().unwrap_or_default();
    let relative_start =
        (!relative.is_empty() && !relative.starts_with('/')).then(|| token.len() - relative.len());
    // HTML-escaped JSON can put several URLs in one token, e.g.:
    // `...buddy.png&quot;,&quot;alien&quot;:&quot;https://.../img/`.
    // In that case use the last absolute URL, not the first one, or the later
    // profile-photo entries inherit the earlier URL as part of their path.
    let absolute_start = [token.rfind("https://"), token.rfind("http://")]
        .into_iter()
        .flatten()
        .max();
    let start = absolute_start.or_else(|| {
        [token.find('/'), relative_start]
            .into_iter()
            .flatten()
            .min()
    });
    start.map_or("", |start| &token[start..])
}

impl SiteImages {
    /// Finds stylesheet links in a page, in document order, resolving relative URLs against the
    /// page. This follows the site's linked CSS because the `icons` and `emote-splat` names are
    /// normally declared there rather than in the HTML itself.
    #[must_use]
    pub fn stylesheet_urls(page: &[u8], page_url: &Url) -> Vec<Url> {
        let text = String::from_utf8_lossy(page).replace("\\/", "/");
        let lower = text.to_ascii_lowercase();
        let mut urls = Vec::new();
        let mut cursor = 0;

        while cursor < text.len() && urls.len() < 6 {
            let href = lower[cursor..].find("href").map(|n| (cursor + n, 4));
            let src = lower[cursor..].find("src").map(|n| (cursor + n, 3));
            let Some((attribute_start, attribute_len)) = [href, src]
                .into_iter()
                .flatten()
                .min_by_key(|(position, _)| *position)
            else {
                break;
            };

            // Do not treat data-href, data-src, or longer attribute names as links.
            let before_is_boundary = attribute_start == 0
                || !lower.as_bytes()[attribute_start - 1].is_ascii_alphanumeric()
                    && lower.as_bytes()[attribute_start - 1] != b'-'
                    && lower.as_bytes()[attribute_start - 1] != b'_';
            let mut value_start = attribute_start + attribute_len;
            let bytes = text.as_bytes();
            while value_start < bytes.len() && bytes[value_start].is_ascii_whitespace() {
                value_start += 1;
            }
            if !before_is_boundary || bytes.get(value_start) != Some(&b'=') {
                cursor = attribute_start + attribute_len;
                continue;
            }
            value_start += 1;
            while value_start < bytes.len() && bytes[value_start].is_ascii_whitespace() {
                value_start += 1;
            }
            let Some(&quote) = bytes.get(value_start) else {
                break;
            };
            if quote != b'\'' && quote != b'"' {
                // Skip an unquoted value. It ends at an ASCII byte or the end of the page, so the
                // cursor stays on a character boundary.
                cursor = bytes[value_start..]
                    .iter()
                    .position(|&b| b.is_ascii_whitespace() || b == b'>')
                    .map_or(bytes.len(), |end| value_start + end);
                continue;
            }
            let content_start = value_start + 1;
            let Some(relative_end) = bytes[content_start..].iter().position(|&b| b == quote) else {
                break;
            };
            let content_end = content_start + relative_end;
            let candidate = text[content_start..content_end].trim();
            let path = candidate.split(['?', '#']).next().unwrap_or_default();
            if !candidate.is_empty()
                && path.to_ascii_lowercase().ends_with(".css")
                && let Ok(url) = page_url.join(candidate)
                && !urls.iter().any(|existing: &Url| existing == &url)
            {
                urls.push(url);
            }
            cursor = content_end + 1;
        }
        urls
    }

    /// Reads the hashed images out of a page or stylesheet and remembers where each is. A file
    /// named with a path is resolved against `page_url`; a bare file name gets the path of
    /// another image of the page. Returns how many it found.
    pub fn learn(&mut self, page: &[u8], page_url: &Url) -> usize {
        // JSON config escapes the slashes of its URLs.
        let text = String::from_utf8_lossy(page)
            .replace("\\/", "/")
            .replace("\\u002f", "/")
            .replace("\\u002F", "/");

        let mut found = Vec::new();
        let mut common_prefix = "";
        for (end, extension) in text.match_indices(".png") {
            let (rest, hash) = split_suffix(&text[..end], |c| matches!(c, '0'..='9' | 'a'..='f'));
            let Some(rest) = rest.strip_suffix('.') else {
                continue;
            };
            let (before, name) = split_suffix(rest, is_name_char);
            if hash.len() < 8 || name.is_empty() {
                continue;
            }
            let prefix = path_prefix(before);
            if common_prefix.is_empty() {
                common_prefix = prefix;
            }
            found.push((prefix, name, format!("{name}.{hash}{extension}")));
        }

        for (prefix, name, file) in &found {
            let prefix = if prefix.is_empty() {
                common_prefix
            } else {
                prefix
            };
            if let Ok(url) = page_url.join(&format!("{prefix}{file}")) {
                self.images.insert((*name).to_owned(), url);
            }
        }
        found.len()
    }

    /// A learned image by name. `None` if not learned.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Url> {
        self.images.get(name)
    }

    /// The picture for the `photo` of a user: a full URL stays as it is, a stock name (`buddy`)
    /// is looked up among the learned images.
    #[must_use]
    pub fn photo_url(&self, photo: &str) -> Option<Url> {
        if photo.is_empty() {
            None
        } else if photo.starts_with("https://") {
            Url::parse(photo).ok()
        } else {
            self.get(&format!("profile-photo-{photo}")).cloned()
        }
    }
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::SiteImages;

    #[test]
    fn finds_linked_stylesheets_in_document_order() {
        let page_url = Url::parse("https://www.destiny.gg/embed/chat").unwrap();
        let page = br#"<link href="/assets/app.css?v=1"><link href='theme.css'>"#;
        let urls = SiteImages::stylesheet_urls(page, &page_url);
        assert_eq!(urls.len(), 2);
        assert_eq!(
            urls[0].as_str(),
            "https://www.destiny.gg/assets/app.css?v=1"
        );
        assert_eq!(urls[1].as_str(), "https://www.destiny.gg/embed/theme.css");
    }

    #[test]
    fn skips_unquoted_non_ascii_values() {
        let page_url = Url::parse("https://www.destiny.gg/embed/chat").unwrap();
        let page = "<a href=é><link href='theme.css'><img src=ü".as_bytes();
        let urls = SiteImages::stylesheet_urls(page, &page_url);
        assert_eq!(urls.len(), 1);
    }

    #[test]
    fn learns_each_profile_photo_from_html_escaped_config() {
        let page_url = Url::parse("https://www.destiny.gg/embed/chat").unwrap();
        let mut images = SiteImages::default();
        // Some pages/diagnostic copies HTML-escape the quotes between adjacent JSON
        // properties. Each image must still keep only its own CDN URL as the prefix.
        let page = br#"{"profilePhotos":{"buddy":"https://cdn.destiny.gg/img/profile-photo-buddy.875c5b0a80727bf1689a.png&quot;,&quot;alien&quot;:&quot;https://cdn.destiny.gg/img/profile-photo-alien.04689060b2c0eff56066.png&quot;,&quot;mmmm&quot;:&quot;https://cdn.destiny.gg/img/profile-photo-mmmm.141a6529c7265826044a.png"}}"#;

        assert_eq!(images.learn(page, &page_url), 3);
        let photo_url = |name| images.photo_url(name);
        assert_eq!(
            photo_url("buddy"),
            Some(
                Url::parse(
                    "https://cdn.destiny.gg/img/profile-photo-buddy.875c5b0a80727bf1689a.png"
                )
                .unwrap()
            )
        );
        assert_eq!(
            photo_url("alien"),
            Some(
                Url::parse(
                    "https://cdn.destiny.gg/img/profile-photo-alien.04689060b2c0eff56066.png"
                )
                .unwrap()
            )
        );
        assert_eq!(
            photo_url("mmmm"),
            Some(
                Url::parse(
                    "https://cdn.destiny.gg/img/profile-photo-mmmm.141a6529c7265826044a.png"
                )
                .unwrap()
            )
        );
    }

    #[test]
    fn learns_relative_absolute_and_bare_names() {
        let page_url = Url::parse("https://www.destiny.gg/assets/app.css").unwrap();
        let mut images = SiteImages::default();
        let page = br#"url(img/icons.0123abcd.png) "https:\/\/cdn.example.org\/i\/a.89abcdef.png" 'b.11112222.png'"#;
        assert_eq!(images.learn(page, &page_url), 3);
        let url = |name| images.get(name).map(Url::as_str);
        assert_eq!(
            url("icons"),
            Some("https://www.destiny.gg/assets/img/icons.0123abcd.png")
        );
        assert_eq!(url("a"), Some("https://cdn.example.org/i/a.89abcdef.png"));
        assert_eq!(
            url("b"),
            Some("https://www.destiny.gg/assets/img/b.11112222.png")
        );
    }
}
