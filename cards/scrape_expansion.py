"""Scrape one expansion from the official Love Live card site into cards/cards.json.

The site's card browser was rebuilt on a JSON API. The old HTML endpoints used by
llocg_db/database.py are gone:

    GET  /cardlist/cardsearch_ex?expansion=..&limit=100   -> 200 but no card="..." markup
    POST /cardlist/detail/            (cardno=..)          -> 404 for every card

The replacements are declared by PWOCG_CFG in any cardlist page:

    GET {apiBase}/card-list-user/list?title=<CODE>&page=N&per_page=100&sort=no
    GET {apiBase}/card-list-user/detail?id=<numeric card id>

with apiBase = https://llofficial-cardgame.com/manage

Field mapping below was derived by diffing every card we already own (2372 shared
cards) against this API; see docs/EXPANSION_SCRAPING.md.

Usage:
    python cards/scrape_expansion.py PBLL02 [--no-images] [--dry-run]
"""

import argparse
import asyncio
import json
import re
import sys
import urllib.parse
import urllib.request
from collections import defaultdict
from pathlib import Path

BASE = "https://llofficial-cardgame.com"
API = f"{BASE}/manage/card-list-user"
HDRS = {
    "user-agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    "referer": f"{BASE}/cardlist/searchresults/",
    "accept": "application/json",
}

CARDS_JSON = Path(__file__).parent / "cards.json"
WEBP_DIR = Path(__file__).parent.parent / "web_ui" / "img" / "cards_webp"
RAW_DIR = Path(__file__).parent / "images"

# Heart colour order, shared by both palettes below.
# Measured from the baked web_ui/img/texticon/heart_NN.png assets (dominant
# opaque colour): 01 pink, 02 red, 03 yellow, 04 green, 05 blue, 06 purple -
# i.e. 桃赤黄緑青紫. The base table used to be hand-written as 桃緑青赤黄紫,
# which disagreed with the icons for four of six colours and so substituted
# the RED icon for a [緑ハート] token.
HEART_COLOR_ORDER = ("桃", "赤", "黄", "緑", "青", "紫")

# Base-heart palette: index 00 is the colourless heart.
BASE_HEART_IDX = {
    **{name: f"{i:02d}" for i, name in enumerate(HEART_COLOR_ORDER, 1)},
    "無": "0",
}

# The blade-heart palette is a DIFFERENT numbering (`無` is 07, `橙` is 08), but
# the six coloured positions follow the same order. Do not "simplify" these two
# tables into one.
BLADE_HEART_IDX = {
    **{name: f"{i:02d}" for i, name in enumerate(HEART_COLOR_ORDER, 1)},
    "無": "07",
    "橙": "08",
}

# ver.1.09 (rule 2.1.1.1) adds 橙 as a SEVENTH heart colour. It is deliberately
# NOT in BASE_HEART_IDX: the API has no heart07 field for it, and b_heart07 is
# already taken by the colourless-pairs encoding. Orange blade hearts arrive as
# the literal `橙1` in `attack` and as `[橙ブレードハート]` in ability text.
# Rule 2.1.1.4 says a player may never CHOOSE orange, and 8.3.16.1.1 says a
# wildcard cannot become orange, so it is a printed marker colour, not a
# selectable one.

# Series is derived from the card-number prefix. Order matters: PL!SP starts with PL!S.
SERIES_PREFIXES = [
    ("PL!N", "ラブライブ！虹ヶ咲学園スクールアイドル同好会"),
    ("PL!HS", "ラブライブ！蓮ノ空女学院スクールアイドルクラブ"),
    ("PL!SP", "ラブライブ！スーパースター!!"),
    ("PL!S", "ラブライブ！サンシャイン!!"),
]
SERIES_DEFAULT = "ラブライブ！"

# Ability icon tokens -> the {{file|label}} form stored in cards.json.
ICONS = {
    "【ライブ開始時】": "{{live_start.png|ライブ開始時}}",
    "【ライブ成功時】": "{{live_success.png|ライブ成功時}}",
    "【登場】": "{{toujyou.png|登場}}",
    "【常時】": "{{jyouji.png|常時}}",
    "【起動】": "{{kidou.png|起動}}",
    "【自動】": "{{jidou.png|自動}}",
    "[ターン1回]": "{{turn1.png|ターン1回}}",
    "【ターン1回】": "{{turn1.png|ターン1回}}",
    "[ターン2回]": "{{turn2.png|ターン2回}}",
    "【ターン2回】": "{{turn2.png|ターン2回}}",
    # ver.1.09 rule 11.4 adds the ターン3回 keyword. The use-limit gate in the
    # engine is already generic (use_limit = 3), so only the printed token is new.
    "[ターン3回]": "{{turn3.png|ターン3回}}",
    "【ターン3回】": "{{turn3.png|ターン3回}}",
    "[E]": "{{icon_energy.png|E}}",
    "[ブレード]": "{{icon_blade.png|ブレード}}",
    "[スコア]": "{{icon_score.png|スコア}}",
    "[ドロー]": "{{icon_draw.png|ドロー}}",
    "[ALLブレード]": "{{icon_b_all.png|ALLブレード}}",
    "[全ブレード]": "{{icon_b_all.png|ALLブレード}}",
    "ALL1": "{{icon_b_all.png|ALLブレード}}",
    "[ALLハート]": "{{icon_all.png|ハート}}",
    "[全ハート]": "{{icon_all.png|ハート}}",
    "【センター】": "{{center.png|センター}}",
    "【左サイド】": "{{leftside.png|左サイド}}",
    "【右サイド】": "{{rightside.png|右サイド}}",
    "[heart0]": "{{heart_00.png|heart0}}",
}
for _jp, _idx in BASE_HEART_IDX.items():
    if _idx != "0":
        ICONS[f"[{_jp}ハート]"] = f"{{{{heart_{_idx}.png|heart{_idx}}}}}"
        ICONS[f"[{_jp}ブレードハート]"] = f"{{{{blade_heart{_idx}.png|b_heart{_idx}}}}}"
for _i in range(1, 7):
    ICONS[f"[heart{_i:02d}]"] = f"{{{{heart_{_i:02d}.png|heart{_i:02d}}}}}"

# ver.1.09 orange blade heart. Not generated from BASE_HEART_IDX: index 07 in
# that palette is 無, and the blade palette's 07 is the colourless-pairs bucket.
ICONS["[橙ブレードハート]"] = "{{blade_heart08.png|b_heart08}}"
ICONS["[橙ハート]"] = "{{heart_08.png|heart08}}"

# Longest tokens first so "[heart01]" is not eaten by a shorter prefix.
ICON_ORDER = sorted(ICONS, key=len, reverse=True)


# --------------------------------------------------------------------------- fetch


def _get_json(path, **params):
    url = f"{API}/{path}"
    if params:
        url += "?" + urllib.parse.urlencode(params)
    req = urllib.request.Request(url, headers=HDRS)
    with urllib.request.urlopen(req, timeout=45) as r:
        return json.loads(r.read().decode("utf-8", "replace"))


def fetch_card_numbers(expansion):
    out, page = [], 1
    per_page = 100
    while True:
        data = _get_json("list", title=expansion, page=page, per_page=per_page, sort="no")
        items = data.get("items", [])
        if not items:
            break
        out += items
        total = data.get("total")
        # A MISSING `total` is unknown, not zero: `>= data.get("total", 0)` was
        # true after page 1, so a changed response shape silently returned the
        # first 100 cards as if complete. Without a total, stop only on a
        # short page (the loop audit_vs_official.py uses).
        if total is not None:
            if len(out) >= int(total):
                break
        elif len(items) < per_page:
            break
        page += 1
    return out


def fetch_detail(card_id, tries=4):
    for attempt in range(tries):
        try:
            return _get_json("detail", id=card_id)["card"]
        except Exception as exc:  # noqa: BLE001 - transient upstream failures
            if attempt == tries - 1:
                raise RuntimeError(f"detail {card_id} failed: {exc}") from exc
            import time

            time.sleep(1.5 * (attempt + 1))


# ------------------------------------------------------------------- field mapping


def derive_series(card_no):
    for prefix, name in SERIES_PREFIXES:
        if card_no.startswith(prefix):
            return name
    return SERIES_DEFAULT


# `work_title` values that are not work titles verbatim. `その他` is the API's
# promo/other bucket and `AiScReam` is a unit, so both fall back to the prefix
# table; the two 虹ヶ咲 prints are the only abbreviated work title.
WORK_TITLE_ALIASES = {
    "虹ヶ咲": "ラブライブ！虹ヶ咲学園スクールアイドル同好会",
}

# A work title the series field accepts: the five ラブライブ！ works plus the
# イキヅライブ！ one that ships with its own title.
_WORK_TITLE_MARKERS = ("ラブライブ！", "イキヅライブ！")


def series_from_card(card):
    """The card's series line(s), from the API's `work_title`.

    `derive_series` can only see the card-number prefix, so every `LL-*` card —
    the μ's-era prints and all the cross-group joint cards — collapsed to a bare
    「ラブライブ！」. `card_series_matches_group` reads those lines as substrings,
    so a bare 「ラブライブ！」 line matches μ's and nothing else: 72 cards stopped
    matching Aqours / 虹ヶ咲 / Liella! / 蓮ノ空.

    `work_title` already carries the answer. It is slash-separated exactly where
    the corpus stores newlines (`ラブライブ！虹ヶ咲…/ラブライブ！スーパースター!!`
    is the two-line series of LL-bp1-001-R＋), so the split is the whole mapping.
    """
    title = (card.get("work_title") or "").strip()
    title = WORK_TITLE_ALIASES.get(title, title)
    parts = [p.strip() for p in title.split("/") if p.strip()]
    if parts and all(any(m in p for m in _WORK_TITLE_MARKERS) for p in parts):
        return "\n".join(parts)
    return derive_series(card["card_number"])


# The works' main groups. Everything else the API names is effectively a unit, and
# `unit` must NOT be set to one of these: a `『μ's』` filter is supposed to reach a
# μ's card through its series, not through a unit that no sub-unit actually has.
MAIN_GROUPS = frozenset({"μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空"})


def derive_unit(card):
    """The card's unit: `unit_name`, else the group when the group IS the unit.

    `unit_name` is empty for every card whose only affiliation is a unit that
    doubles as a group — Saint Snow, A-RISE, Sunny Passion, いきづらい部！. Leaving
    `unit` empty for those made `『Saint Snow』` filters match nothing: 37 cards
    lost their unit on the 2026-10 re-download, which is what the engine reads for
    `card_matches_group_str_card`'s unit test. The API still names the group, so it
    stands in.

    A card in a work's MAIN group gets no unit, and neither does a joint card whose
    every group is a main one — those are matched through `series`.
    """
    unit = (card.get("unit_name") or "").strip()
    if unit and unit != "-":
        return unit
    group = (card.get("group_name") or "").strip()
    if not group:
        return ""
    parts = [p.strip() for p in group.split("/") if p.strip()]
    if parts and not all(p in MAIN_GROUPS for p in parts):
        return group
    return ""


def product_name(expansion_name):
    """Local products drop the hyphen and the spaces: 'ブースターパック MELLOW MOMENT'
    -> 'ブースターパックMELLOWMOMENT'."""
    return re.sub(r"[-\s]+", "", expansion_name or "")


def name_key(card_name):
    """Canonical comparison form of a card name: no whitespace, '&' not '＆'.

    `name` is the DISPLAY string and must keep its spacing — 'trial vol.1' and
    '五條 実也&橘 fir&西木野 lam' both read as wrong without the spaces, and the
    romanised parts need them. So `name` is left alone and this key is stored
    beside it purely for equality tests.

    Why it exists: 779 of the 2639 card names contain whitespace and 29 contain
    a full-width '＆', while ability text refers to those cards by a squashed
    form. The engine used to reconcile the two at every comparison with
    `CardDatabase::normalize_name` + a full-width '＆' replace, which cost four
    heap allocations per call and measured 2.99us/call on multi-name cards in a
    debug build — the most expensive name path in the engine, on a path walked
    during ability-condition evaluation. Doing the squashing ONCE here means the
    engine can compare directly.

    The '＆' -> '&' half matters because '＆' is a distinct code point from '&'
    and the upstream API mixes both within the same expansion (the same
    inconsistency documented for `rare` in docs/ADDING_AN_EXPANSION.md section 4).
    """
    if not card_name:
        return ""
    return re.sub(r"\s+", "", card_name).replace("＆", "&")


def to_ability(text):
    if not text or text == "-":
        return ""
    for token in ICON_ORDER:
        text = text.replace(token, ICONS[token])
    return text


def parse_blade_heart(raw):
    """'桃1' -> {'b_heart01': 1}; 'ALL1' -> {'b_all': 1}; '無2' -> {'b_heart07': 1}.

    The API also returns bracketed Japanese forms for the same values, e.g.
    '[全ブレード]', which mean the same thing as the ASCII spellings above.
    """
    if not raw or raw in ("-", ""):
        return {}
    raw = raw.strip()
    # '[全ブレード]' and friends: unwrap the brackets and normalise to the ASCII form
    # the rest of this function already understands.
    if len(raw) > 2 and raw[0] == "[" and raw[-1] == "]":
        inner = raw[1:-1].strip()
        if inner in ("全ブレード", "ALL", "ALL1", "ALLブレード"):
            return {"b_all": 1}
        raw = inner
    if raw in ("ALL1", "全ブレード"):
        return {"b_all": 1}
    m = re.fullmatch(r"(無)?([桃緑青赤黄紫橙])?(\d+)", raw)
    if not m:
        raise ValueError(f"unparsed blade_heart: {raw!r}")
    colorless, colour, count = m.groups()
    if colorless:
        # `b_heart07` encodes as colour index 0 (HeartColor::Heart00), and the engine
        # reads the value as PAIRS, not as a heart count: cheer.rs multiplies the
        # Heart00 bucket by 2 ("`b_heart07: N` means 2×N colorless hearts"). The
        # whole pool prints 無2, so the stored value is 1 — but deriving it from the
        # printed number keeps 無4 (2 pairs) honest instead of silently reading as 2
        # hearts. An ODD count has no representation at all, so fail here rather
        # than round the card's printed hearts away.
        pairs, odd = divmod(int(count), 2)
        if odd:
            raise ValueError(
                f"colourless blade heart with an odd printed count cannot be "
                f"encoded as b_heart07 pairs (2 hearts each): {raw!r}"
            )
        return {"b_heart07": pairs} if pairs else {}
    if colour is None:
        return {}
    return {"b_heart" + BLADE_HEART_IDX[colour]: int(count)}


def parse_hearts(card, include_colourless):
    out = {}
    for jp, idx in BASE_HEART_IDX.items():
        key = "heart0" if idx == "0" else f"heart{idx}"
        if idx == "0" and not include_colourless:
            continue
        value = card.get(key, "0")
        if value not in ("0", "-", "", None):
            out[key] = int(value)
    return out


def build_entry(card, product):
    card_no = card["card_number"]
    img_rel = card["picture"]  # e.g. PBLL02/PL!-pb2-E02-PE2.png
    entry = {
        "card_no": card_no,
        "img": f"{BASE}/wordpress/wp-content/images/cardlist/{img_rel}",
        "name": card["card_name"],
        "name_key": name_key(card["card_name"]),
        "product": product,
        "type": card["card_kind"],
        "series": series_from_card(card),
        "rare": card["rare"],
    }

    unit = derive_unit(card)
    if unit:
        entry["unit"] = unit

    kind = card["card_kind"]
    if kind == "メンバー":
        entry["cost"] = int(card["cost"])
        entry["base_heart"] = parse_hearts(card, include_colourless=False)
        if card["attack"] != "-":
            entry["blade"] = int(card["attack"])
        blade_hearts = parse_blade_heart(card.get("blade_heart"))
        if blade_hearts:
            entry["blade_heart"] = blade_hearts
    elif kind == "ライブ":
        # For live cards the API's `blade_heart` field carries the score, and the
        # blade hearts live in `attack`. This inversion is the API's, not ours.
        entry["score"] = int(card.get("blade_heart") or 0)
        entry["need_heart"] = parse_hearts(card, include_colourless=True)
        blade_hearts = parse_blade_heart(card.get("attack"))
        if blade_hearts:
            entry["blade_heart"] = blade_hearts
        # A live card's スコア / ドロー icon is a printed property of the card, not
        # part of any ability, so the engine stores it as data. `Card::has_score_icon`
        # (core/card.rs) is the ONLY implementation, and it returns false for every
        # card whose special_heart lacks the Score key — so an empty dict here makes
        # every 「スコアを持つ」 filter silently match nothing, and the yell prints no
        # icon (turn/live.rs credits Score to note_icons/cheer_count and Draw to
        # draw_icons). The API's `cost` field is exactly this icon; verified to agree
        # with the 43 correctly-populated pre-existing cards, 42/42, zero conflicts.
        if card.get("cost") in ("スコア", "ドロー"):
            icon_key = "score" if card["cost"] == "スコア" else "draw"
            entry["special_heart"] = {icon_key: 1}

    ability = to_ability(card.get("text"))
    if ability:
        entry["ability"] = ability
    entry["faq"] = []
    entry["_img"] = f"img/cards/{img_rel}"
    return entry


def fill_missing_units(entries):
    """Give a print the unit of a sibling print that has one.

    The API omits `unit_name` on some alternate arts while filling it on the
    character's other prints. A print shares its card-number prefix with its
    siblings and they are always the same card, so the unit is recoverable.

    One card cannot be recovered this way: PL!N-bp3-040-PE＋ 高咲侑 is the only
    print of its number, and the API reports no unit for ANY 高咲侑 card. The old
    corpus carried `R3BIRTH` on that single print — 高咲侑 is not an R3BIRTH
    member, so that looks like a stale hand entry rather than data to restore.
    """
    by_base = defaultdict(list)
    for card_no, entry in entries.items():
        by_base[card_no.rsplit("-", 1)[0]].append(entry)
    filled = []
    for group in by_base.values():
        known = next((e["unit"] for e in group if e.get("unit")), None)
        if not known:
            continue
        for entry in group:
            if not entry.get("unit"):
                entry["unit"] = known
                filled.append(entry["card_no"])
    return filled


def attach_rare_lists(entries):
    """rare_list groups the prints that share a card number (e.g. ...-001-R and
    ...-001-P＋), not cards that merely share a name."""
    by_base = defaultdict(list)
    for card_no in entries:
        by_base[card_no.rsplit("-", 1)[0]].append(card_no)
    for card_no, entry in entries.items():
        siblings = sorted(by_base[card_no.rsplit("-", 1)[0]])
        entry["rare_list"] = [{"card_no": c, "name": entries[c]["name"]} for c in siblings]


# ------------------------------------------------------------------------- images


async def download_images(entries, concurrency=10):
    try:
        from PIL import Image
    except ImportError:
        print("Pillow not installed - skipping WebP conversion (PNGs still saved)", file=sys.stderr)
        Image = None

    sem = asyncio.Semaphore(concurrency)

    async def one(session, card_no, entry):
        # Never let one card's art failure escape: `asyncio.gather` cancels
        # every sibling on the first exception, and main has already written
        # cards.json by the time images run, so the process died with a
        # half-finished corpus update. Report per card and count it.
        try:
            rel = entry["_img"][len("img/cards/"):]  # PBLL02/....png
            url = f"{BASE}/wordpress/wp-content/images/cardlist/{urllib.parse.quote(rel)}"
            raw = RAW_DIR / rel
            webp = WEBP_DIR / f"{card_no}.webp"
            if webp.exists() and raw.exists():
                return "skip"
            if not raw.exists():
                async with sem:
                    raw.parent.mkdir(parents=True, exist_ok=True)
                    r = await session.get(url, headers=HDRS)
                    r.raise_for_status()
                    raw.write_bytes(r.content)
            if Image is not None and not webp.exists():
                webp.parent.mkdir(parents=True, exist_ok=True)
                img = Image.open(raw)
                img.save(webp, "WEBP", quality=90)
            return "ok"
        except Exception as exc:  # noqa: BLE001
            print(f"  image FAILED {card_no}: {exc}", file=sys.stderr, flush=True)
            return "failed"

    import httpx

    todo = list(entries)
    async with httpx.AsyncClient(timeout=60) as session:
        results = await asyncio.gather(*(one(session, k, entries[k]) for k in todo))
    counts = defaultdict(int)
    for r in results:
        counts[r] += 1
    return dict(counts)


# -------------------------------------------------------------------------- main


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("expansion", help="expansion code, e.g. PBLL02")
    ap.add_argument("--no-images", action="store_true")
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()

    cards = json.loads(CARDS_JSON.read_text(encoding="utf-8"))
    print(f"loaded {len(cards)} existing cards")

    listing = fetch_card_numbers(args.expansion)
    print(f"{args.expansion}: {len(listing)} cards listed")

    raw, expansion_name = {}, ""
    for item in listing:
        card = fetch_detail(item["id"])
        raw[card["card_number"]] = card
    if raw:
        first = next(iter(raw.values()))
        expansion_name = first.get("expansion_name") or ""
    if not expansion_name:
        # detail cards carry an empty expansion_name; fall back to the list payload
        expansion_name = listing[0].get("expansion_name") or ""
    product = product_name(expansion_name)
    print(f"product name: {product!r}")

    entries, skipped, replaced = {}, [], []
    for card_no, card in raw.items():
        entry = build_entry(card, product)
        if card_no in cards:
            (replaced if cards[card_no] != entry else skipped).append(card_no)
        entries[card_no] = entry
    fill_missing_units(entries)
    attach_rare_lists(entries)

    new = [k for k in entries if k not in cards]
    print(f"new: {len(new)} | already present & identical: {len(skipped)} | changed: {len(replaced)}")
    if replaced:
        print("  CHANGED:", replaced[:20])
    if args.dry_run:
        sample = sorted(entries)[0]
        print(json.dumps(entries[sample], ensure_ascii=False, indent=1))
        return

    cards.update(entries)
    CARDS_JSON.write_text(json.dumps(dict(sorted(cards.items())), ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"wrote {CARDS_JSON} ({len(cards)} cards)")

    if not args.no_images:
        counts = download_images_sync(entries)
        print("downloading images:", counts)
        if counts.get("failed"):
            # cards.json is already written, so do not raise: say what is left
            # to do and exit non-zero so a caller notices.
            print(
                f"{counts['failed']} image(s) failed - re-run to retry the missing art",
                file=sys.stderr,
            )
            return 1
    return 0


def download_images_sync(entries):
    return asyncio.run(download_images(entries))


if __name__ == "__main__":
    sys.exit(main())
