#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Generate PARITY.md and the changelog traceability files.

usage: python3 gen_parity.py RUST_PORT_PLAN.md /path/to/cpp/tree [--output-dir DIR] [--check]

PARITY.md is Appendices B-F of the plan. In the traceability CSV, the source columns come from
the C++ tree. The triage columns (candidate owner, reason, confidence, review status) are kept
from the existing CSV; rows it doesn't know start as NEEDS-REVIEW.
"""
import argparse
import collections
import csv
import io
import re
import sys
from pathlib import Path

HEADER = """# Rust port parity inventory

<!-- Generated from sections 13 and Appendices B–F of docs/RUST_PORT_PLAN.md.
     Regenerate with: python3 tools/gen_parity.py docs/RUST_PORT_PLAN.md <frozen C++ tree> -->

"""
SOURCE = ("id", "source", "line", "section", "kind", "summary", "issue_refs", "commit_refs")
TRIAGE = ("candidate_wp", "mapping_reason", "confidence", "review_status")
NEW_ROW = ("NEEDS-REVIEW", "No reliable keyword mapping; assign to an existing parity row or create one",
           "low", "UNREVIEWED")
README_SECTION = "Features of Chatterino DGG"


def parity(plan):
    start, end = plan.index("\n## Appendix B"), plan.index("\n## Appendix G")
    body = plan[start + 1:end].rstrip()
    return HEADER + body.removesuffix("---").rstrip() + "\n"


def entries(root):
    for name in ("CHANGELOG.md", "CHANGELOG.c7.md", "README.md"):
        section, number = "", 0
        text = (root / name).read_text(encoding="utf-8")
        for line_number, line in enumerate(text.split("\n"), 1):
            heading = re.match(r"##+ (.*)", line)
            if heading:
                section = heading[1].strip()
                continue
            bullet = re.match(r"- (.*)", line)
            if not bullet or (name == "README.md" and section != README_SECTION):
                continue
            summary = bullet[1].strip()
            # As in the committed data: a changelog entry without a "Kind:" prefix is also
            # labelled README-CLAIM, and any 7-40 digit/hex word counts as a commit reference.
            kind = "README-CLAIM"
            if name != "README.md":
                prefix = re.match(r"([\w()/ ]+?): (.*)", summary)
                if prefix:
                    kind, summary = prefix[1], prefix[2]
            number += 1
            yield {
                "id": f"{name}:{number:04}", "source": name, "line": str(line_number),
                "section": section, "kind": kind, "summary": summary,
                "issue_refs": ";".join(re.findall(r"#(\d+)", summary)),
                "commit_refs": ";".join(re.findall(r"\b(?=[0-9a-f]*\d)[0-9a-f]{7,40}\b", summary)),
            }

def traceability(root, existing):
    by_text = {}
    if existing.exists():
        with existing.open(encoding="utf-8", newline="") as file:
            for row in csv.DictReader(file):
                by_text.setdefault((row["source"], row["summary"]), []).append(row)
    rows = []
    for row in entries(root):
        # matched by text, not ID: IDs move when an entry is added above
        old = by_text.get((row["source"], row["summary"]))
        kept = old.pop(0) if old else dict(zip(TRIAGE, NEW_ROW))
        rows.append({**row, **{key: kept[key] for key in TRIAGE}})
    return rows


def as_csv(rows):
    out = io.StringIO()
    writer = csv.DictWriter(out, SOURCE + TRIAGE, lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
    return out.getvalue()


def summary(rows):
    claims = sum(row["source"] == "README.md" for row in rows)
    statuses = dict(collections.Counter(row["review_status"] for row in rows))
    owners = collections.Counter(row["candidate_wp"] for row in rows)
    table = "\n".join(f"| `{owner}` | {count} |"
                      for owner, count in sorted(owners.items(), key=lambda o: (-o[1], o[0])))
    return f"""# Changelog and README claim traceability

<!-- Generated from the frozen C++ source tree by tools/gen_parity.py. -->

- Changelog entries indexed: **{len(rows) - claims}**.
- DGG README claims indexed: **{claims}**.
- Total traceability rows: **{len(rows)}**.
- Review status totals: {statuses}.
- Candidate owners are triage suggestions, not an assertion of completed Rust parity.
- Plugin/Lua changelog entries are marked `OUT-OF-SCOPE` in accordance with plan section 1.2.

## Candidate mapping totals

| Candidate owner | Rows |
|---|---:|
{table}

## Review instructions

1. Review low-confidence and `NEEDS-REVIEW` rows first.
2. Confirm each candidate against the source change and the relevant row in `PARITY.md`.
3. `AGENT-REVIEWED` means an agent chose the owner from the entry text alone; a person signs it off. Owner `NONE` means there is no behaviour to port.
4. Change `review_status` to `REVIEWED`, `OUT-OF-SCOPE`, or `DUPLICATE` in this CSV; regeneration preserves decisions by source file and entry text. New or reworded rows start `UNREVIEWED`.
5. A row is not considered ported merely because it has an owner. The owning WP must implement it and update its parity row.

The CSV is the machine-readable review queue and preserves the source section and line for each entry. Re-check rows if their source summary or candidate owner changes.
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("source", type=Path)
    parser.add_argument("--output-dir", type=Path, default=Path("docs/rust-port"))
    parser.add_argument("--check", action="store_true", help="fail if a file is out of date")
    args = parser.parse_args()
    out = args.output_dir
    rows = traceability(args.source, out / "CHANGELOG_TRACEABILITY.csv")
    generated = {
        "PARITY.md": parity(args.plan.read_text(encoding="utf-8")),
        "CHANGELOG_TRACEABILITY.csv": as_csv(rows),
        "CHANGELOG_TRACEABILITY.md": summary(rows),
    }
    stale = []
    for name, text in generated.items():
        path = out / name
        if args.check:
            if not path.exists() or path.read_bytes() != text.encode("utf-8"):
                stale.append(name)
        else:
            path.write_bytes(text.encode("utf-8"))
    if stale:
        sys.exit("out of date: " + ", ".join(stale))


if __name__ == "__main__":
    main()
