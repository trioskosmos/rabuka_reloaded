"""Download the card art that `web_ui/img/cards_webp` is missing.

`web_ui` serves local `.webp` art keyed by `card_no`, while `cards.json` only
carries the upstream `img` URL. Nothing reconciles the two: adding cards to the
corpus leaves the UI with holes until someone notices. The 2026-10 re-download
added 10 cards (7 `999-SEC＋` prints plus `LL-PR-009-PR`, `PL!HS-bp5-008-PR`,
`PL!N-PR-036-PR`) and every one of them rendered blank.

Source of truth is `entry["img"]` — the API's own `picture` path — so this works
for any card the corpus knows about, including ones whose `picture` directory
does not match the expansion code.

Conversion matches the archived `cards/archive/scrape_all.py::download_and_convert`:
WEBP, quality 90. Pillow is not a project dependency, so it is imported lazily and
only this script needs it.

Usage:
    python cards/fetch_missing_images.py            # download what is missing
    python cards/fetch_missing_images.py --check    # report only, download nothing
"""

import argparse
import io
import json
import sys
import urllib.request
from pathlib import Path

CARDS = Path(__file__).resolve().parent / "cards.json"
WEBP_DIR = Path(__file__).resolve().parent.parent / "web_ui" / "img" / "cards_webp"
UA = {
    "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/124.0 Safari/537.36"
}
QUALITY = 90


def missing(cards):
    have = {p.stem for p in WEBP_DIR.iterdir() if p.suffix == ".webp"}
    return [no for no in sorted(cards) if no not in have]


def fetch_png(url):
    req = urllib.request.Request(url, headers=UA)
    with urllib.request.urlopen(req, timeout=60) as resp:
        data = resp.read()
    if data[:4] != b"\x89PNG":
        raise ValueError(f"not a png ({len(data)}b)")
    return data


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true", help="report only")
    args = ap.parse_args()

    cards = json.loads(CARDS.read_text(encoding="utf-8"))
    todo = missing(cards)
    print(f"cards: {len(cards)} | webp present: {len(cards) - len(todo)} | missing: {len(todo)}")
    if not todo:
        return 0
    for no in todo:
        print(f"  {no}")

    if args.check:
        print("\nrun without --check to download them")
        return 1

    from PIL import Image  # noqa: PLC0415 - optional dependency, only needed here

    WEBP_DIR.mkdir(parents=True, exist_ok=True)
    ok = fail = 0
    for no in todo:
        url = cards[no]["img"]
        try:
            png = fetch_png(url)
            img = Image.open(io.BytesIO(png))
            img.save(WEBP_DIR / f"{no}.webp", "WEBP", quality=QUALITY)
            print(f"  ok   {no}  {len(png)}b png -> {(WEBP_DIR / f'{no}.webp').stat().st_size}b webp")
            ok += 1
        except Exception as exc:  # noqa: BLE001
            print(f"  FAIL {no}: {exc}")
            fail += 1

    print(f"\ndownloaded {ok}, failed {fail}")
    return 0 if not fail else 1


if __name__ == "__main__":
    sys.exit(main())
