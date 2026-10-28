"""
tests/test_api_format_drift.py

The official card API changes its output format without notice. Each case below
is a change it has ALREADY shipped, found by re-downloading all 2675 cards and
diffing the parse output against the stored corpus
(`cards/redownload_all.py` + `cards/diff_redownload.py`).

Four drifts, three of which were silent:

1. `blade_heart` gained a colourless value 「無2」. `parse_blade_heart` collapsed
   every 無N to `{"b_heart07": 1}`; the engine reads that key in PAIRS
   (`cheer.rs`: `count * 2`), so 1 is right for 無2 and would halve 無4.
2. The three blade-recolour lives switched from literal `[青ブレード]` to
   `{{blade_heart03.png|b_heart03}}` icons. The recolour rule matched only the
   literal spelling, so PL!N-bp4-025-L lost its whole `set_blade_type` half —
   not as `custom`, but by the sequential splitter dropping the leg.
3. Numerals inside Japanese text gained surrounding spaces: 「コスト 10 以上」.
   PL!HS-sd1-001-SD lost `cost_limit: 10` / `>=` outright, turning a
   conditional trigger into an unconditional one.
4. `LL-*` cards were classified from the card-number prefix alone, collapsing
   72 of them to a bare 「ラブライブ！」. `card_series_matches_group` reads the
   series as substrings, so those cards stopped matching Aqours / 虹ヶ咲 /
   Liella! / 蓮ノ空. The detail payload's `work_title` already had the answer.

Run: python cards/ability_extraction/tests/test_api_format_drift.py
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", ".."))

from parser import normalize, parse_ability  # noqa: E402
from scrape_expansion import derive_series, parse_blade_heart, series_from_card  # noqa: E402


# --------------------------------------------------------------------------
# 1. Colourless blade hearts are stored in PAIRS
# --------------------------------------------------------------------------
# cheer.rs turns `b_heart07: N` into 2N colourless hearts, so the stored value is
# a pair count and not the printed number. The whole pool prints 無2, which is
# why the old hardcoded `1` was invisible.


def test_colourless_two_is_one_pair():
    assert parse_blade_heart("無2") == {"b_heart07": 1}


def test_colourless_four_is_two_pairs():
    # The case the hardcoded `1` got wrong. No such card ships yet; the encoding
    # has to be derived from the printed count or the next one is silent.
    assert parse_blade_heart("無4") == {"b_heart07": 2}


def test_colourless_odd_count_refuses_to_round():
    # A pair encoding cannot represent an odd number of hearts. Failing at scrape
    # time is the only honest option: silently rounding would change the card.
    for raw in ("無1", "無3"):
        try:
            parse_blade_heart(raw)
        except ValueError:
            continue
        raise AssertionError(f"{raw} must not encode — odd colourless count")


def test_coloured_and_all_unchanged():
    # Guards the branches either side of the colourless one.
    assert parse_blade_heart("桃1") == {"b_heart01": 1}
    assert parse_blade_heart("紫2") == {"b_heart06": 2}
    assert parse_blade_heart("ALL1") == {"b_all": 1}
    assert parse_blade_heart("[全ブレード]") == {"b_all": 1}
    assert parse_blade_heart("") == {}
    assert parse_blade_heart("-") == {}


# --------------------------------------------------------------------------
# 2. Blade recolour: literal `[Xブレード]` and icon `{{blade_heartNN|...}}`
# --------------------------------------------------------------------------
# The icon index is the BASE heart palette (桃緑青赤黄紫), NOT the blade-heart
# palette (桃赤黄緑青紫) used by the `blade_heart` FIELD. Both cards below are
# copied verbatim from the re-download.

_NB4_025_ICONS = (
    "{{live_start.png|ライブ開始時}}ライブ終了時まで、エールによって公開される"
    "自分のカードが持つ{{blade_heart01.png|b_heart01}}、{{blade_heart04.png|b_heart04}}、"
    "{{blade_heart05.png|b_heart05}}、{{blade_heart02.png|b_heart02}}、"
    "{{blade_heart06.png|b_heart06}}、{{icon_b_all.png|ALLブレード}}は、"
    "すべて{{blade_heart03.png|b_heart03}}になる。"
)

_NB4_025_LITERAL = (
    "{{live_start.png|ライブ開始時}}ライブ終了時まで、エールによって公開される"
    "自分のカードが持つ[桃ブレード]、[赤ブレード]、[黄ブレード]、[緑ブレード]、"
    "[紫ブレード]、{{icon_b_all.png|ALLブレード}}は、すべて[青ブレード]になる。"
)

_SP_BP4_023_ICONS = (
    "{{live_start.png|ライブ開始時}}ライブ終了時まで、エールによって公開される"
    "自分のカードが持つ{{blade_heart01.png|b_heart01}}、{{blade_heart04.png|b_heart04}}、"
    "{{blade_heart05.png|b_heart05}}、{{blade_heart02.png|b_heart02}}、"
    "{{blade_heart03.png|b_heart03}}、{{icon_b_all.png|ALLブレード}}は、"
    "すべて{{blade_heart06.png|b_heart06}}になる。"
)


def _effect(text):
    return parse_ability(text).get("effect") or {}


def test_iconised_recolour_parses_as_set_blade_type():
    effect = _effect(_NB4_025_ICONS)
    assert effect.get("action") == "set_blade_type", effect
    assert effect.get("blade_type") == "青ブレード", effect
    assert effect.get("duration") == "live_end", effect


def test_iconised_and_literal_spellings_agree():
    """The two spellings are the same card; the parse must not depend on which."""
    iconised = _effect(_NB4_025_ICONS)
    literal = _effect(_NB4_025_LITERAL)
    for field in ("action", "blade_type", "duration"):
        assert iconised.get(field) == literal.get(field), (
            field,
            iconised.get(field),
            literal.get(field),
        )


def test_icon_index_uses_the_base_palette_not_the_blade_palette():
    """b_heart03 is 青 (base palette) and would be 黄 under the blade palette.

    PL!N-bp4-025-L recolours to 青 — the literal text of the same card says
    「すべて[青ブレード]になる」 — so the base ordering is the one that is right.
    Reading it as the blade palette silently recolours to the wrong colour,
    which no assertion on `action` alone would catch.
    """
    effect = _effect(_NB4_025_ICONS)
    assert effect.get("blade_type") == "青ブレード"
    assert effect.get("blade_type") != "黄ブレード"


def test_second_iconised_card_recolours_to_purple():
    effect = _effect(_SP_BP4_023_ICONS)
    assert effect.get("action") == "set_blade_type", effect
    assert effect.get("blade_type") == "紫ブレード", effect


# --------------------------------------------------------------------------
# 3. Spaced numerals
# --------------------------------------------------------------------------
# 「コスト 10 以上」 with ASCII spaces around the number. Every number reader in
# the corpus expects the unspaced form.

_SD1_001 = (
    "{{jidou.png|自動}}このメンバーがコスト 10 以上の『蓮ノ空』のメンバーと"
    "バトンタッチして控え室に置かれたとき、エネルギーを2枚アクティブにする。"
)


def test_spaced_cost_limit_keeps_its_threshold():
    effect = _effect(_SD1_001)
    found = []

    def walk(node):
        if isinstance(node, dict):
            if "cost_limit" in node:
                found.append((node["cost_limit"], node.get("cost_limit_operator")))
            for value in node.values():
                walk(value)
        elif isinstance(node, list):
            for value in node:
                walk(value)

    walk(effect)
    assert found == [(10, ">=")], f"cost gate lost: {found}"


def test_spaced_and_unspaced_cost_texts_parse_identically():
    spaced = _effect(_SD1_001)
    unspaced = _effect(_SD1_001.replace("コスト 10 以上", "コスト10以上"))
    assert json.dumps(spaced, sort_keys=True, ensure_ascii=False) == json.dumps(
        unspaced, sort_keys=True, ensure_ascii=False
    )


def test_despace_leaves_name_spacing_alone():
    # Only spaces touching a digit are removed; a name reference keeps its space
    # (the engine compares names through `name_key`, which drops whitespace).
    assert normalize("コスト 10 以上のメンバー") == "コスト10以上のメンバー"
    assert normalize("手札の「渡辺 曜」を控え室に置く") == "手札の「渡辺 曜」を控え室に置く"
    assert normalize("カードを 2 枚引く") == "カードを2枚引く"


# --------------------------------------------------------------------------
# 4. Series from the API's work_title
# --------------------------------------------------------------------------
# `derive_series` sees only the card-number prefix, so every LL-* card fell to
# the bare 「ラブライブ！」 default. `work_title` is slash-separated exactly where
# the corpus stores newlines.


def test_joint_card_keeps_every_work():
    card = {
        "card_number": "LL-bp1-001-R＋",
        "work_title": "ラブライブ！虹ヶ咲学園スクールアイドル同好会/"
        "ラブライブ！スーパースター!!/ラブライブ！蓮ノ空女学院スクールアイドルクラブ",
    }
    assert series_from_card(card).split("\n") == [
        "ラブライブ！虹ヶ咲学園スクールアイドル同好会",
        "ラブライブ！スーパースター!!",
        "ラブライブ！蓮ノ空女学院スクールアイドルクラブ",
    ]


def test_abbreviated_work_title_is_expanded():
    card = {"card_number": "PL!N-bp4-012-R", "work_title": "虹ヶ咲"}
    assert series_from_card(card) == "ラブライブ！虹ヶ咲学園スクールアイドル同好会"


def test_non_work_titles_fall_back_to_the_prefix_table():
    # `その他` is the API's promo/other bucket and `AiScReam` is a unit; neither
    # is a work, so the prefix table decides, as it did before.
    assert series_from_card(
        {"card_number": "PL!N-bp1-001-R", "work_title": "その他"}
    ) == derive_series("PL!N-bp1-001-R")
    assert series_from_card(
        {"card_number": "LL-PR-004-PR", "work_title": "AiScReam"}
    ) == "ラブライブ！"
    assert series_from_card({"card_number": "PL!S-bp1-001-R"}) == "ラブライブ！サンシャイン!!"


def test_bare_work_title_still_matches_mus():
    """A μ's print must keep a series line that `card_series_matches_group` reads
    as μ's — a bare 「ラブライブ！」 line with none of the other work names."""
    series = series_from_card({"card_number": "PL!-bp3-004-P", "work_title": "ラブライブ！"})
    assert series == "ラブライブ！"


if __name__ == "__main__":
    from _runner import run_module

    sys.exit(run_module(globals()))
