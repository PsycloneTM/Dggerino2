// SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
// SPDX-License-Identifier: MIT
use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};

fn emote_css_parse(c: &mut Criterion) {
    let css = r#"
        .emote.BOGGED { width: 28px; height: 28px; background-size: 112px 28px; }
        .emote.GIGACHAD { animation: pulse 500ms ease-in-out infinite alternate; }
        @keyframes pulse {
            0% { transform: scale(1); opacity: 0.8; }
            50% { transform: scale(1.15); opacity: 1; }
            100% { transform: scale(1); opacity: 0.8; }
        }
        .emote.BOGGED::before { content: ""; position: absolute; opacity: 0.25; }
    "#;

    c.bench_function("emote_css/parse_small_stylesheet", |b| {
        b.iter(|| emote_css::DggEmoteCss::parse(black_box(css)))
    });
}

fn chat_util_helpers(c: &mut Criterion) {
    c.bench_function("chat_util/fuzzy_to_float", |b| {
        b.iter(|| chat_util::fuzzy::fuzzy_to_float(black_box("viewer-count: 12345.67k"), 0.0))
    });

    c.bench_function("chat_util/link_parse", |b| {
        b.iter(|| {
            chat_util::link_parser::parse(black_box(
                "See https://www.destiny.gg/bigscreen#chat for the live chat",
            ))
        })
    });
}

criterion_group!(benches, emote_css_parse, chat_util_helpers);
criterion_main!(benches);
