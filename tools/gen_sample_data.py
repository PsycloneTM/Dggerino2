#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Regenerate crates/chat-util/data/sample/* from src/util/SampleData.cpp.

usage: python3 tools/gen_sample_data.py <path-to-cpp-tree> [<out-dir>]

The C++ file is a list of raw string literals (R"(...)") grouped by function. This script copies
them verbatim into one-item-per-line text files so `chat-util::sample_data` can `include_str!`
them. Nothing is retyped by hand. Python 3.9+, standard library only.
"""
import re
import sys
from pathlib import Path

RAW = re.compile(r'R"\((.*?)\)"', re.S)


def body(src: str, start: str, end: str) -> str:
    """Text between the first occurrence of `start` and the next `end` after it."""
    i = src.index(start)
    j = src.index(end, i + len(start))
    return src[i + len(start):j]


def items(chunk: str) -> list[str]:
    out = RAW.findall(chunk)
    for s in out:
        assert "\n" not in s and "\r" not in s, "item spans lines: " + s[:60]
    return out


def main() -> None:
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    cpp = Path(sys.argv[1]) / "src/util/SampleData.cpp"
    out = Path(sys.argv[2]) if len(sys.argv) == 3 else Path(__file__).resolve().parent.parent / "crates/chat-util/data/sample"
    out.mkdir(parents=True, exist_ok=True)
    src = cpp.read_text(encoding="utf-8")

    def write(name: str, lines: list[str]) -> None:
        (out / name).write_text("".join(l + "\n" for l in lines), encoding="utf-8", newline="\n")
        print(f"{name}: {len(lines)} item(s)")

    # IRC message lists: `static QStringList list{ ... };` inside each function.
    for fn, name in [
        ("getSampleCheerMessages", "cheer.txt"),
        ("getSampleSubMessages", "sub.txt"),
        ("getSampleMiscMessages", "misc.txt"),
        ("getSampleEmoteTestMessages", "emote_test.txt"),
    ]:
        write(name, items(body(src, f"const QStringList &{fn}()", "return list;")))

    # Channel point rewards: two PubSub JSON blobs (one line each) and one IRC line.
    write("reward_pubsub_1.json", items(body(src, "QByteArray getSampleChannelRewardMessage()", "\n}")))
    write("reward_pubsub_2.json", items(body(src, "QByteArray getSampleChannelRewardMessage2()", "\n}")))
    write("reward_irc.txt", items(body(src, "getSampleChannelRewardIRCMessage()", "return str;")))

    # Links: three plain lists, joined with ' ' into IRC lines at runtime (see the C++ tail).
    links = body(src, "getSampleLinkMessages()", "return linkList;")
    for var, name in [
        ("validLinks", "links_valid.txt"),
        ("validButIgnoredLinks", "links_valid_but_ignored.txt"),
        ("invalidLinks", "links_invalid.txt"),
    ]:
        write(name, items(body(links, f"static QStringList {var}{{", "};")))

    # The three IRC prefixes that precede the joined links (everything before the joined text).
    tail = links[links.index("static QStringList linkList{"):]
    prefixes = items(tail)
    assert len(prefixes) == 3, prefixes
    write("links_irc_prefixes.txt", prefixes)


if __name__ == "__main__":
    main()
