"""Re-download EVERY card from the official API into a SEPARATE file.

This never WRITES cards.json. Output goes to cards/cards_redownload.json plus the
raw per-card API payloads in cards/_redownload/raw_details.json, so the diff can look
at the ORIGINAL field values (e.g. the raw `attack` string behind a blade heart)
instead of only at what our mapping produced.

`--merge-missing` carries over the cards that cards.json has but the API's list
endpoint no longer returns (as of the 2026-10 pass: PL!HS-pb1-004 … -016, 25
prints), so the output is a SUPERSET of the current corpus and can replace it
without losing cards. Those entries are copied verbatim from the previous corpus
— the API has no payload to rebuild them from.

`faq` is carried over unconditionally. The card-list API serves no Q&A payload:
rulings are curated into `cards/qa_data.json` and then attached per card in
cards.json, which makes cards.json the only copy. Rebuilding every entry from
the API therefore empties the field, and the 2026-10 swap silently dropped 415
cards' rulings before this guard existed.

Usage:
    python cards/redownload_all.py [--codes BP07,CLLS01] [--workers 8]
    python cards/redownload_all.py --rebuild --merge-missing
    python cards/redownload_all.py --rebuild --merge-missing --prev prev_cards.json

`--codes` produces a PARTIAL corpus: only the named expansions are written, so
installing it would delete every other card. It exists for debugging one set. The
installable output always comes from a full run, and the whole sequence (pull, diff,
install, regenerate) is `python cards/refresh.py --redownload`.
"""

import argparse
import json
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import scrape_expansion as S

CARDS_JSON = Path(__file__).parent / "cards.json"
OUT = Path(__file__).parent / "cards_redownload.json"
RAWDIR = Path(__file__).parent / "_redownload"


TITLE_CACHE = RAWDIR / "title_master.json"


def all_codes(offline=False):
    """The authoritative expansion-code list.

    `/products` returns PRODUCT SLUGS (anniversary2027, bp08_mt, …), not the codes the
    `list` endpoint accepts. The `title` select in `createSearchForm` carries the real
    mapping: {"CLLS01": "コレクション …", "BP07": "ブースターパック MELLOW MOMENT", …}.

    The mapping is cached next to the raw payloads. `offline=True` (--rebuild)
    never touches the network: it uses the cache when present and otherwise
    returns {} so expansion names fall back to the cached payloads - which is
    what --rebuild's "no network" help text promises.
    """
    if offline:
        if TITLE_CACHE.exists():
            return [tuple(p) for p in json.loads(TITLE_CACHE.read_text(encoding="utf-8"))]
        print(
            "--rebuild: no cached title master; expansion names fall back to the "
            "cached payloads (run the online path once to cache it)",
            flush=True,
        )
        return {}
    data = S._get_json("createSearchForm")
    for group in data.get("items", []):
        for field in group.get("fields", []):
            if field.get("name") == "title" and isinstance(field.get("master"), dict):
                pairs = list(field["master"].items())
                RAWDIR.mkdir(exist_ok=True)
                TITLE_CACHE.write_text(
                    json.dumps(pairs, ensure_ascii=False, indent=2), encoding="utf-8"
                )
                return pairs
    raise RuntimeError("createSearchForm: no `title` master — the API shape changed again")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--codes", help="comma-separated expansion codes (default: all)")
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument(
        "--rebuild",
        action="store_true",
        help="rebuild cards_redownload.json from the cached raw_details.json (no network)",
    )
    ap.add_argument(
        "--merge-missing",
        action="store_true",
        help="carry over cards that cards.json has and the API no longer lists, so "
        "the output is a superset of the current corpus",
    )
    ap.add_argument(
        "--prev",
        metavar="PATH",
        help="corpus to carry `faq` (and any no-longer-listed cards) from; "
        "defaults to cards/cards.json",
    )
    args = ap.parse_args()

    previous = load_previous(args.prev)

    if args.rebuild:
        raw = json.loads((RAWDIR / "raw_details.json").read_text(encoding="utf-8"))
        print(f"rebuilt from cache: {len(raw)} cards", flush=True)
        # The cached payloads predate the `expansion_name` carry-over, so fall back to
        # the `title` master, which is the same string the list endpoint returns.
        # Offline: the cached copy only (see all_codes).
        write_entries(
            raw, dict(all_codes(offline=True)), merge_missing=args.merge_missing, previous=previous
        )
        return

    if args.codes:
        codes = [(c.strip(), "") for c in args.codes.split(",") if c.strip()]
        print(
            "WARNING: --codes writes a PARTIAL corpus. Do not install the result over "
            "cards.json — every card outside these expansions is absent from it.",
            flush=True,
        )
    else:
        codes = all_codes()
    print(f"expansions: {len(codes)}", flush=True)

    listing = {}  # card_no -> (id, expansion, expansion_name)
    per_code = {}
    for code, _name in codes:
        try:
            items = S.fetch_card_numbers(code)
        except Exception as exc:  # noqa: BLE001
            print(f"  {code}: LIST FAILED {exc}", flush=True)
            per_code[code] = "list-failed"
            continue
        per_code[code] = len(items)
        print(f"  {code}: {len(items)} listed", flush=True)
        for it in items:
            listing[it["card_number"]] = (it["id"], code, it.get("expansion_name") or "")

    print(f"unique card numbers: {len(listing)}", flush=True)

    def one(item):
        card_no, (cid, code, exp_name) = item
        try:
            return card_no, code, exp_name, S.fetch_detail(cid)
        except Exception as exc:  # noqa: BLE001
            return card_no, code, exp_name, {"__error__": str(exc)}

    raw = {}
    failures = []
    with ThreadPoolExecutor(max_workers=args.workers) as pool:
        for done, (card_no, code, exp_name, card) in enumerate(pool.map(one, listing.items()), 1):
            if "__error__" in card:
                failures.append((card_no, card["__error__"]))
            else:
                # `expansion_name` is only on the LIST payload, never on the detail
                # one, so it has to be carried across here.
                raw[card_no] = {"expansion": code, "expansion_name": exp_name, "card": card}
            if done % 200 == 0:
                print(f"  fetched {done}/{len(listing)}", flush=True)

    print(f"details ok: {len(raw)} | failed: {len(failures)}", flush=True)
    for card_no, err in failures[:20]:
        print(f"  FAIL {card_no}: {err}", flush=True)

    write_entries(
        raw, dict(all_codes()), merge_missing=args.merge_missing, previous=previous
    )
    (RAWDIR / "per_expansion.json").write_text(
        json.dumps(per_code, ensure_ascii=False, indent=2), encoding="utf-8"
    )


def load_previous(path=None):
    """The corpus to carry non-API fields from. Empty when there is none."""
    source = Path(path) if path else CARDS_JSON
    if not source.exists():
        if path:
            raise SystemExit(f"--prev: no such file: {source}")
        return {}
    return json.loads(source.read_text(encoding="utf-8"))


def write_entries(raw, code_names=None, merge_missing=False, previous=None):
    previous = previous or {}
    code_names = code_names or {}
    entries = {}
    for card_no, blob in raw.items():
        try:
            exp_name = blob.get("expansion_name") or code_names.get(blob.get("expansion"), "")
            entries[card_no] = S.build_entry(blob["card"], S.product_name(exp_name))
        except Exception as exc:  # noqa: BLE001
            print(f"  BUILD FAIL {card_no}: {exc}", flush=True)

    if merge_missing:
        # Mutates `entries`; the return value (the missing list) is already
        # printed by the function itself, so there is nothing to assign.
        carry_over_missing(entries, previous)

    carry_over_faq(entries, previous)
    S.fill_missing_units(entries)
    # After the merge, so a carried-over card is counted in its siblings' rare_list.
    S.attach_rare_lists(entries)

    OUT.write_text(json.dumps(entries, ensure_ascii=False, indent=2), encoding="utf-8")
    RAWDIR.mkdir(exist_ok=True)
    (RAWDIR / "raw_details.json").write_text(
        json.dumps(raw, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    print(f"wrote {OUT} ({len(entries)} cards)", flush=True)


def carry_over_missing(entries, previous=None):
    """Copy entries the download does not have into `entries`.

    The list endpoint drops prints without notice — as of 2026-10 it returns
    nothing for PL!HS-pb1-004 … -016 (25 prints) while still serving `-004-R`,
    so the gap is upstream registration, not a bad code list. Replacing the
    corpus with a download that omits them would silently delete 25 cards, so
    they are carried over verbatim. There is no API payload to rebuild them
    from, which means their fields stay as the last scrape that could see them.
    """
    previous = previous or {}
    missing = [card_no for card_no in previous if card_no not in entries]
    for card_no in missing:
        entries[card_no] = previous[card_no]
    if missing:
        print(f"carried over {len(missing)} card(s) the API no longer lists:", flush=True)
        for card_no in missing:
            print(f"  {card_no}", flush=True)
    else:
        print("carried over 0 cards (the download is already a superset)", flush=True)
    return missing


def carry_over_faq(entries, previous=None):
    """Copy `faq` from the previous corpus onto every rebuilt entry.

    `faq` is not in the card-list API: the rulings are scraped into
    `cards/qa_data.json` and attached per card in cards.json, so cards.json is
    the only place the attachment exists. A rebuild starts from the API and so
    starts with `faq: []`, which is how the 2026-10 swap dropped the rulings for
    415 cards. Copying the list over is safe because it is a function of the
    official Q&A, not of the card stats the rebuild is refreshing.

    The `relation` names are refreshed from the new corpus afterwards, since a
    handful of names were respaced upstream (`lilywhite` -> `lily white`).
    """
    previous = previous or {}
    restored = 0
    for card_no, entry in entries.items():
        prev = previous.get(card_no) or {}
        if entry.get("faq") or not prev.get("faq"):
            continue
        entry["faq"] = json.loads(json.dumps(prev["faq"]))  # deep copy
        restored += 1

    refreshed = 0
    for entry in entries.values():
        for item in entry.get("faq") or []:
            for rel in item.get("relation") or []:
                current = entries.get(rel.get("card_no"))
                if current and current.get("name") and rel.get("name") != current["name"]:
                    rel["name"] = current["name"]
                    refreshed += 1

    print(f"carried over faq for {restored} card(s) ({refreshed} relation names refreshed)",
          flush=True)
    return restored


if __name__ == "__main__":
    main()
