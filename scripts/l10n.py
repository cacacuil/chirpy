#!/usr/bin/env python3
"""Keeps Chirpy's Fluent catalogs in step with the code.

  scripts/l10n.py sync     rewrite assets/locales/en/chirpy.ftl from the
                           messages the sources ask for (gettext, pgettext,
                           ngettext, translated)
  scripts/l10n.py check    fail if the English catalog is not what sync writes
  scripts/l10n.py convert  one-off: also turn assets/i18n/*.po into
                           assets/locales/<lang>/chirpy.ftl (like msgfmt,
                           fuzzy and unfinished translations are left out)

Translations of messages the sources no longer ask for are dropped by convert.

Message ids are derived from the English source and its context exactly as
chirpy-l10n derives them at run time (`message_id`): up to four words of the
source, then the FNV-1a hash of `context\\x04source`. Placeholders `{name}`
become `{ $name }` and `{}` becomes `{ $arg }`. A plural message selects on
`$form`, the gettext plural form index chirpy-l10n computes for the language,
so every language keeps the plural rule its translators wrote for.

Run from the repository root.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE = ROOT / "assets/i18n"
TARGET = ROOT / "assets/locales"

HEADER = """\
# Chirpy's {what}. Message ids come from the English source (see
# crates/chirpy-l10n/src/lib.rs, `message_id`); a plural message selects on
# $form, the gettext plural form of the language.
"""


def unquote(text):
    out, i = [], 0
    while i < len(text):
        c = text[i]
        if c == "\\" and i + 1 < len(text):
            n = text[i + 1]
            out.append({"n": "\n", "t": "\t", '"': '"', "\\": "\\", "r": "\r"}.get(n, n))
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out)


def parse(path):
    """Yields (flags, context, msgid, msgid_plural, [msgstr...])."""
    entries, current, field = [], None, None

    def flush():
        nonlocal current
        if current and current.get("msgid") is not None:
            entries.append(current)
        current = None

    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line:
            flush()
            continue
        if line.startswith("#~"):
            continue
        if current is None:
            current = {"flags": set(), "ctx": None, "msgid": None, "plural": None, "str": {}}
        if line.startswith("#,"):
            current["flags"].update(flag.strip() for flag in line[2:].split(","))
            continue
        if line.startswith("#"):
            continue
        m = re.match(r'^(msgctxt|msgid_plural|msgid|msgstr(?:\[(\d+)\])?)\s+"(.*)"$', line)
        if m:
            key, index, value = m.group(1), m.group(2), unquote(m.group(3))
            if key == "msgctxt":
                field = ("ctx",)
                current["ctx"] = value
            elif key == "msgid":
                field = ("msgid",)
                current["msgid"] = value
            elif key == "msgid_plural":
                field = ("plural",)
                current["plural"] = value
            else:
                i = int(index) if index is not None else 0
                field = ("str", i)
                current["str"][i] = value
            continue
        m = re.match(r'^"(.*)"$', line)
        if m and field:
            value = unquote(m.group(1))
            if field[0] == "str":
                current["str"][field[1]] += value
            else:
                current[field[0]] += value
            continue
        raise SystemExit(f"{path}: cannot read {raw!r}")
    flush()
    return entries


def fnv1a(text):
    h = 0x811C9DC5
    for byte in text.encode("utf-8"):
        h ^= byte
        h = (h * 0x01000193) & 0xFFFFFFFF
    return h


def message_id(context, source):
    lowered = "".join(c.lower() if c.isascii() else " " for c in source)
    words = re.findall(r"[a-z0-9]+", lowered)[:4]
    slug = "-".join(words)
    if not slug or not slug[0].isalpha():
        slug = "m-" + slug if slug else "m"
    key = source if context is None else context + "\x04" + source
    return f"{slug}-{fnv1a(key):08x}"


PLACEHOLDER = re.compile(r"\{([A-Za-z_][A-Za-z0-9_]*)?\}")


def literal(text):
    """A Fluent string literal placeable for `text`."""
    escaped = "".join(
        "\\\\" if c == "\\" else '\\"' if c == '"' else c if c.isprintable() and c not in "\t" else f"\\u{ord(c):04X}"
        for c in text
    )
    return '{"' + escaped + '"}'


def pattern(text):
    """`text` as a single-line Fluent pattern that formats back to it."""
    out, last = [], 0
    for m in PLACEHOLDER.finditer(text):
        out.append(("text", text[last : m.start()]))
        out.append(("var", m.group(1) or "arg"))
        last = m.end()
    out.append(("text", text[last:]))
    rendered = []
    for kind, value in out:
        if kind == "var":
            rendered.append("{ $" + value + " }")
            continue
        piece = []
        for c in value:
            if c in "{}" or c == "\n" or c == "\r" or c == "\t":
                piece.append(literal(c))
            else:
                piece.append(c)
        rendered.append("".join(piece))
    result = "".join(rendered)
    # Fluent trims the pattern's ends; keep meaningful whitespace as literals.
    lead = len(result) - len(result.lstrip(" "))
    trail = len(result) - len(result.rstrip(" "))
    if lead:
        result = literal(" " * lead) + result[lead:]
    if trail:
        result = result[: len(result) - trail] + literal(" " * trail)
    if result == "":
        result = literal("")
    return result


def message(entry_id, forms):
    if len(forms) == 1:
        return f"{entry_id} = {pattern(forms[0])}\n"
    lines = [f"{entry_id} =", "    { $form ->"]
    last = len(forms) - 1
    for i, form in enumerate(forms):
        star = "*" if i == last else " "
        lines.append(f"       {star}[{i}] {pattern(form)}")
    lines.append("    }")
    return "\n".join(lines) + "\n"


def nplurals(path):
    m = re.search(r"nplurals=(\d+)", path.read_text(encoding="utf-8"))
    return int(m.group(1)) if m else 2


def convert(entries, forms_wanted, translated):
    out, seen = [], {}
    for entry in entries:
        if entry["msgid"] == "":
            continue
        entry_id = message_id(entry["ctx"], entry["msgid"])
        if entry_id in seen and seen[entry_id] != (entry["ctx"], entry["msgid"]):
            raise SystemExit(f"id collision: {entry_id}")
        seen[entry_id] = (entry["ctx"], entry["msgid"])
        if not translated:
            forms = [entry["msgid"]] if entry["plural"] is None else [entry["msgid"], entry["plural"]]
        else:
            if "fuzzy" in entry["flags"]:
                continue
            if entry["plural"] is None:
                text = entry["str"].get(0, "")
                if not text:
                    continue
                forms = [text]
            else:
                forms = [entry["str"].get(i, "") for i in range(forms_wanted)]
                if len(entry["str"]) != forms_wanted or not all(forms):
                    continue
        out.append(message(entry_id, forms))
    return out


def write(lang, what, messages):
    folder = TARGET / lang
    folder.mkdir(parents=True, exist_ok=True)
    text = HEADER.format(what=what) + "\n" + "\n".join(messages)
    (folder / "chirpy.ftl").write_text(text, encoding="utf-8")
    return len(messages)


STRING = r'"(?:[^"\\]|\\.)*"'
CALLS = {
    # name: number of string arguments after the locale
    "gettext": 1,
    "pgettext": 2,
    "ngettext": 2,
    "translated": 1,
}
CALL = re.compile(
    r"\b(" + "|".join(CALLS) + r")\(\s*[^,()]*(?:\([^()]*\))?[^,()]*,\s*("
    + STRING + r")(?:\s*,\s*(" + STRING + r"))?"
)


def rust_string(literal):
    """The value of a Rust string literal, continuation lines included."""
    body = literal[1:-1]
    body = re.sub(r"\\\n\s*", "", body)
    return unquote(body)


def sources():
    """Every (context, source, plural) the shipped code translates."""
    found = {}
    for path in sorted((ROOT / "crates").glob("*/src/**/*.rs")):
        relative = path.relative_to(ROOT).as_posix()
        if relative.startswith("crates/chirpy-egui/src/demo"):
            continue
        text = path.read_text(encoding="utf-8")
        for m in CALL.finditer(text):
            name, first, second = m.group(1), m.group(2), m.group(3)
            if name == "pgettext":
                if second is None:
                    continue
                key = (rust_string(first), rust_string(second), None)
            elif name == "ngettext":
                if second is None:
                    continue
                key = (None, rust_string(first), rust_string(second))
            else:
                key = (None, rust_string(first), None)
            found[(key[0], key[1])] = key
    return found


def english(found):
    entries = []
    for (context, source), (_, _, plural) in sorted(found.items(), key=lambda item: message_id(*item[0])):
        forms = [source] if plural is None else [source, plural]
        entries.append(message(message_id(context, source), forms))
    return HEADER.format(what="English source messages") + "\n" + "\n".join(entries)


def main():
    command = sys.argv[1] if len(sys.argv) > 1 else "check"
    found = sources()
    target = TARGET / "en" / "chirpy.ftl"
    wanted = english(found)
    if command == "check":
        current = target.read_text(encoding="utf-8") if target.exists() else ""
        if current != wanted:
            raise SystemExit("assets/locales/en/chirpy.ftl is out of date: run scripts/l10n.py sync")
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(wanted, encoding="utf-8")
    print("en", len(found))
    if command != "convert":
        return
    for po in sorted(SOURCE.glob("*.po")):
        lang = po.stem
        entries = [e for e in parse(po) if (e["ctx"], e["msgid"]) in found]
        count = write(lang, f"{lang} translation", convert(entries, nplurals(po), True))
        print(lang, count)


if __name__ == "__main__":
    main()
