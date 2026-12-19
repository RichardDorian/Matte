#!/usr/bin/env python3
"""Matte's translation catalogues (docs/i18n-plan.md).

  tools/i18n.py extract      read the text marked in src/ (tr!, trn!, tr_noop! in
                             Rust, @tr in Slint) into po/matte.pot, and merge it
                             into every po/<language>.po
  tools/i18n.py check        fail if po/matte.pot or a catalogue is out of date
                             with the code (just test runs it)
  tools/i18n.py new LANG     start po/LANG.po from the template
  tools/i18n.py stats        how much of each language is translated
  tools/i18n.py untranslated LANG
                             the entries LANG has no translation for, as .po

No gettext tools needed: the catalogues are written here, one line per string,
so a diff shows what changed.
"""

import argparse
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src"
PO = ROOT / "po"
POT = PO / "matte.pot"

# Not scanned: build trees, and matte-i18n itself (its tests and examples
# aren't text anyone reads).
SKIP_DIRS = {"target", "lib/i18n"}

# Plural-Forms of the languages `new` knows (gettext's own table).
PLURALS = {
    "en": "nplurals=2; plural=(n != 1);",
    "fr": "nplurals=2; plural=(n > 1);",
    "pt-BR": "nplurals=2; plural=(n > 1);",
    "de": "nplurals=2; plural=(n != 1);",
    "es": "nplurals=2; plural=(n != 1);",
    "it": "nplurals=2; plural=(n != 1);",
    "nl": "nplurals=2; plural=(n != 1);",
    "pt": "nplurals=2; plural=(n != 1);",
    "sv": "nplurals=2; plural=(n != 1);",
    "da": "nplurals=2; plural=(n != 1);",
    "nb": "nplurals=2; plural=(n != 1);",
    "fi": "nplurals=2; plural=(n != 1);",
    "el": "nplurals=2; plural=(n != 1);",
    "tr": "nplurals=2; plural=(n != 1);",
    "pl": "nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);",
    "cs": "nplurals=3; plural=(n==1) ? 0 : (n>=2 && n<=4) ? 1 : 2;",
    "ru": "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);",
    "uk": "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);",
    "ja": "nplurals=1; plural=0;",
    "ko": "nplurals=1; plural=0;",
    "zh-CN": "nplurals=1; plural=0;",
    "zh-TW": "nplurals=1; plural=0;",
}


# --- Reading the code -------------------------------------------------------

class Entry:
    """A text to translate: (context, text, plural) and where it is."""

    def __init__(self, ctx, msgid, plural):
        self.ctx = ctx
        self.msgid = msgid
        self.plural = plural
        self.refs = []
        # From a catalogue: the translation (one form, or one per plural).
        self.msgstr = ""
        self.msgstr_plural = []
        self.flags = []
        self.comments = []

    @property
    def key(self):
        return (self.ctx, self.msgid)


ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}


def read_string(text, i):
    """The Rust/Slint string literal starting at text[i] ('"'): (value, end)."""
    assert text[i] == '"'
    i += 1
    out = []
    while i < len(text):
        c = text[i]
        if c == '"':
            return "".join(out), i + 1
        if c == "\\":
            n = text[i + 1]
            if n in ESCAPES:
                out.append(ESCAPES[n])
                i += 2
            elif n == "u" and text[i + 2] == "{":
                end = text.index("}", i)
                out.append(chr(int(text[i + 3 : end], 16)))
                i = end + 1
            elif n == "\n":
                # Rust's line continuation: the newline and the indent go.
                i += 2
                while i < len(text) and text[i] in " \t\n":
                    i += 1
            else:
                out.append(n)
                i += 2
            continue
        out.append(c)
        i += 1
    raise ValueError("unterminated string")


def skip_space(text, i):
    while i < len(text) and text[i] in " \t\r\n":
        i += 1
    return i


def read_call(text, i, plural):
    """The literals of a call whose '(' is at text[i-1]: (ctx, msgid, plural)."""
    i = skip_space(text, i)
    if text[i] != '"':
        return None
    first, i = read_string(text, i)
    i = skip_space(text, i)
    ctx = ""
    if text.startswith("=>", i):
        i = skip_space(text, i + 2)
        if text[i] != '"':
            return None
        ctx = first
        first, i = read_string(text, i)
        i = skip_space(text, i)
    many = ""
    if text[i] == "|":
        i = skip_space(text, i + 1)
        if text[i] != '"':
            return None
        many, _ = read_string(text, i)
    elif plural:
        return None
    return ctx, first, many


MARKERS = {
    ".rs": [("tr!(", False), ("trn!(", True), ("tr_noop!(", False)],
    ".slint": [("@tr(", None)],
}


def scan(path, rel, found, problems):
    """Add the marked text of one file to `found` (key -> Entry)."""
    text = path.read_text(encoding="utf-8")
    markers = MARKERS[path.suffix]
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        # Comments and literals: nothing marked inside them counts.
        if text.startswith("//", i):
            i = text.find("\n", i)
            i = n if i < 0 else i
            continue
        if text.startswith("/*", i):
            end = text.find("*/", i + 2)
            i = n if end < 0 else end + 2
            continue
        if c == '"':
            try:
                _, i = read_string(text, i)
            except (ValueError, IndexError):
                i += 1
            continue
        if c == "'" and path.suffix == ".rs":
            # A char literal ('x', '\n', '"'), or a lifetime ('a).
            if text.startswith("\\", i + 1):
                end = text.find("'", i + 2)
                i = n if end < 0 else end + 1
            elif i + 2 < n and text[i + 2] == "'":
                i += 3
            else:
                i += 1
            continue
        if c == "r" and path.suffix == ".rs" and re.match(r'r#*"', text[i : i + 8]):
            if i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"):
                hashes = len(re.match(r"r(#*)", text[i:]).group(1))
                end = text.find('"' + "#" * hashes, i + 2 + hashes)
                i = n if end < 0 else end + 1 + hashes
                continue
        for marker, is_plural in markers:
            if not text.startswith(marker, i):
                continue
            if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
                continue
            line = text.count("\n", 0, i) + 1
            try:
                call = read_call(text, i + len(marker), bool(is_plural))
            except (ValueError, IndexError):
                call = None
            if call is None:
                problems.append(f"{rel}:{line}: {marker} without a literal text")
                break
            ctx, msgid, many = call
            key = (ctx, msgid)
            e = found.get(key)
            if e is None:
                e = found[key] = Entry(ctx, msgid, many)
            elif many and e.plural and e.plural != many:
                problems.append(f"{rel}:{line}: {msgid!r} has two plurals")
            e.plural = e.plural or many
            # The file only: a line number would make every edit above the
            # text an out-of-date catalogue.
            if rel not in e.refs:
                e.refs.append(rel)
            break
        i += 1


def extract():
    found, problems = {}, []
    files = []
    for dirpath, dirnames, filenames in os.walk(SRC):
        rel_dir = os.path.relpath(dirpath, SRC)
        dirnames[:] = sorted(
            d for d in dirnames
            if d not in SKIP_DIRS and os.path.join(rel_dir, d).lstrip("./") not in SKIP_DIRS
        )
        for f in sorted(filenames):
            if f.endswith((".rs", ".slint")):
                files.append(Path(dirpath) / f)
    for path in files:
        scan(path, path.relative_to(ROOT).as_posix(), found, problems)
    return list(found.values()), problems


# --- Catalogues -------------------------------------------------------------

def quote(s):
    s = (s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
         .replace("\t", "\\t").replace("\r", "\\r"))
    return f'"{s}"'


def unquote(s):
    s = s.strip()
    assert s.startswith('"') and s.endswith('"'), s
    value, _ = read_string(s, 0)
    return value


def parse_po(path):
    """(header text, [Entry]) of a catalogue. Obsolete entries are left out."""
    header, entries = "", []
    cur, field = None, None
    flags, comments = [], []

    def finish():
        nonlocal cur, header
        if cur is None:
            return
        if cur.msgid == "" and cur.ctx == "":
            header = cur.msgstr
        else:
            entries.append(cur)
        cur = None

    fields = {}
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line:
            continue
        if line.startswith("#~"):
            continue
        if line.startswith("#,"):
            finish()
            flags += [f.strip() for f in line[2:].split(",") if f.strip()]
            continue
        if line.startswith("#:"):
            finish()
            continue
        if line.startswith("#"):
            finish()
            if line.startswith("# ") or line == "#":
                comments.append(line[2:])
            continue
        m = re.match(r"(msgctxt|msgid_plural|msgid|msgstr(?:\[(\d+)\])?)\s+(.*)", line)
        if m:
            name, index, value = m.group(1), m.group(2), m.group(3)
            # An entry starts at its msgctxt, or at its msgid if it has none.
            if name == "msgctxt" or (name == "msgid" and (cur is None or "msgid" in fields)):
                finish()
                fields = {}
                cur = Entry("", "", "")
                cur.flags, cur.comments = flags, comments
                flags, comments = [], []
            field = (name, int(index) if index is not None else None)
            fields[name if index is None else "msgstr[]"] = True
            set_field(cur, field, unquote(value), append=False)
            continue
        if line.startswith('"'):
            set_field(cur, field, unquote(line), append=True)
            continue
        raise ValueError(f"{path}: can't read {raw!r}")
    finish()
    return header, entries


def set_field(e, field, value, append):
    name, index = field
    if name == "msgctxt":
        e.ctx = e.ctx + value if append else value
    elif name == "msgid":
        e.msgid = e.msgid + value if append else value
    elif name == "msgid_plural":
        e.plural = e.plural + value if append else value
    elif name == "msgstr" and index is None:
        e.msgstr = e.msgstr + value if append else value
    else:
        while len(e.msgstr_plural) <= index:
            e.msgstr_plural.append("")
        if append:
            e.msgstr_plural[index] += value
        else:
            e.msgstr_plural[index] = value


def header_field(header, key):
    for line in header.split("\n"):
        if line.lower().startswith(key.lower() + ":"):
            return line.split(":", 1)[1].strip()
    return None


def nplurals(header):
    m = re.search(r"nplurals\s*=\s*(\d+)", header_field(header, "Plural-Forms") or "")
    return int(m.group(1)) if m else 2


def render(header, entries, template, obsolete=()):
    out = ['msgid ""', 'msgstr ""']
    for line in header.split("\n"):
        if line:
            out.append(quote(line + "\n"))
    count = nplurals(header)
    for e in entries:
        out.append("")
        for c in e.comments:
            out.append(f"# {c}".rstrip())
        for ref in e.refs:
            out.append(f"#: {ref}")
        if e.flags:
            out.append("#, " + ", ".join(e.flags))
        if e.ctx:
            out.append(f"msgctxt {quote(e.ctx)}")
        out.append(f"msgid {quote(e.msgid)}")
        if e.plural:
            out.append(f"msgid_plural {quote(e.plural)}")
            forms = [] if template else e.msgstr_plural
            for k in range(2 if template else count):
                value = forms[k] if k < len(forms) else ""
                out.append(f"msgstr[{k}] {quote(value)}")
        else:
            out.append(f"msgstr {quote('' if template else e.msgstr)}")
    for e in obsolete:
        # Kept, commented out: the text may come back.
        out.append("")
        if e.ctx:
            out.append(f"#~ msgctxt {quote(e.ctx)}")
        out.append(f"#~ msgid {quote(e.msgid)}")
        if e.plural:
            out.append(f"#~ msgid_plural {quote(e.plural)}")
            for k, v in enumerate(e.msgstr_plural):
                out.append(f"#~ msgstr[{k}] {quote(v)}")
        else:
            out.append(f"#~ msgstr {quote(e.msgstr)}")
    return "\n".join(out) + "\n"


POT_HEADER = (
    "Project-Id-Version: Matte\n"
    "MIME-Version: 1.0\n"
    "Content-Type: text/plain; charset=UTF-8\n"
    "Content-Transfer-Encoding: 8bit\n"
    "Plural-Forms: nplurals=2; plural=(n != 1);"
)


def translated(e):
    if "fuzzy" in e.flags:
        return False
    if e.plural:
        return bool(e.msgstr_plural) and all(e.msgstr_plural)
    return bool(e.msgstr)


def merge(template, path):
    """`path`'s catalogue with the template's entries: what it has kept,
    the new ones empty, the gone ones kept at the end as obsolete if they
    were translated (a text may come back)."""
    header, old = parse_po(path)
    by_key = {e.key: e for e in old}
    merged = []
    for t in template:
        e = Entry(t.ctx, t.msgid, t.plural)
        e.refs = t.refs
        o = by_key.pop(t.key, None)
        if o is not None:
            e.msgstr, e.msgstr_plural = o.msgstr, o.msgstr_plural
            e.flags, e.comments = o.flags, o.comments
            # A text that became plural (or stopped being) is to be checked.
            if bool(o.plural) != bool(t.plural) and "fuzzy" not in e.flags:
                e.flags = e.flags + ["fuzzy"]
        merged.append(e)
    gone = [o for o in by_key.values() if translated(o)]
    return render(header, merged, False, gone)


def catalogues():
    return sorted(p for p in PO.glob("*.po"))


def outputs():
    """{path: text} of the template and every catalogue as the code has them."""
    entries, problems = extract()
    out = {POT: render(POT_HEADER, entries, True)}
    for path in catalogues():
        out[path] = merge(entries, path)
    return out, problems


def cmd_extract(_):
    out, problems = outputs()
    for p in problems:
        print(p, file=sys.stderr)
    PO.mkdir(exist_ok=True)
    for path, text in out.items():
        if not path.exists() or path.read_text(encoding="utf-8") != text:
            path.write_text(text, encoding="utf-8")
            print(f"wrote {path.relative_to(ROOT)}")
    return 1 if problems else 0


def cmd_check(_):
    out, problems = outputs()
    for p in problems:
        print(p, file=sys.stderr)
    stale = [p for p, text in out.items()
             if not p.exists() or p.read_text(encoding="utf-8") != text]
    for p in stale:
        print(f"{p.relative_to(ROOT)} is out of date: run `just i18n`", file=sys.stderr)
    return 1 if stale or problems else 0


def cmd_new(args):
    lang = args.language
    path = PO / f"{lang}.po"
    if path.exists():
        print(f"{path.relative_to(ROOT)} exists", file=sys.stderr)
        return 1
    plural = PLURALS.get(lang) or PLURALS.get(lang.split("-")[0])
    if plural is None:
        print(f"no plural rule known for {lang}: add it to PLURALS", file=sys.stderr)
        return 1
    header = (
        "Project-Id-Version: Matte\n"
        f"Language: {lang}\n"
        "MIME-Version: 1.0\n"
        "Content-Type: text/plain; charset=UTF-8\n"
        "Content-Transfer-Encoding: 8bit\n"
        f"Plural-Forms: {plural}"
    )
    path.write_text(render(header, [], False), encoding="utf-8")
    return cmd_extract(args)


def cmd_stats(_):
    total = len(parse_po(POT)[1]) if POT.exists() else 0
    for path in catalogues():
        _, entries = parse_po(path)
        done = sum(1 for e in entries if translated(e))
        fuzzy = sum(1 for e in entries if "fuzzy" in e.flags)
        pct = 100 * done // total if total else 100
        print(f"{path.stem:8} {done:5}/{total} {pct:3}%  {fuzzy} fuzzy")
    return 0


def cmd_untranslated(args):
    path = PO / f"{args.language}.po"
    header, entries = parse_po(path)
    todo = [e for e in entries if not translated(e)]
    sys.stdout.write(render(header, todo, False))
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("extract", help="update po/matte.pot and the catalogues")
    sub.add_parser("check", help="fail if they are out of date")
    p = sub.add_parser("new", help="start a language's catalogue")
    p.add_argument("language", help="a BCP 47 tag: fr, pt-BR")
    sub.add_parser("stats", help="how much is translated")
    p = sub.add_parser("untranslated", help="what a language lacks, as .po")
    p.add_argument("language")
    args = ap.parse_args()
    return {
        "extract": cmd_extract,
        "check": cmd_check,
        "new": cmd_new,
        "stats": cmd_stats,
        "untranslated": cmd_untranslated,
    }[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
