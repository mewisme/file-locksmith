"""Removes machine-specific data from benchmark results so they can be published.

Library: `scrub(text)` is applied by run.py to everything it writes.
CLI:     python benchmarks/scrub.py benchmarks/results/*.json   (rewrites files in place)
"""
import pathlib, re, sys

_RULES = [
    # temp work directories created by run.py, wherever the temp folder is
    (re.compile(r"[A-Za-z]:\\\\(?:[^\\\"]+\\\\)*?flbench-[A-Za-z0-9_]+"), r"%TEMP%\\flbench"),
    (re.compile(r"[A-Za-z]:\\\\Users\\\\[^\\\"]+\\\\AppData\\\\Local"), r"%LOCALAPPDATA%"),
    (re.compile(r"[A-Za-z]:\\\\Users\\\\[^\\\"]+"), r"%USERPROFILE%"),
]


def scrub(text: str) -> str:
    for rx, repl in _RULES:
        text = rx.sub(lambda _m, r=repl: r, text)
    return text


def scrub_machine(text: str, machine: str | None) -> str:
    return text.replace(machine, "<machine>") if machine else text


if __name__ == "__main__":
    for name in sys.argv[1:]:
        p = pathlib.Path(name)
        s = scrub(p.read_text(encoding="utf-8"))
        s = re.sub(r'("machine":\s*)"[^"]*"', r'\1null', s)
        p.write_text(s, encoding="utf-8")
