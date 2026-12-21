#!/usr/bin/env python3
"""Coverage checker for RUST_PORT_PLAN.md.

usage: python3 check_port_coverage.py RUST_PORT_PLAN.md /path/to/cpp/tree

Fails (exit 1) when:
  * a file in the tree matches no Appendix A rule, or a rule matches nothing
  * a rule names a WP that is not in the plan's WP tables, or an unknown crate
  * the C++ declares a setting / command / hotkey action / test that the
    Appendix B-F tables do not list (or the tables list something that is gone)
"""
import re, sys, os, glob, collections

def expand(g):
    m = re.search(r'\{([^{}]*)\}', g)
    if not m: return [g]
    return [x for alt in m.group(1).split(',') for x in expand(g[:m.start()] + alt + g[m.end():])]

def rx(g):
    parts = []
    for e in expand(g):
        parts.append(re.escape(e).replace(r'\*\*', '\0').replace(r'\*', '[^/]*').replace('\0', '.*'))
    return re.compile('^(?:' + '|'.join(parts) + ')$')

def between(md, name):
    m = re.search(r'<!-- %s:start -->(.*?)<!-- %s:end -->' % (name, name), md, re.S)
    if not m: sys.exit('missing marker block: ' + name)
    return [[c.strip() for c in l.strip().strip('|').split('|')] for l in m.group(1).splitlines()
            if l.startswith('|') and not l.startswith('|---') and not l.startswith('| #') and not l.startswith('| Glob') and not l.startswith('| Event') and not l.startswith('| C++ test')]

def tree(root):
    out = []
    for d, _, fs in os.walk(root):
        for f in fs:
            out.append(os.path.relpath(os.path.join(d, f), root).replace(os.sep, '/'))
    return sorted(out)

def extract(root):
    r = lambda p: open(os.path.join(root, p), errors='ignore').read()
    t = r('src/singletons/Settings.hpp')
    pat = re.compile(r'^[ \t]*((?:[A-Za-z_][\w:]*)(?:<[^;{}]*?>)?)\s+(\w+)\s*(?:=\s*)?\{\s*"(/[^"]*)"', re.M)
    settings = {m.group(3) for m in pat.finditer(t) if 'Setting' in m.group(1)}
    commands = set(re.findall(r'registerCommand\(\s*"(/[^"]+)"', r('src/controllers/commands/CommandController.cpp')))
    h = r('src/controllers/hotkeys/ActionNames.hpp')
    hot, cat = set(), None
    for m in re.finditer(r'\{HotkeyCategory::(\w+),|^\s*\{"([\w-]+)",\s*\n?\s*ActionDefinition', h, re.M):
        if m.group(1): cat = m.group(1)
        else: hot.add((cat, m.group(2)))
    tests = collections.Counter()
    for f in glob.glob(os.path.join(root, 'tests/src/**/*.cpp'), recursive=True):
        n = len(re.findall(r'^\s*(?:TEST|TEST_F|TEST_P)\(\s*\w+\s*,\s*\w+', open(f, errors='ignore').read(), re.M))
        if n: tests[os.path.relpath(f, root).replace(os.sep, '/')] = n
    events = set(re.findall(r'\{"([A-Z_]+)"_L1,\s*(?:&\w+::\w+|nullptr)', r('src/providers/dgg/DggChatServer.cpp')))
    return settings, commands, hot, tests, events

def main(md_path, root):
    md = open(md_path, encoding='utf-8').read()
    errs = []
    wps = set(re.findall(r'\|\s*(WP-\d{3})\s*\|', md.split('## 13.')[0]))
    layout = re.search(r'crates/[^\n]*\n(.*?)\n  fixtures/', md, re.S)
    crates = set(re.findall(r'^\s{4}([\w-]+)/', layout.group(1), re.M)) if layout else set()
    crates |= {'twitch-irc', 'twitch-helix', 'twitch-eventsub', 'twitch-pubsub', 'twitch-chat', 'fixtures', 'app', '-'}
    # ---- A: file ownership
    rules = []
    for g, crate, wp, disp, n, note in between(md, 'coverage-rules'):
        g = g.strip('`')
        if wp != '-' and wp not in wps: errs.append('rule %s: unknown %s' % (g, wp))
        if crate not in crates: errs.append('rule %s: unknown crate %s' % (g, crate))
        rules.append((rx(g), g))
    files = tree(root)
    hit = collections.Counter(); unmapped = []
    for f in files:
        for i, (r, g) in enumerate(rules):
            if r.match(f): hit[i] += 1; break
        else: unmapped.append(f)
    errs += ['UNMAPPED FILE: ' + f for f in unmapped]
    errs += ['STALE RULE (matches nothing): ' + g for i, (r, g) in enumerate(rules) if not hit[i]]
    # ---- B-F: feature inventories
    settings, commands, hot, tests, events = extract(root)
    def cmp(kind, have, want):
        errs.extend('%s in C++ but missing from table: %s' % (kind, x) for x in sorted(map(str, have - want)))
        errs.extend('%s in table but gone from C++: %s' % (kind, x) for x in sorted(map(str, want - have)))
    cmp('setting', settings, {row[2].strip('`') for row in between(md, 'settings')})
    cmp('command', commands, {row[1].strip('`') for row in between(md, 'commands')})
    cmp('hotkey', hot, {(row[1], row[2].strip('`')) for row in between(md, 'hotkeys')})
    cmp('dgg event', events, {row[0].strip('`') for row in between(md, 'dgg-events')})
    want_tests = {row[0].strip('`'): int(row[1]) for row in between(md, 'tests')}
    for f in sorted(set(tests) | set(want_tests)):
        if tests.get(f, 0) != want_tests.get(f, 0):
            errs.append('test count differs for %s: C++ %d, table %d' % (f, tests.get(f, 0), want_tests.get(f, 0)))
    print('files: %d  unmapped: %d  rules: %d  settings: %d  commands: %d  hotkeys: %d  test cases: %d' %
          (len(files), len(unmapped), len(rules), len(settings), len(commands), len(hot), sum(tests.values())))
    for e in errs: print('ERROR:', e)
    sys.exit(1 if errs else 0)

if __name__ == '__main__':
    if len(sys.argv) != 3: sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
