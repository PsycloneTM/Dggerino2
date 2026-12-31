// SPDX-License-Identifier: MIT
//! What chats show that comes from the internet: what is behind links (`setLinkInfoTooltip` of
//! `ChannelView.cpp`) and the paints of 7TV.

use std::cell::RefCell;
use std::sync::Arc;

use chat_images::{Bitmap, Image, ImagePtr, ImageSet};
use chat_util::aliases::Url;
use emote_providers::links::LinkResolver;
use emote_providers::seventv::paints::Paint;
use emote_providers::{EmoteProviders, seventv::Platform};

use crate::{images::PaintImage, painted_name::Shadows, tooltip::Line};

/// What is known about a link.
pub(crate) struct LinkTip {
    pub(crate) lines: Vec<Line>,
    /// The lines start at the left.
    pub(crate) left: bool,
    /// The page has a picture that is to be shown.
    pub(crate) picture: Option<Picture>,
}

/// A picture that may still be loading.
pub(crate) struct Picture {
    pub(crate) frame: Option<Arc<Bitmap>>,
    pub(crate) moves: bool,
}

impl Picture {
    fn of(image: &ImagePtr) -> Self {
        Self {
            frame: image.current_bitmap(),
            moves: image.animated(),
        }
    }
}

/// The settings of this.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OnlineSettings {
    /// `/links/linkInfoTooltip`.
    pub(crate) links: bool,
    /// `/appearance/thumbnailSize`, 0 for none.
    pub(crate) thumbnail_size: u32,
    /// Streamer mode hides the thumbnails.
    pub(crate) hide_thumbnails: bool,
    /// `/misc/displaySevenTVPaints`.
    pub(crate) paints: bool,
    pub(crate) shadows: Shadows,
}

/// Where chats look this up.
pub(crate) struct Online {
    pub(crate) settings: OnlineSettings,
    links: Arc<LinkResolver>,
    providers: Arc<EmoteProviders<ImageSet>>,
    /// The thumbnail shown last, which would otherwise be loaded again and again.
    thumbnail: RefCell<Option<ImagePtr>>,
    /// The pictures of paints, for the same reason.
    pictures: RefCell<Vec<(String, ImagePtr)>>,
}

/// How many pictures of paints are kept.
const PICTURES: usize = 64;

impl Online {
    pub(crate) fn new(
        settings: OnlineSettings,
        links: Arc<LinkResolver>,
        providers: Arc<EmoteProviders<ImageSet>>,
    ) -> Self {
        Self {
            settings,
            links,
            providers,
            thumbnail: RefCell::default(),
            pictures: RefCell::default(),
        }
    }

    /// What the tooltip of a link says. Asks about the link if nobody did.
    pub(crate) fn link(&self, url: &str) -> Option<LinkTip> {
        if !self.settings.links {
            return None;
        }
        self.links.resolve(url);
        let info = self.links.info(url)?;
        let (lines, left) = tip_lines(&info.tooltip);
        let picture = (self.settings.thumbnail_size > 0 && !info.thumbnail.is_empty()).then(|| {
            if self.settings.hide_thumbnails {
                return Picture::of(&crate::twitch::streamer_icon());
            }
            let address = Url::from(info.thumbnail.as_str());
            let image = Image::from_url(&address, 1.0, None);
            let picture = Picture::of(&image);
            self.thumbnail.replace(Some(image));
            picture
        });
        Some(LinkTip {
            lines,
            left,
            picture,
        })
    }

    /// Where a click on the link leads: elsewhere if it was unshortened.
    pub(crate) fn target(&self, url: &str) -> String {
        let known = self.links.info(url);
        known.map_or_else(|| url.to_owned(), |info| info.url)
    }

    /// How the name of a user looks.
    pub(crate) fn paint(&self, login: &str, kick: bool) -> Option<Arc<Paint>> {
        let shown = self.settings.paints;
        let platform = match kick {
            true => Platform::Kick,
            false => Platform::Twitch,
        };
        shown.then(|| self.providers.paint(platform, &login.to_lowercase()))?
    }

    /// The picture of a paint.
    pub(crate) fn picture(&self, url: &str) -> Picture {
        let mut pictures = self.pictures.borrow_mut();
        if let Some((_, image)) = pictures.iter().find(|(known, _)| known == url) {
            return Picture::of(image);
        }
        if pictures.len() >= PICTURES {
            pictures.remove(0);
        }
        let image = Image::from_url(&Url::from(url), 1.0, None);
        let picture = Picture::of(&image);
        pictures.push((url.to_owned(), image));
        picture
    }
}

/// The lines of a tooltip that may be HTML, as a `QLabel` shows them, and whether they start at
/// the left.
fn tip_lines(text: &str) -> (Vec<Line>, bool) {
    if !text.contains("</") && !text.contains("<br") {
        let lines = text.lines().map(|line| line.to_owned().into());
        return (lines.collect(), false);
    }
    let mut lines = vec![Line::default()];
    let mut bold: Option<usize> = None;
    let mut left = false;
    let mut rest = text;
    while !rest.is_empty() {
        let (words, tag) = match rest.split_once('<') {
            Some((words, tag)) => (words, Some(tag)),
            None => (rest, None),
        };
        if let Some(line) = lines.last_mut() {
            add_words(&mut line.text, words);
        }
        let Some((tag, after)) = tag.map(|tag| tag.split_once('>').unwrap_or((tag, ""))) else {
            break;
        };
        rest = after;
        left |= tag.contains("text-align: left") || tag.contains("text-align:left");
        let name = tag.split([' ', '/']).find(|part| !part.is_empty());
        let closes = tag.starts_with('/');
        let is_bold = bold.is_some();
        let Some(line) = lines.last_mut() else {
            break;
        };
        match name.unwrap_or_default().to_lowercase().as_str() {
            "b" | "strong" if !closes => bold = bold.or(Some(line.text.len())),
            "b" | "strong" => {
                let start = bold.take().unwrap_or(line.text.len());
                line.bold.push(start..line.text.len());
            }
            name @ ("br" | "div" | "p") if name == "br" || !line.text.is_empty() => {
                if let Some(start) = bold {
                    line.bold.push(start..line.text.len());
                }
                bold = is_bold.then_some(0);
                lines.push(Line::default());
            }
            _ => {}
        }
    }
    if lines.last().is_some_and(|line| line.text.trim().is_empty()) {
        lines.pop();
    }
    (lines, left)
}

/// Adds text of HTML: any white space is one space, and none at the start of a line.
fn add_words(line: &mut String, words: &str) {
    let decoded = words
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", "\u{a0}")
        // Last, so that an escaped entity stays text.
        .replace("&amp;", "&");
    for letter in decoded.chars() {
        if !letter.is_ascii_whitespace() {
            line.push(letter);
        } else if !line.is_empty() && !line.ends_with(' ') {
            line.push(' ');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_lines() {
        let (lines, left) = tip_lines(
            "<div style=\"text-align: left;\">\n<b>A &amp; B</b>\n<br><b>Views:</b> 5 &lt;3\n</div>",
        );
        assert!(left);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text.trim_end(), "A & B");
        assert_eq!(lines[0].bold.first(), Some(&(0..5)));
        assert_eq!(lines[1].text.trim_end(), "Views: 5 <3");
        assert_eq!(lines[1].bold.first(), Some(&(0..6)));
    }

    #[test]
    fn plain_text_stays_as_it_is() {
        let (lines, left) = tip_lines("1 < 2 &amp;\nLoading...");
        assert!(!left);
        assert_eq!(
            lines,
            ["1 < 2 &amp;", "Loading..."].map(|line| line.to_owned().into())
        );
    }
}
