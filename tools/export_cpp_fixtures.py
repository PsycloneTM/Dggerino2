#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Export the C++ compatibility fixtures (WP-003).

usage: python3 export_cpp_fixtures.py /path/to/cpp/tree --output DIR
"""
import argparse
import hashlib
import json
import re
from pathlib import Path

SNAPSHOTS = ("EventSub", "IrcMessageHandler", "Settings", "ImageUploader")


def apng(source):
    text = (source / "tests/src/ApngDecoderFixtures.inc").read_text(encoding="utf-8")
    arrays = re.findall(r"const unsigned char (\w+)\[\]\s*=\s*\{(.*?)\};", text, re.S)
    return {name: bytes(int(v, 16) for v in re.findall(r"0x[0-9a-fA-F]+", body))
            for name, body in arrays}


def dgg_frames(source):
    text = (source / "tests/src/DggFrame.cpp").read_text(encoding="utf-8")
    return [{"id": f"dgg-frame-{n:02}", "source": "DggFrame.cpp", "input": value}
            for n, value in enumerate(re.findall(r'R"\((.*?)\)"', text, re.S), 1)]


def link_cases(source):
    text = (source / "tests/src/LinkParser.cpp").read_text(encoding="utf-8")
    cases = []
    literal = r'u?"((?:[^"\\]|\\.)*)"(?:_s)?'
    tables = re.findall(r"const QList<Case> cases = \{(.*?)\n    \};", text, re.S)
    for group, table in enumerate(tables, 1):
        for row in re.findall(r"^\s*\{(.*)\},\s*$", table, re.M):
            fields = re.findall(literal, row) + ["", "", ""]
            cases.append({"protocol": fields[0], "host": fields[1],
                          "rest": fields[2], "group": str(group)})
    return cases


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def write_json(path, value):
    write(path, (json.dumps(value, indent=2, ensure_ascii=False) + "\n").encode("utf-8"))


def record(output, relative):
    data = (output / relative).read_bytes()
    return {"file": relative, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source, args.output

    snapshots, counts = [], {}
    for name in SNAPSHOTS:
        root = source / "tests/snapshots" / name
        files = sorted(root.rglob("*.json"), key=lambda p: p.relative_to(root).as_posix())
        if not files:
            raise SystemExit(f"no snapshots in {root}")
        counts[name] = len(files)
        for file in files:
            relative = f"{name}/{file.relative_to(root).as_posix()}"
            write(output / "snapshots" / relative, file.read_bytes())
            snapshots.append({"source": f"tests/snapshots/{relative}",
                              **record(output, f"snapshots/{relative}")})

    arrays, frames, links = apng(source), dgg_frames(source), link_cases(source)
    for name, data in arrays.items():
        write(output / "inline/apng" / f"{name}.bin", data)
    write_json(output / "inline/dgg-frame.json",
               {"source": "tests/src/DggFrame.cpp", "cases": frames})
    write_json(output / "inline/link-parser.json",
               {"source": "tests/src/LinkParser.cpp", "cases": links})

    inline = [f"inline/apng/{name}.bin" for name in arrays]
    inline += ["inline/dgg-frame.json", "inline/link-parser.json"]
    listed = inline + [entry["file"] for entry in snapshots]
    write_json(output / "manifest.json", {
        "format_version": 1,
        "source_tree": "Dggerino-dgg source archive supplied for the Rust port",
        "snapshot_counts": counts,
        "snapshot_file_count": len(snapshots),
        "excluded": ["tests/snapshots/PluginMessageCtor/**", "tests/snapshots/REUSE.toml"],
        "inline_vector_counts": {"apng_byte_arrays": len(arrays),
                                 "dgg_frame_inputs": len(frames),
                                 "link_parser_cases": len(links)},
        "snapshots": snapshots,
        "files": [record(output, name) for name in sorted(listed)],
    })


if __name__ == "__main__":
    main()
