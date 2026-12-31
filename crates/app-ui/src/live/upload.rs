// SPDX-License-Identifier: MIT
//! Image paste/drop and prompts (src/widgets/splits/{Split,SplitInput}.cpp,
//! src/widgets/helper/ResizingTextEdit.cpp and src/widgets/settingspages/ExternalToolsPage.cpp).
use super::{
    ChatMessage, ChatWindow, Command, Flags, Message, MessageColor, MessageElement, Saved, input,
    lists, local_time,
    pages::{
        UPLOAD_ASK, UPLOAD_DELETE, UPLOAD_ENABLED, UPLOAD_FIELD, UPLOAD_HEADERS, UPLOAD_LINK,
        UPLOAD_URL,
    },
    tables::LOG_PATH,
    update_from_task,
};
use chat_model::{
    flags::MessageFlags,
    link::{Link, LinkType},
};
use chat_net::NetworkClient;
use gpui::{
    ClipboardEntry, ClipboardItem, Context, Entity, EntityInputHandler, PromptButton, PromptLevel,
    Window,
};
use platform::uploader::{Config, Image, Links, Source, validate_import};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::Arc,
    time::Duration,
};
use tokio::sync::oneshot;

const UPLOAD_WARNING: &str = "You are uploading an image to a 3rd party service not in control of the Chatterino team. You may not be able to remove the image from the site. Are you okay with this?";

pub(super) const KEYS: [&str; 8] = [
    UPLOAD_ENABLED,
    UPLOAD_ASK,
    UPLOAD_URL,
    UPLOAD_FIELD,
    UPLOAD_HEADERS,
    UPLOAD_LINK,
    UPLOAD_DELETE,
    LOG_PATH,
];

pub(super) fn settings(saved: Option<&Saved>) -> HashMap<&'static str, Value> {
    KEYS.into_iter()
        .filter_map(|path| Some((path, saved?.settings.value(path)?)))
        .collect()
}

pub(super) struct State {
    pub(super) default_logs: Option<PathBuf>,
    // One batch for all splits and popup windows. Dropping its task releases the guard.
    active: Weak<()>,
}

impl State {
    pub(super) fn new(saved: Option<&Saved>) -> Self {
        Self {
            default_logs: saved
                .and_then(|saved| saved.themes.parent())
                .map(|p| p.join("Logs")),
            active: Weak::new(),
        }
    }
}

pub(super) struct Request {
    pub(super) config: Config,
    pub(super) image: Image,
    pub(super) reply: oneshot::Sender<Result<Links, String>>,
}

impl Request {
    pub(super) async fn send(self, client: NetworkClient) {
        let result = self.config.upload(&client, self.image).await;
        let _ = self.reply.send(result);
    }
}

pub(super) fn clipboard(item: ClipboardItem) -> Option<Source> {
    let mut source = Source::default();
    for entry in item.into_entries() {
        match entry {
            ClipboardEntry::ExternalPaths(paths) => source.paths.extend(paths.0),
            ClipboardEntry::Image(image) => source
                .images
                .push((image.format().mime_type().into(), image.bytes)),
            ClipboardEntry::String(_) => {}
        }
    }
    source.has_image().then_some(source)
}

impl ChatWindow {
    pub(super) fn upload_enabled(&self) -> bool {
        self.tables.get(UPLOAD_ENABLED) == Some(&Value::Bool(true))
    }

    fn upload_config(&self) -> Config {
        Config {
            url: self.text_value(UPLOAD_URL),
            form_field: self.text_value(UPLOAD_FIELD),
            headers: self.text_value(UPLOAD_HEADERS),
            link: self.text_value(UPLOAD_LINK),
            deletion_link: self.text_value(UPLOAD_DELETE),
        }
    }

    fn upload_logs(&self) -> Option<PathBuf> {
        let path = self.text_value(LOG_PATH);
        if path.is_empty() {
            self.uploader.default_logs.clone()
        } else {
            Some(path.into())
        }
    }

    pub(super) fn import_uploader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        let value = match validate_import(&text) {
            Ok(v) => v,
            Err(e) => {
                drop(window.prompt(
                    PromptLevel::Warning,
                    "Import Failed",
                    Some(&format!("Error validating image uploader import: {e}.")),
                    &["OK"],
                    cx,
                ));
                return;
            }
        };
        let answer = window.prompt(
            PromptLevel::Info,
            "Import Settings",
            Some("This will overwrite your current image uploader settings. Continue?"),
            &[PromptButton::ok("Yes"), PromptButton::cancel("No")],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let Some(config) = Config::import(&value) else {
                drop(cx.prompt(
                    PromptLevel::Warning,
                    "Import Failed",
                    Some("No valid image uploader settings found in the JSON."),
                    &["OK"],
                ));
                return;
            };
            let _ = update_from_task(&this, cx, |this, window, cx| {
                this.cell = None;
                for (path, text) in [
                    (UPLOAD_URL, config.url),
                    (UPLOAD_FIELD, config.form_field),
                    (UPLOAD_HEADERS, config.headers),
                    (UPLOAD_LINK, config.link),
                    (UPLOAD_DELETE, config.deletion_link),
                ] {
                    this.put(path, text.into(), cx);
                }
                this.put(UPLOAD_ENABLED, true.into(), cx);
                drop(window.prompt(
                    PromptLevel::Info,
                    "Import Successful",
                    Some("Image uploader settings have been imported successfully!"),
                    &["OK"],
                    cx,
                ));
            });
        })
        .detach();
    }

    pub(super) fn export_uploader(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(text) = serde_json::to_string_pretty(&self.upload_config().export()) {
            crate::clipboard::write(cx, ClipboardItem::new_string(text));
            drop(window.prompt(
                PromptLevel::Info,
                "Settings Exported",
                Some("Image uploader settings have been copied to clipboard as JSON."),
                &["OK"],
                cx,
            ));
        }
    }

    pub(super) fn upload_images(
        &mut self,
        input: &Entity<input::TextInput>,
        source: Source,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.upload_enabled() {
            return;
        }
        let target = input.downgrade();
        let prepared = cx
            .background_executor()
            .spawn(async move { source.prepare() });
        let ask = self.tables.get(UPLOAD_ASK) != Some(&Value::Bool(false));
        let config = self.upload_config();
        cx.spawn_in(window, async move |this, cx| {
            let images = match prepared.await {
                Ok(images) => images,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.notice(
                            &format!("An error occurred trying to process your image: {error}"),
                            cx,
                        )
                    });
                    return;
                }
            };
            let remember = if ask {
                let answer = cx
                    .prompt(
                        PromptLevel::Info,
                        "Image upload",
                        Some(UPLOAD_WARNING),
                        &[
                            PromptButton::ok("Yes"),
                            PromptButton::new("Yes, don't ask again"),
                            PromptButton::cancel("Cancel"),
                        ],
                    )
                    .await;
                match answer {
                    Ok(0) => false,
                    Ok(1) => true,
                    _ => return,
                }
            } else {
                false
            };
            let Ok(Some(_guard)) = this.update(cx, |this, cx| {
                if !this.upload_enabled()
                    || this.upload_config() != config
                    || target.upgrade().is_none()
                {
                    return None;
                }
                if remember {
                    this.put(UPLOAD_ASK, false.into(), cx);
                }
                if this.uploader.active.upgrade().is_some() {
                    this.notice("Please wait until the upload finishes.", cx);
                    return None;
                }
                let guard = Rc::new(());
                this.uploader.active = Rc::downgrade(&guard);
                this.notice("Started upload...", cx);
                Some(guard)
            }) else {
                return;
            };
            let mut images = images.into_iter();
            while let Some(image) = images.next() {
                let path = image.path.clone();
                let (reply, result) = oneshot::channel();
                let request = Box::new(Request {
                    image,
                    config: config.clone(),
                    reply,
                });
                let sent = this.update(cx, |this, cx| {
                    let Some(input) = target.upgrade() else {
                        return false;
                    };
                    if !this.chat_inputs().contains(&input)
                        || !this.upload_enabled()
                        || this.upload_config() != config
                    {
                        return false;
                    }
                    if this.typed.send(Command::Upload(request)).is_err() {
                        this.notice(
                            "An error happened while uploading your image: Upload interrupted",
                            cx,
                        );
                        return false;
                    }
                    true
                });
                if !matches!(sent, Ok(true)) {
                    return;
                }
                let links = match result.await {
                    Ok(Ok(links)) => links,
                    failed => {
                        let reason = match failed {
                            Ok(Err(reason)) => reason,
                            _ => "Upload interrupted".into(),
                        };
                        let _ = this.update(cx, |this, cx| {
                            this.notice(
                                &format!("An error happened while uploading your image: {reason}"),
                                cx,
                            )
                        });
                        return;
                    }
                };
                let remaining = images.len();
                let Some(Some(dir)) = update_from_task(&this, cx, |this, window, cx| {
                    let input = target.upgrade()?;
                    if !this.chat_inputs().contains(&input) {
                        return None;
                    }
                    input.update(cx, |edit, cx| {
                        edit.replace_text_in_range(None, &format!("{} ", links.image), window, cx)
                    });
                    this.push_message(upload_message(&links, remaining), cx);
                    Some(this.upload_logs())
                }) else {
                    return;
                };
                let delay =
                    (remaining > 0).then(|| cx.background_executor().timer(Duration::from_secs(2)));
                if let Some(dir) = dir {
                    let log = cx.background_executor().spawn(async move {
                        links
                            .log(&dir, dgg::channel::CHANNEL_NAME, path.as_deref())
                            .err()
                            .map(|_| dir.join("ImageUploader.json"))
                    });
                    if let Some(file) = log.await {
                        let _ = this.update(cx, |this, cx| {
                            this.notice(
                                &format!(
                                    "Failed to open log file with links at {}",
                                    file.display()
                                ),
                                cx,
                            )
                        });
                    }
                }
                if let Some(delay) = delay {
                    delay.await;
                }
            }
        })
        .detach();
    }
}

// src/messages/MessageBuilder.cpp: ImageUploaderResultTag. Never resolve/preview deletion links.
fn upload_message(links: &Links, remaining: usize) -> ChatMessage {
    let mut message = Message::new();
    message.timestamp_ms = jiff::Timestamp::now().as_millisecond();
    message
        .flags
        .set(MessageFlags::SYSTEM | MessageFlags::DO_NOT_TRIGGER_NOTIFICATION);
    message.elements.push(MessageElement::timestamp(
        local_time(message.timestamp_ms),
        Flags::empty(),
    ));
    let mut add = |text: &str, url: bool, space: bool| {
        message.search_text.push_str(text);
        message.message_text.push_str(text);
        let mut element = lists::text_element(
            text,
            if url {
                MessageColor::Link
            } else {
                MessageColor::System
            },
        );
        if url {
            element.set_link(Link::new(LinkType::Url, text));
        }
        element.set_trailing_space(space);
        message.elements.push(element);
    };
    add("Your image has been uploaded to", false, true);
    add(&links.image, true, !links.deletion.is_empty());
    if !links.deletion.is_empty() {
        add("(Deletion link:", false, true);
        add(&links.deletion, true, false);
        add(")", false, false);
    }
    add(".", false, true);
    if remaining > 0 {
        add(
            &format!(
                "{remaining} left. Please wait until all of them are uploaded. About {} seconds left.",
                remaining * 3
            ),
            false,
            true,
        );
    }
    Arc::new(message)
}
