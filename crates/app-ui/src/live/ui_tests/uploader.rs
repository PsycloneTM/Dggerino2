// SPDX-License-Identifier: MIT
//! GPUI events with a fake chat thread. No host connections or system clipboard access.
use super::*;
use gpui::{ClipboardItem, ExternalPaths, FileDropEvent, Image, ImageFormat};
use platform::uploader::Links;

fn image() -> ClipboardItem {
    Image::from_bytes(ImageFormat::Png, b"test".to_vec()).into()
}

fn uploads(chat: &mut Chat) -> Vec<upload::Request> {
    chat.requests()
        .into_iter()
        .filter_map(|command| match command {
            Command::Upload(request) => Some(*request),
            _ => None,
        })
        .collect()
}

fn enable(chat: &mut Chat, ask: bool, dir: &std::path::Path) {
    chat.window.update(chat.cx, |chat, cx| {
        chat.put(pages::UPLOAD_ENABLED, true.into(), cx);
        chat.put(pages::UPLOAD_ASK, ask.into(), cx);
        chat.put(
            pages::UPLOAD_URL,
            "https://example.invalid/upload".into(),
            cx,
        );
        chat.put(pages::UPLOAD_FIELD, "file".into(), cx);
        chat.put(
            tables::LOG_PATH,
            dir.to_string_lossy().to_string().into(),
            cx,
        );
    });
    chat.cx.run_until_parked();
}

fn paste(chat: &mut Chat, item: ClipboardItem) {
    chat.cx.write_to_clipboard(item);
    chat.press(if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    });
    chat.cx.run_until_parked();
}

fn answer(chat: &mut Chat, button: &str) {
    chat.cx.simulate_prompt_answer(button);
    chat.cx.run_until_parked();
}

fn drop_files(chat: &mut Chat, paths: Vec<PathBuf>) {
    let position = chat.bounds("input-row").center();
    chat.cx.simulate_event(FileDropEvent::Entered {
        position,
        paths: ExternalPaths(paths.into()),
    });
    chat.cx.simulate_event(FileDropEvent::Pending { position });
    chat.cx.simulate_event(FileDropEvent::Submit { position });
    chat.cx.run_until_parked();
}

fn result(link: &str) -> Result<Links, String> {
    Ok(Links {
        image: link.to_owned(),
        deletion: "https://private/delete".into(),
    })
}

#[gpui::test]
fn clipboard_confirmation_insertion_and_undo(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let dir = tempfile::tempdir().unwrap();
    paste(&mut chat, image());
    assert!(uploads(&mut chat).is_empty() && !chat.cx.has_pending_prompt());
    enable(&mut chat, true, dir.path());
    paste(&mut chat, "before after".to_string().into());
    assert_eq!(chat.text(), "before after");
    paste(&mut chat, image());
    assert_eq!(chat.cx.pending_prompt().unwrap().0, "Image upload");
    answer(&mut chat, "Cancel");
    assert!(uploads(&mut chat).is_empty());
    assert_eq!(chat.text(), "before after");
    chat.press("left left left left left");
    paste(&mut chat, image());
    answer(&mut chat, "Yes, don't ask again");
    let request = uploads(&mut chat).pop().unwrap();
    assert_eq!(request.config.url, "https://example.invalid/upload");
    assert_eq!(request.config.form_field, "file");
    request.reply.send(result("https://public/one")).unwrap();
    chat.cx.run_until_parked();
    assert_eq!(chat.text(), "before https://public/one after");
    chat.window.read_with(chat.cx, |chat, _| {
        let message = chat.backlog.back().unwrap();
        let urls: Vec<_> = message
            .elements
            .iter()
            .map(MessageElement::link)
            .filter(|l| l.is_url())
            .map(|l| l.value)
            .collect();
        assert_eq!(urls, ["https://public/one", "https://private/delete"]);
        assert!(message.flags.contains(
            chat_model::flags::MessageFlags::SYSTEM
                | chat_model::flags::MessageFlags::DO_NOT_TRIGGER_NOTIFICATION
        ));
    });
    chat.press(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    assert_eq!(chat.text(), "before after");
    let log: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("ImageUploader.json")).unwrap())
            .unwrap();
    assert_eq!(log[0]["deletionLink"], "https://private/delete");
    assert!(log[0]["localPath"].is_null());
    paste(&mut chat, image());
    assert!(!chat.cx.has_pending_prompt());
    assert_eq!(uploads(&mut chat).len(), 1);
}

#[gpui::test]
fn files_drop_in_order_wait_and_abort_on_failure(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<_> = ["one.gif", "skip.txt", "two.jpg", "three.webp"]
        .into_iter()
        .map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, b"test").unwrap();
            path
        })
        .collect();
    drop_files(&mut chat, paths.clone());
    assert!(uploads(&mut chat).is_empty());
    enable(&mut chat, false, dir.path());
    drop_files(&mut chat, paths.clone());
    let mut requests = uploads(&mut chat);
    assert_eq!(requests.len(), 1);
    let first = requests.pop().unwrap();
    assert_eq!(first.image.path.as_ref(), Some(&paths[0]));
    paste(&mut chat, image());
    assert!(uploads(&mut chat).is_empty());
    chat.window.read_with(chat.cx, |chat, _| {
        assert_eq!(
            chat.backlog.back().unwrap().message_text,
            "Please wait until the upload finishes."
        )
    });
    first.reply.send(result("one")).unwrap();
    chat.cx.run_until_parked();
    assert_eq!(chat.text(), "one ");
    chat.window.read_with(chat.cx, |chat, _| {
        assert!(
            chat.backlog.back().unwrap().message_text.contains(
                "2 left. Please wait until all of them are uploaded. About 6 seconds left."
            )
        )
    });
    chat.cx
        .background_executor
        .advance_clock(Duration::from_millis(1999));
    chat.cx.run_until_parked();
    assert!(uploads(&mut chat).is_empty());
    chat.cx
        .background_executor
        .advance_clock(Duration::from_millis(1));
    chat.cx.run_until_parked();
    let second = uploads(&mut chat).pop().unwrap();
    assert_eq!(second.image.path.as_ref(), Some(&paths[2]));
    second.reply.send(Err("403".into())).unwrap();
    chat.cx.run_until_parked();
    chat.cx
        .background_executor
        .advance_clock(Duration::from_secs(3));
    chat.cx.run_until_parked();
    assert!(uploads(&mut chat).is_empty());
    assert_eq!(chat.text(), "one ");
    chat.window.read_with(chat.cx, |chat, _| {
        assert_eq!(
            chat.backlog.back().unwrap().message_text,
            "An error happened while uploading your image: 403"
        )
    });
    paste(
        &mut chat,
        ClipboardItem::from(gpui::ClipboardEntry::ExternalPaths(ExternalPaths(
            paths.into(),
        ))),
    );
    assert_eq!(uploads(&mut chat).len(), 1);
}

#[gpui::test]
fn result_follows_the_original_split_and_a_closed_split_stops_the_batch(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let dir = tempfile::tempdir().unwrap();
    enable(&mut chat, true, dir.path());
    paste(&mut chat, image());
    assert!(chat.cx.has_pending_prompt(), "paste");
    answer(&mut chat, "Yes");
    let request = uploads(&mut chat).pop().unwrap();
    let switch = |chat: &mut Chat, index: usize| {
        chat.window.update(chat.cx, |chat, cx| {
            let id = chat.tabs.tabs()[index].id;
            chat.switch_tab(cx, |tabs| tabs.select(id));
        });
        chat.cx.run_until_parked();
    };
    switch(&mut chat, 1);
    request.reply.send(result("first")).unwrap();
    chat.cx.run_until_parked();
    assert_eq!(chat.text(), "");
    switch(&mut chat, 0);
    assert_eq!(chat.text(), "first ");
    let path = dir.path().join("one.png");
    std::fs::write(&path, b"test").unwrap();
    drop_files(&mut chat, vec![path.clone(), path]);
    chat.window.read_with(chat.cx, |chat, _| {
        assert!(chat.upload_enabled());
        assert_eq!(chat.tables.get(pages::UPLOAD_ASK), Some(&json!(true)));
    });
    assert!(
        chat.cx.has_pending_prompt(),
        "drop: {:?}",
        chat.window.read_with(chat.cx, |chat, _| chat
            .backlog
            .iter()
            .map(|m| m.message_text.clone())
            .collect::<Vec<_>>())
    );
    answer(&mut chat, "Yes");
    let request = uploads(&mut chat).pop().unwrap();
    chat.window.update(chat.cx, |chat, cx| chat.close_split(cx));
    chat.cx.run_until_parked();
    request.reply.send(result("closed")).unwrap();
    chat.cx.run_until_parked();
    chat.cx
        .background_executor
        .advance_clock(Duration::from_secs(3));
    chat.cx.run_until_parked();
    assert!(uploads(&mut chat).is_empty());
    let log: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("ImageUploader.json")).unwrap())
            .unwrap();
    assert_eq!(log.as_array().unwrap().len(), 1);
}

#[gpui::test]
fn import_requires_consent_and_export_uses_the_new_settings(cx: &mut TestAppContext) {
    let mut chat = open(cx, json!({}));
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/snapshots/ImageUploader/Import/piped-jsonpath.json"
    ))
    .unwrap();
    chat.cx
        .write_to_clipboard(ClipboardItem::new_string(fixture["input"].to_string()));
    let import = |chat: &mut Chat| {
        chat.cx.update(|window, cx| {
            chat.window
                .update(cx, |chat, cx| chat.import_uploader(window, cx))
        });
        chat.cx.run_until_parked();
    };
    import(&mut chat);
    answer(&mut chat, "No");
    chat.window
        .read_with(chat.cx, |chat, _| assert!(!chat.upload_enabled()));
    import(&mut chat);
    answer(&mut chat, "Yes");
    answer(&mut chat, "OK");
    chat.cx.update(|window, cx| {
        chat.window.update(cx, |chat, cx| {
            assert!(chat.upload_enabled());
            assert_eq!(
                chat.text_value(pages::UPLOAD_LINK),
                fixture["output"]["link"]
            );
            chat.export_uploader(window, cx);
        })
    });
    answer(&mut chat, "OK");
    let export: serde_json::Value =
        serde_json::from_str(&chat.cx.read_from_clipboard().unwrap().text().unwrap()).unwrap();
    assert_eq!(export["RequestURL"], fixture["input"]["RequestURL"]);
    assert_eq!(export["URL"], fixture["output"]["link"]);
}
