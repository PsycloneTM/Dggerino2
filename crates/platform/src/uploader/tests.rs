// SPDX-License-Identifier: MIT
//! Port of tests/src/ImageUploader.cpp, plus local multipart and history tests.
use super::*;

fn snapshots(group: &str) -> usize {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/snapshots/ImageUploader")
        .join(group);
    let mut count = 0;
    for path in fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|s| s == "json"))
    {
        let v: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let actual = match group {
            "Import" => serde_json::to_value(Config::import(&v["input"]).unwrap()).unwrap(),
            _ => serde_json::from_value::<Config>(v["input"].clone())
                .unwrap()
                .export(),
        };
        assert_eq!(actual, v["output"], "{}", path.display());
        count += 1;
    }
    count
}

#[test]
fn import_export_integrity() {
    assert_eq!(snapshots("Import"), 10);
    assert_eq!(snapshots("Export"), 6);
}

#[test]
fn import_clears_missing_optional_settings() {
    let v=validate_import(r#"{"Version":"1","RequestURL":"https://new.example","FileFormName":"file","URL":"{response}"}"#).unwrap();
    let c = Config::import(&v).unwrap();
    assert!(c.link.is_empty() && c.headers.is_empty() && c.deletion_link.is_empty());
    for invalid in ["", "[", "[]", "{}", r#"{"Version":1}"#] {
        assert!(validate_import(invalid).is_err());
    }
    assert!(Config::import(&json!({"RequestURL":"x","URL":"{response}"})).is_none());
}

#[test]
fn object() {
    let root = json!({
        "foo": "bar",
        "baz": {
            "qox": {
                "a": 1,
                "b": "bb",
                "c": null,
                "d": true,
                "1": "one"
            }
        }
    });
    for (pattern, expected) in [
        ("foo", "bar"),
        ("something", ""),
        ("0", ""),
        ("baz", ""),
        ("baz.qox", ""),
        ("baz.something", ""),
        ("baz.qox.a", ""),
        ("baz.qox.a.b", ""),
        ("baz.qox.a.b.c", ""),
        ("baz.qox.b", "bb"),
        ("baz.qox.b.1", "bb"),
        ("baz.qox.b.a.whatever", "bb"),
        ("baz.qox.c", ""),
        ("baz.qox.c.b", ""),
        ("baz.qox.c.d.e", ""),
        ("baz.qox.d", ""),
        ("baz.qox.d.f", ""),
        ("baz.qox.1", "one"),
        ("baz.qox.1.2", "one"),
        ("baz.qox.2", ""),
        ("baz.qox.2.4", ""),
        ("baz.qox.something", ""),
        ("baz.qox.something.else", ""),
        ("baz.qox.something.else.no", ""),
    ] {
        assert_eq!(json_value(&root, pattern), expected, "{pattern}");
    }
}
#[test]
fn array() {
    let root = json!([
        "bar",
        2,
        true,
        "f",
        null,
        {
            "qox": {
                "b": "bb"
            },
            "nest": [
                ["a", "b", ["c"]],
                [42, "d"]
            ]
        },
        ["x"]
    ]);
    for (pattern, expected) in [
        ("foo", ""),
        ("-1", ""),
        ("0x0", ""),
        ("0", "bar"),
        ("0.", "bar"),
        ("0.0", "bar"),
        ("1", ""),
        ("2", ""),
        ("3", "f"),
        ("4", ""),
        ("5", ""),
        ("5.0", ""),
        ("5.qox", ""),
        ("5.qox.b", "bb"),
        ("5.qox.0", ""),
        ("5.nest", ""),
        ("5.nest.0", ""),
        ("5.nest.0.0", "a"),
        ("5.nest.0.1", "b"),
        ("5.nest.0.2", ""),
        ("5.nest.0.2.0", "c"),
        ("5.nest.0.2.0.1", "c"),
        ("5.nest.0.2.1", ""),
        ("5.nest.0.3", ""),
        ("5.nest.0.3.0", ""),
        ("5.nest.0.3.0.0", ""),
        ("5.nest.1", ""),
        ("5.nest.1.0", ""),
        ("5.nest.1.1", "d"),
        ("5.nest.1.1.0", "d"),
        ("5.nest.1.2", ""),
        ("6.0", "x"),
        ("6.zero", ""),
        ("6.-1", ""),
        ("6.+0", "x"),
        ("7", ""),
        ("7.0", ""),
        ("8", ""),
    ] {
        assert_eq!(json_value(&root, pattern), expected, "{pattern}");
    }
}
#[test]
fn basic() {
    let root = json!({
        "foo": "bar",
        "baz": {
            "qox": {
                "a": 1,
                "b": "bb",
                "c": null,
                "d": true,
                "1": "one"
            },
            "arr": [
                ["a", "b", ["c"]],
                [42, "d", "baz"],
                {
                    "a": "wow"
                }
            ]
        }
    });
    for (pattern, expected) in [
        ("a", "a"),
        ("foo", "foo"),
        ("{foo}", "bar"),
        ("foo{foo}", "foobar"),
        ("foo.{baz.qox}", "foo."),
        ("foo.{baz.qox.b}", "foo.bb"),
        ("{foo", "{foo"),
        ("foo}", "foo}"),
        ("{}", "{}"),
        ("{.}", ""),
        ("f{..}g", "fg"),
        ("{baz.qox.b}", "bb"),
        ("{baz.qox.{baz.arr.0.1}}", "}"),
        ("a{foo}b{foo}c{baz.arr.0.0}", "abarbbarca"),
        (".{foo}.{foo}.{baz.arr.0.0}.", ".bar.bar.a."),
        (
            "https://{foo}.{foo}/{baz.arr.0.0}.png",
            "https://bar.bar/a.png",
        ),
    ] {
        assert_eq!(expand(&root, pattern), expected, "{pattern}");
    }
}

#[test]
fn scalar_paths_and_links() {
    for value in [Value::Null, json!(true), json!(42), json!("my string")] {
        let expected = value.as_str().unwrap_or_default();
        for key in ["", "a", "0", "a.b", "."] {
            assert_eq!(json_value(&value, key), expected);
            let result = expand(&value, &format!("-{{{key}}}-"));
            assert_eq!(
                result,
                if key.is_empty() {
                    "-{}-".to_owned()
                } else {
                    format!("-{expected}-")
                }
            );
        }
    }
    assert_eq!(expand(&json!({"x":"{x}"}), "{x}"), "");
    let raw = NetworkResult::ok("my string", Some(200));
    assert_eq!(Config::default().links(&raw).unwrap().image, "my string");
    assert_eq!(
        Config {
            link: "-{.}-".into(),
            ..Default::default()
        }
        .links(&raw)
        .unwrap()
        .image,
        "--"
    );
}

#[test]
fn files_before_clipboard_and_png_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let gif = dir.path().join("a.GIF");
    let bmp = dir.path().join("b.bmp");
    fs::write(&gif, b"GIF89a").unwrap();
    image::DynamicImage::new_rgb8(3, 2).save(&bmp).unwrap();
    let files = Source {
        paths: vec![gif.clone(), dir.path().join("skip.txt"), bmp],
        images: vec![("image/png".into(), vec![0])],
    };
    let batch = files.prepare().unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].path, Some(gif));
    assert_eq!(batch[0].bytes, b"GIF89a");
    assert_eq!(batch[1].format, "png");
    assert_eq!(
        image::load_from_memory(&batch[1].bytes).unwrap().height(),
        2
    );
    let fallback = Source {
        paths: vec![dir.path().join("missing.jpg")],
        images: vec![
            ("image/webp".into(), vec![1]),
            ("image/jpeg".into(), vec![2]),
        ],
    };
    assert_eq!(fallback.prepare().unwrap()[0].format, "jpeg");
    assert!(Source::default().prepare().is_err());
    assert!(
        Source {
            images: vec![("image/bmp".into(), vec![])],
            ..Default::default()
        }
        .prepare()
        .is_err()
    );
}

#[test]
fn history_preserves_existing_links_and_nulls() {
    let dir = tempfile::tempdir().unwrap();
    let mut links = Links {
        image: "public".into(),
        deletion: String::new(),
    };
    links.log(dir.path(), "destiny.gg", None).unwrap();
    links.deletion = "private".into();
    links
        .log(dir.path(), "destiny.gg", Some(Path::new("a.png")))
        .unwrap();
    let path = dir.path().join("ImageUploader.json");
    let v: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 2);
    assert_eq!(
        v[0],
        json!({"imageLink":"public","deletionLink":null,"channelName":"destiny.gg","timestamp":v[0]["timestamp"].as_u64().unwrap(),"localPath":null})
    );
    assert_eq!(v[1]["deletionLink"], "private");
    assert_eq!(v[1]["localPath"], "a.png");
    fs::write(&path, "[").unwrap();
    assert!(links.log(dir.path(), "destiny.gg", None).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"[");
}

#[tokio::test]
async fn multipart_and_error_details() {
    use std::{
        io::{BufRead, BufReader, Read},
        net::TcpListener,
        time::Duration,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = Config {
        url: format!("http://{}/upload", listener.local_addr().unwrap()),
        form_field: "photo".into(),
        headers: "Authorization: local:only; Bad; X-Extra: abc".into(),
        link: "https://local/{files.0.id}".into(),
        deletion_link: "{delete}".into(),
    };
    let server = std::thread::spawn(move || {
        for (status, body) in [
            ("200 OK", r#"{"files":[{"id":"one"}],"delete":"private"}"#),
            (
                "403 Forbidden",
                r#"{"code":"123456789012345678901","error":" denied "}"#,
            ),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut input = BufReader::new(&stream);
            let mut lines = input.by_ref().lines();
            assert_eq!(lines.next().unwrap().unwrap(), "POST /upload HTTP/1.1");
            let headers: Vec<_> = lines
                .map(|l| l.unwrap())
                .take_while(|l| !l.is_empty())
                .collect();
            let field = |name: &str| headers.iter().find_map(|h| h.strip_prefix(name)).unwrap();
            assert_eq!(field("authorization: "), "local:only");
            assert_eq!(field("x-extra: "), "abc");
            let boundary = field("content-type: multipart/form-data; boundary=");
            let mut data = vec![0; field("content-length: ").parse().unwrap()];
            input.read_exact(&mut data).unwrap();
            let text = String::from_utf8_lossy(&data);
            assert!(text.starts_with(&format!("--{boundary}\r\n")));
            assert!(text.contains("name=\"photo\"; filename=\"control_v.jpeg\""));
            assert!(text.contains("Content-Type: image/jpeg"));
            assert!(text.to_ascii_lowercase().contains("content-length: 3\r\n"));
            assert!(
                data.ends_with(
                    &[
                        &b"\r\n\r\n\xff\0a"[..],
                        format!("\r\n--{boundary}--\r\n").as_bytes()
                    ]
                    .concat()
                )
            );
            write!(
                stream,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let client = NetworkClient::new_without_proxy().unwrap();
    let image = || Image {
        bytes: vec![255, 0, 97],
        format: "jpeg",
        path: Some("private-name.jpg".into()),
    };
    assert_eq!(
        config.upload(&client, image()).await.unwrap(),
        Links {
            image: "https://local/one".into(),
            deletion: "private".into()
        }
    );
    assert_eq!(
        config.upload(&client, image()).await.unwrap_err(),
        "403 - code: 12345678901234567890 - error: denied"
    );
    server.join().unwrap();
}

#[test]
fn indexed_sharex_paths_select_the_same_value_after_export() {
    for n in 0..64 {
        let path = format!("{{JSON:{{response}}|files[{n}].link}}");
        let config = Config::import(
            &json!({"RequestURL":"https://example.invalid","FileFormName":"image","URL":path}),
        )
        .unwrap();
        let root =
            json!({"files":(0..64).map(|i|json!({"link":format!("🌐/{i}")})).collect::<Vec<_>>()});
        let imported = Config::import(&config.export()).unwrap();
        assert_eq!(expand(&root, &imported.link), format!("🌐/{n}"));
    }
}

#[test]
fn supported_bodies_are_passed_through_and_svg_is_rasterized() {
    for kind in ["apng", "png", "jpeg", "gif", "webp"] {
        let data = vec![1, 2, 3, 0, 255];
        let source = Source {
            images: vec![(format!("image/{kind}"), data.clone())],
            ..Default::default()
        };
        let images = source.prepare().unwrap();
        assert_eq!(images[0].format, kind);
        assert_eq!(images[0].bytes, data);
    }
    let svg=br#"<svg width="2" height="3" xmlns="http://www.w3.org/2000/svg"><rect width="2" height="3" fill="green"/></svg>"#;
    let source = Source {
        images: vec![("image/svg+xml".into(), svg.to_vec())],
        ..Default::default()
    };
    let images = source.prepare().unwrap();
    assert_eq!(images[0].format, "png");
    assert_eq!(
        image::load_from_memory(&images[0].bytes).unwrap().height(),
        3
    );
}
