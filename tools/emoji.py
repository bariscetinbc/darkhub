#!/usr/bin/env python3
"""Writes the emoji picker's list into src/native.html from Unicode's emoji-test.txt.

    python3 tools/emoji.py path/to/emoji-test.txt

Each line of the block is `emoji;name;flags`, grouped like a phone keyboard. Flags:
  t<i>  the emoji takes a skin tone, inserted after code point i (an FE0F there is dropped)
  n     new in Emoji 13.0 or later: the picker hides it if this system can't draw it
Emoji newer than MAX_VERSION are left out (most phones can't show them yet).
"""
import re
import sys
from pathlib import Path

MAX_VERSION = 15.1
GROUPS = {
    "Smileys & Emotion": ("😀", "Smileys and emotions"),
    "People & Body": ("👋", "People"),
    "Animals & Nature": ("🐶", "Animals and nature"),
    "Food & Drink": ("🍔", "Food and drink"),
    "Activities": ("⚽", "Activities"),
    "Travel & Places": ("🚗", "Travel and places"),
    "Objects": ("💡", "Objects"),
    "Symbols": ("❤️", "Symbols"),
    "Flags": ("🏁", "Flags"),
}
ORDER = list(GROUPS)
TONES = {0x1F3FB: "light skin tone"}

line_re = re.compile(r"^([0-9A-F ]+?)\s*;\s*([a-z-]+)\s*#\s*\S+\s+E(\d+\.\d+)\s+(.*)$")


def main(src: str) -> None:
    group = None
    entries: dict[str, list[tuple[list[int], str, float]]] = {g: [] for g in ORDER}
    by_name: dict[str, list[int]] = {}
    for raw in Path(src).read_text(encoding="utf-8").splitlines():
        if raw.startswith("# group:"):
            group = raw.split(":", 1)[1].strip()
            continue
        m = line_re.match(raw)
        if not m or m.group(2) != "fully-qualified":
            continue
        cps = [int(x, 16) for x in m.group(1).split()]
        name = m.group(4).strip()
        by_name[name] = cps
        if group in entries and "skin tone" not in name:
            entries[group].append((cps, name, float(m.group(3))))

    out = []
    for g in ORDER:
        icon, label = GROUPS[g]
        rows = []
        for cps, name, ver in entries[g]:
            if ver > MAX_VERSION:
                continue
            flags = ""
            light = by_name.get(f"{name}: light skin tone")
            if light:
                for i in range(len(cps) + 1):
                    rest = cps[i + 1:] if i < len(cps) and cps[i] == 0xFE0F else cps[i:]
                    if cps[:i] + [0x1F3FB] + rest == light:
                        flags += f"t{i}"
                        break
            if ver >= 13.0:
                flags += "n"
            e = "".join(chr(c) for c in cps)
            rows.append(f"{e};{name.replace(';', ',')};{flags}")
        out.append(f"{icon};{label}\n" + "\n".join(rows))
    block = "\n#\n".join(out).replace("\\", "\\\\").replace("`", "\\`")
    html = Path(__file__).resolve().parent.parent / "src" / "native.html"
    text = html.read_text(encoding="utf-8")
    start, end = "/*EMOJI-DATA*/", "/*END-EMOJI-DATA*/"
    a, b = text.index(start), text.index(end)
    text = text[:a] + start + "`" + block + "`" + text[b:]
    html.write_text(text, encoding="utf-8")
    print(sum(len(e) for e in entries.values()), "emoji written")


if __name__ == "__main__":
    main(sys.argv[1])
