// SPDX-License-Identifier: MIT
//! Regression tests for the link parser. Source behavior: `src/common/LinkParser.cpp`.

use chat_util::link_parser::parse;

#[test]
fn accepts_valid_ports() {
    for input in [
        "example.com:0",
        "example.com:80",
        "example.com:65535",
        "example.com:8080/path",
        "https://example.com:443/path?query=value#section",
    ] {
        assert!(parse(input).is_some(), "expected {input:?} to parse");
    }
}

#[test]
fn rejects_malformed_ports() {
    for input in [
        "example.com:/path",
        "example.com:?query",
        "example.com:123456",
        "example.com:12345garbage",
        "example.com:80garbage/path",
        "example.com:65536",
    ] {
        assert!(parse(input).is_none(), "expected {input:?} to be rejected");
    }
}

#[test]
fn preserves_port_and_path_in_parsed_rest() {
    let parsed = parse("https://example.com:8443/a/b?x=1#top").expect("valid link");
    assert_eq!(parsed.protocol, "https://");
    assert_eq!(parsed.host, "example.com");
    assert_eq!(parsed.rest, ":8443/a/b?x=1#top");
}

/// Every valid case of the C++ test, wrapped in the same prefixes and suffixes as its
/// `Case::check`.
#[test]
fn matches_every_cpp_link_case() {
    const PREFIXES: [&str; 10] = ["", "_", "__", "<", "<<", "<_<", "(((", "<*_~(", "**", "~~"];
    const SUFFIXES: [&str; 18] = [
        "", ">", "?", "!", ".", ",", ":", "*", "~", ">>", "?!.", "~~,*!?", "**", ").", "),", ",)",
        ")),.", ")?",
    ];
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/inline/link-parser.json"))
            .expect("fixture is JSON");
    let cases = fixture["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 70);
    for case in cases {
        let field = |name: &str| case[name].as_str().expect("string field");
        let (protocol, host, rest) = (field("protocol"), field("host"), field("rest"));
        let link = format!("{protocol}{host}{rest}");
        for prefix in PREFIXES {
            for suffix in SUFFIXES {
                let input = format!("{prefix}{link}{suffix}");
                let parsed = parse(&input).expect(&input);
                assert_eq!(
                    (parsed.protocol, parsed.host, parsed.rest),
                    (protocol, host, rest),
                    "{input:?}"
                );
                assert_eq!(parsed.prefix(&input), prefix, "{input:?}");
                assert_eq!(parsed.suffix(&input), suffix, "{input:?}");
                assert_eq!(parsed.has_prefix(), !prefix.is_empty(), "{input:?}");
                assert_eq!(parsed.has_suffix(&input), !suffix.is_empty(), "{input:?}");
            }
        }
    }
}
