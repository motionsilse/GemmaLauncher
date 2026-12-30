"""Collect license texts from Cat Loader's locked Windows dependencies and rust-docs."""

import argparse
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import subprocess
import zipfile


NATIVE = Path(__file__).resolve().parents[1] / "native"
ARCHIVE = NATIVE / "licenses.zip"
TARGET = "x86_64-pc-windows-msvc"
NOTICE = re.compile(r"^(?:licen[cs]e|copying|copyright|notice|third.party)", re.I)


def run(*args):
    return subprocess.check_output(args, cwd=NATIVE, encoding="utf-8").strip()


def read(path):
    text = path.read_text(encoding="utf-8-sig").strip()
    if not text or "\x00" in text:
        raise ValueError(f"Invalid notice in {path}")
    return text


class LibraryText(HTMLParser):
    def __init__(self):
        super().__init__()
        self.parts = []

    def handle_data(self, data):
        self.parts.append(data)

    def handle_endtag(self, tag):
        if tag in ("p", "pre", "summary", "h1", "h2", "h3", "li"):
            self.parts.append("\n")


def standard_library():
    docs = Path(run("rustc", "--print", "sysroot")) / "share/doc/rust"
    version = run("rustc", "--version").split()[1]
    page = LibraryText()
    page.feed(read(docs / "COPYRIGHT-library.html"))
    page.close()
    text = re.sub(r"\n(?:[ \t]*\n){2,}", "\n\n", "".join(page.parts)).strip()
    if "Copyright notices for The Rust Standard Library" not in text:
        raise ValueError("Unexpected rust-docs copyright format")
    for license_id in ("MIT", "Apache-2.0"):
        text += "\n\n" + read(docs / "licenses" / f"{license_id}.txt")
    return f"Rust {version} · std", text


def collect():
    metadata = json.loads(run("cargo", "metadata", "--locked", "--offline",
                              "--format-version", "1", "--filter-platform", TARGET))
    # Cargo tree respects the actual target and enabled features. Exclude test/build tools.
    tree = run("cargo", "tree", "--locked", "--offline", "--target", TARGET,
               "--edges", "normal", "--prefix", "none", "--format", "{p}")
    names = {" ".join(line.split()[:2]) for line in tree.splitlines()}
    rows = [standard_library()]
    for pkg in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        name = f"{pkg['name']} v{pkg['version']}"
        if name not in names:
            continue
        names.remove(name)
        if pkg["id"] == metadata["resolve"]["root"]:
            continue
        folder = Path(pkg["manifest_path"]).parent
        files = sorted((f for f in folder.rglob("*") if f.is_file() and NOTICE.match(f.name)),
                       key=lambda f: f.relative_to(folder).as_posix())
        if not files or not pkg["license"]:
            raise ValueError(f"Review the license for {name}")
        parts = [name, pkg["license"], f"https://crates.io/crates/{pkg['name']}/{pkg['version']}"]
        for path in files:
            parts.extend(["", f"[{path.relative_to(folder).as_posix()}]", read(path)])
        rows.append((name, "\n".join(parts)))
    if names or len(rows) < 2:
        raise ValueError(f"Unresolved Windows dependencies: {names}")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    rows = collect()
    payload = json.dumps(rows, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    if args.check:
        with zipfile.ZipFile(ARCHIVE) as bundle:
            if bundle.namelist() != ["notices.json"] or bundle.read("notices.json") != payload:
                raise SystemExit("Stale Rust notices. Run python scripts/collect-rust-notices.py")
    else:
        entry = zipfile.ZipInfo("notices.json")
        entry.create_system = 0
        with zipfile.ZipFile(ARCHIVE, "w") as bundle:
            bundle.writestr(entry, payload, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    print(f"{rows[0][0]} and {len(rows)-1} Windows crates, {ARCHIVE.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
