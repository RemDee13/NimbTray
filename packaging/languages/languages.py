"""The files with which the program translates, from the models of Firefox Translations.

    python3 -I packaging/languages/languages.py choose <records.json>
    python3 -I packaging/languages/languages.py pack <folder>

`choose` reads the list of Mozilla, https://firefox.settings.services.mozilla.com/v1/buckets/main/
collections/translations-models-v2/records, and writes two lists: languages.txt, which is a part of
the program, and sources.txt beside this file. `pack` downloads what is in them, checks every sum
and packs it with gzip, which the program can read without another library. It also writes the
sizes of the packed files into languages.txt.

The models are published by Mozilla under the MPL 2.0.
"""

import collections
import concurrent.futures
import gzip
import hashlib
import json
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
SOURCES = HERE / "sources.txt"
LIST = HERE.parent.parent / "crates/nimb-translate/languages.txt"
SERVER = "https://firefox-settings-attachments.cdn.mozilla.net/"
# Another choice of files needs another number, because older programs still want the old files.
RELEASE = "languages-1"
PARTS = {"model": "model", "vocab": "vocab", "srcvocab": "source", "trgvocab": "target"}
# How much larger gzip makes them than what Mozilla publishes, until they are packed.
GROWS = {"model": 1.024, "vocab": 1.2}
HEAD = f"""\
# The languages of Firefox Translations. Written by packaging/languages/languages.py.
# Language, direction from or to English, part, packed size, size and SHA-256 of what is inside.
release {RELEASE}
"""


def version(text):
    """Numbers to compare, or None for a trial version."""
    return tuple(map(int, text.split("."))) if re.fullmatch(r"[\d.]+", text) else None


def for_computers(record):
    """Whether Firefox takes it on a computer, as a finished version."""
    rule = record.get("filter_expression", "")
    if rule not in ("", "env.appinfo.OS != 'Android'", "env.appinfo.OS == 'Android'") and (
        "env.channel" not in rule
    ):
        sys.exit(f"unknown rule: {rule}")
    return "== 'Android'" not in rule and version(record["version"]) is not None


def choose(path):
    records = json.load(open(path, encoding="utf-8"))["data"]
    pairs = collections.defaultdict(list)
    for record in filter(for_computers, records):
        if record["fileType"] in PARTS:
            pairs[record["sourceLanguage"], record["targetLanguage"]].append(record)
    lines, sources = [], []
    for language in sorted({one for pair in pairs for one in pair} - {"en"}):
        ways = {"from": pairs.get((language, "en")), "to": pairs.get(("en", language))}
        if not all(ways.values()):
            print(f"{language}: only one direction, left out")
            continue
        for way, files in ways.items():
            newest = max(version(file["version"]) for file in files)
            files = [file for file in files if version(file["version"]) == newest]
            files.sort(key=lambda file: list(PARTS).index(file["fileType"]))
            parts = [PARTS[file["fileType"]] for file in files]
            if parts not in (["model", "vocab"], ["model", "source", "target"]):
                sys.exit(f"{language} {way}: unexpected parts {parts}")
            for part, file in zip(parts, files):
                size = round(file["attachment"]["size"] * GROWS.get(part, GROWS["vocab"]))
                whole = file["decompressedSize"], file["decompressedHash"]
                lines.append(f"{language} {way} {part} {size} {whole[0]} {whole[1]}\n")
                sources.append(f"{language} {way} {part} {file['attachment']['location']}\n")
    LIST.write_text(HEAD + "".join(lines), encoding="utf-8")
    SOURCES.write_text("".join(sources), encoding="utf-8")
    print(len(lines), "files,", len({line.split()[0] for line in lines}), "languages")


def fetch(line, location, folder):
    language, way, part, _, size, wanted = line.split()
    curl = ["curl", "--silent", "--show-error", "--fail", "--retry", "3", "--proto", "=https"]
    packed = subprocess.run([*curl, SERVER + location], check=True, capture_output=True).stdout
    whole = subprocess.run(["zstd", "-dc"], input=packed, check=True, capture_output=True).stdout
    if len(whole) != int(size) or hashlib.sha256(whole).hexdigest() != wanted:
        sys.exit(f"{language} {way} {part}: another file than expected")
    packed = gzip.compress(whole, 9, mtime=0)
    (folder / f"{language}-{way}-{part}.gz").write_bytes(packed)
    return f"{language} {way} {part} {len(packed)} {size} {wanted}\n"


def pack(folder):
    folder = pathlib.Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    lines = LIST.read_text(encoding="utf-8").removeprefix(HEAD).splitlines()
    sources = SOURCES.read_text(encoding="utf-8").splitlines()
    pairs = [(line, source.split()) for line, source in zip(lines, sources, strict=True)]
    if any(line.split()[:3] != source[:3] for line, source in pairs):
        sys.exit("the two lists do not belong together")
    with concurrent.futures.ThreadPoolExecutor(4) as threads:
        done = threads.map(lambda pair: fetch(pair[0], pair[1][3], folder), pairs)
        lines = list(done)
    LIST.write_text(HEAD + "".join(lines), encoding="utf-8")
    print(len(lines), "files,", sum(int(line.split()[3]) for line in lines) // 1_000_000, "MB")


if __name__ == "__main__":
    {"choose": choose, "pack": pack}[sys.argv[1]](sys.argv[2])
