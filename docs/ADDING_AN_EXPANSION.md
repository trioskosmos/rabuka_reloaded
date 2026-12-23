# Adding a new expansion pack

End-to-end procedure for importing Love Live OCG cards into the engine.

**Start here:** `python cards/refresh.py`. Everything below is either background for
when it fails, or the field-level knowledge that must not be guessed. The command
sequence used to live in this document as prose and in muscle memory, which is how a
re-download once shipped without `compile_cards.py` (the engine kept serving the old
pool) and once dropped the `faq` of 415 cards (nothing failed — an empty list is valid).
`refresh.py` is that prose, executed, in the one order that works.

---

## 0. What you are actually touching

```
cards/cards.json                      master card database (source of truth)
cards/abilities.json                  GENERATED - never hand-edit
cards/build/cards.bin{,.z}            GENERATED
cards/build/abilities.bin.z           GENERATED
cards/build/generation_manifest.json  GENERATED
engine/src/core/cards_gen.rs          GENERATED (gitignored)
engine/src/ability/abilities_gen.rs   GENERATED, checked in (bytecode the engine loads)
engine/src/ability/*_decoder_gen.rs   GENERATED, checked in - edit core/card/{condition,effect}.rs instead
docs/ABILITY_MATRIX.md                GENERATED
docs/ABILITY_FAMILIES.md              GENERATED (only with `test_inventory.py --families`)
docs/GROUP_TREE.md                    GENERATED
engine/tests/TEST_{COVERAGE,QUALITY,INVENTORY}.{md,json}   GENERATED
web_ui/img/cards_webp/<card_no>.webp  art the web UI loads (local mirror, keyed by card number)
cards/images/<EXP>/<card_no>.png      raw art for the cards that were transcribed by hand
```

The engine never parses `cards.json` at runtime. It loads a compact blob plus ability
bytecode, so **a new pack is not "done" until the artifacts are regenerated** or the
cards simply will not exist at runtime.

`web_ui/img/cards_webp/` is a separate mirror: `cards.json` only stores the upstream
`img` URL, so new cards render blank until their webp is fetched.

---

## 1. The one command

```bash
python cards/refresh.py                  # regenerate artifacts from cards.json
python cards/refresh.py --import BP08    # scrape one expansion, then regenerate
python cards/refresh.py --redownload     # pull every expansion, diff, install, regenerate
python cards/refresh.py --check          # verify only; writes nothing; non-zero on drift
python cards/refresh.py --test           # ...and run cargo test --tests
python cards/refresh.py --images-only    # just fetch card art the web UI is missing
```

`--check` is the CI-shaped mode: it runs the extractor with `--validate-only` and the
inventory with `--check`, neither of which writes. Use it before committing anything.

The steps it runs, in order, and why the order is fixed:

| # | step | consumes | produces |
|---|---|---|---|
| 1 | `normalise_names.py` | `cards.json` | `name_key` on every card (**writes cards.json**, so it goes first) |
| 2 | `compile_cards.py` | `cards.json` | `cards.bin.z`, `cards_gen.rs` |
| 3 | `ability_extraction/extract_card_abilities.py` | `cards.json` | `abilities.json`, bytecode, `abilities_gen.rs`, both decoders |
| 4 | `test_inventory.py --families` | `cards.json` + `abilities.json` | `ABILITY_MATRIX.md`, `ABILITY_FAMILIES.md`, `TEST_*` |
| 5 | `gen_group_tree.py` | `cards.json` + the Rust mapping | `GROUP_TREE.md` |
| 6 | `fetch_missing_images.py` | `cards.json` + network | missing `.webp` |

Two details that used to be wrong here:

- Step 4 needs `--families`. Plain `test_inventory.py` updates the inventory and
  `ABILITY_MATRIX.md` but leaves `ABILITY_FAMILIES.md` stale, and nothing complains.
- Step 6 needs Pillow. If no interpreter on the machine has it, the step says so and
  the run continues — art is the one artifact whose absence does not break the engine.
  `--images-only` fetches just the art once you have installed it.

### Build with one interpreter, and record it

`zlib.compress` output depends on the zlib **build**, not just the level: CPython 3.14
bundles zlib-ng, whose output for the same blob is ~70 bytes shorter than CPython
3.13's. `generation_manifest.json` records the zlib and CPython that produced each
artifact, and `--check` compares the **decompressed** payload against a fresh
compile, so a different zlib build prints a note instead of a false corruption
alarm (CI runs plain zlib, the committed blob was written by zlib-ng). Still run
the build steps under a consistent interpreter: regeneration recompresses with
whatever is on PATH and rewrites the manifest. The art step may use a different
one, because art is not a build input.

### What `--check` actually verifies

| gate | catches |
|---|---|
| build provenance | `cards.bin.z` does not decompress to a fresh compile of `cards.json` — the engine is serving a stale pool (a different zlib build is a note, not a failure) |
| parser round-trip | the extractor's validation issues exceed `validation_baseline.json` |
| inventory freshness | `TEST_*.{md,json}` / `ABILITY_MATRIX.md` not regenerated after a corpus change |
| name_key freshness | a card added by hand is missing `name_key` |
| card art parity | a card in `cards.json` has no `.webp` |

The provenance gate recompiles in-process rather than trusting
`generation_manifest.json`: its top level is a **single slot shared by both
compilers** — `compile_cards.py` and `compile_abilities.py` both write it, so after a
full run the top level describes whichever ran last (D130 keeps per-compiler
sections under `compilers.abilities` / `compilers.cards`, which `refresh.py` and
`build.rs` now read for the cards/abilities facts respectively). That is also why
`refresh.py`'s step order is fixed rather than configurable.

---

## 2. Importing one new expansion

```bash
python cards/refresh.py --import BP08 --no-images   # corpus + artifacts, no art
python cards/refresh.py --import BP08               # ...and fetch the art
```

Underneath, `--import` runs `cards/scrape_expansion.py <CODE>`, which **merges** into
`cards.json` and reports `new / already present & identical / changed`.

The expansion code is in the browser URL (`?expansion=<CODE>`). Codes in use: `BP01`–`BP07`
(boosters), `PBLL`, `PBLL02`, `PBLS`, `PBSP`, `PBSP02`, `PBN`, `PBHS` (premium boosters),
`NSD01/02`, `SPSD01/02`, `SSD01`, `HSSD01`, `PLSD01` (starters), `PR`, `CLHS01`.

**The card-number prefix is a different thing from the expansion code and is not
guessable from the product name:**

| Expansion | Product | Card numbers |
|---|---|---|
| `PBLL` | プレミアムブースターラブライブ！ | `PL!-pb1-*` |
| `PBLL02` | プレミアムブースターラブライブ！DUO | `PL!-pb2-*` **and** `PL!-bp3/bp4/bp5-*`, `PL!-sd1-*` |
| `PBSP02` | プレミアムブースターラブライブ！スーパースター!!DUO | `PL!SP-pb2-*` |

`PBLL02` mixes four numbering schemes (79 `pb2`, 9 `bp3`, 8 `bp4`, 5 `bp5`, 5 `sd1`) —
new cards plus reprints numbered inside their original sets. **Never infer the set from
the card number.**

---

## 3. Refreshing the whole corpus (and detecting API drift)

```bash
python cards/refresh.py --redownload
```

That is four operations, and the split matters:

1. `redownload_all.py --merge-missing` — every expansion into
   `cards/cards_redownload.json` + the raw payloads in `cards/_redownload/raw_details.json`.
   It **never writes `cards.json`**, so there is always a file to diff against.
2. `diff_redownload.py` — card-set delta, blade-heart vocabulary, per-field diffs,
   ability-text diffs. Runs *before* the install, because it compares against the
   corpus still on disk.
3. install: `cards.json` is copied aside to
   `cards/_redownload/cards_before_<timestamp>.json`, then replaced.
4. the full §1 regeneration.

Two carry-overs keep the replacement safe, and both exist because the naive version
lost data:

- **`--merge-missing`** carries over cards the list endpoint has stopped returning
  (as of 2026-10 it returns nothing for `PL!HS-pb1-004` … `-016` while still serving
  `-004-R`). Without it the download is not a superset and 25 cards vanish.
- **`faq` is carried over unconditionally.** Rulings are not in the card-list API —
  they are curated into `cards/qa_data.json` and attached per card in `cards.json`,
  which makes `cards.json` the only copy. A rebuild starts every entry at `faq: []`
  and nothing fails, because an empty list is valid. The 2026-10 swap lost 415 cards'
  rulings this way. `--prev <file>` points the carry-over at a different corpus when
  you are not replacing `cards.json` itself.

`--codes` on `redownload_all.py` restricts the pull to some expansions. **That output
is a PARTIAL corpus and must never be installed** — it would delete every other card.

---

## 4. Field mapping (the part that will silently corrupt data if guessed)

Derived by diffing all 2372 cards we already owned against this API. Base hearts,
member cost, member blade and live score matched with **0 mismatches**; the rest:

| Local field | API source | Notes |
|---|---|---|
| `card_no` | `card_number` | keeps fullwidth `＋` |
| `img` / `_img` | `picture` | `_img` = `img/cards/<picture>`; the filename uses `2` for `＋` |
| `name` | `card_name` | display string, keeps its spacing; **store verbatim** |
| `name_key` | — | derived, not scraped: `name_key()` (whitespace stripped, `＆`→`&`). Backfilled by `normalise_names.py` |
| `product` | `expansion_name` | **strip `-` and whitespace**: ブースターパック MELLOW MOMENT → ブースターパックMELLOWMOMENT |
| `type` | `card_kind` | メンバー / ライブ / エネルギー |
| `series` | `work_title` | derived, see 4.2 |
| `unit` | `unit_name`, else `group_name` | derived, see 4.2 |
| `rare` | `rare` | verbatim; the API mixes halfwidth `+` with fullwidth `＋` between sets |
| `ability` | `text` | icon tokens → `{{file\|label}}` |
| **メンバー** `cost` | `cost` | |
| **メンバー** `base_heart` | `heart01`..`heart06` | zero values omitted; `heart0` (無) is **not** included |
| **メンバー** `blade` | `attack` | omit when `-` |
| **メンバー** `blade_heart` | `blade_heart` | |
| **ライブ** `score` | **`blade_heart`** | the fields are **inverted** for live cards |
| **ライブ** `need_heart` | `heart0`..`heart06` | **includes** `heart0` (無) |
| **ライブ** `blade_heart` | **`attack`** | |
| `special_heart` | `cost` | スコア/ドロー specials; emitted when present |
| `rare_list` | — | groups prints sharing a **card number**, not a name |
| `faq` | — | not in this API at all, see §3 |

Values are stored **verbatim**. The old scraper normalised some of them
(`lilywhite`→`lily white`, `L`→`SECL`, `＆`→`&`) and the 2026-10 re-download showed the
API had since fixed most of them upstream, so the normalisation was both redundant and
lossy. The only derived fields are `name_key`, `product`, `series` and `unit`.

### 4.1 The palette traps

**Blade-heart palette ≠ base-heart palette.** Measured over ~800 sampled cards:

| Colour | base (`base_heart`/`need_heart`) | blade (`blade_heart`) |
|---|---|---|
| 桃 | `heart01` | `b_heart01` |
| 赤 | `heart04` | `b_heart02` |
| 黄 | `heart05` | `b_heart03` |
| 緑 | `heart02` | `b_heart04` |
| 青 | `heart03` | `b_heart05` |
| 紫 | `heart06` | `b_heart06` |
| 無 | `heart0` | `b_heart07` |

Deriving blade hearts from the base table produces a card that is quietly wrong — it
compiles, it loads, it just grants the wrong colour. Keep the two tables separate
(`BASE_HEART_IDX` / `BLADE_HEART_IDX` in `cards/scrape_expansion.py`).

**`b_heart07` counts PAIRS, not hearts.** The engine doubles it
(`engine/src/turn/live/cheer.rs`: `if *color == HeartColor::Heart00 { count * 2 }`),
so the printed 「無2」 is stored as `{"b_heart07": 1}`. `parse_blade_heart` derives the
value from the printed number (`count // 2`) and raises on an odd count — the encoding
cannot express 「無1」 or 「無3」. The whole pool prints 無2, which is why a hardcoded
`1` survived so long.

**There is a THIRD palette: inline blade-heart icons.** When the API writes a blade
heart *inside ability text* it uses `{{blade_heart03.png|b_heart03}}`, and that index
follows the **base** ordering (桃緑青赤黄紫) — not `BLADE_HEART_IDX` (桃赤黄緑青紫).
`b_heart03` is 青 in text and 黄 in the `blade_heart` field. Confirmed against the
pre-iconisation text of all three cards that use the form. See
`BLADE_HEART_ICON_COLOUR` in `cards/ability_extraction/parser_utils.py`.

**Live cards invert two fields.** For a live card the API's `blade_heart` holds the
*score* and `attack` holds the *blade hearts*.

### 4.2 Series and unit derivation

`series` comes from the API's `work_title`, not from the card number. It is
slash-separated exactly where the corpus stores newlines:

```
ラブライブ！虹ヶ咲学園スクールアイドル同好会/ラブライブ！スーパースター!!
  -> "ラブライブ！虹ヶ咲学園スクールアイドル同好会\nラブライブ！スーパースター!!"
```

`engine/src/ability/util.rs::card_series_matches_group` reads those lines as
**substrings**, so a bare 「ラブライブ！」 line matches μ's and nothing else. Deriving
from the card-number prefix (`derive_series`) collapsed all 72 `LL-*` cards — the
μ's-era prints and every cross-group joint card — to that bare default and silently
stopped them matching Aqours / 虹ヶ咲 / Liella! / 蓮ノ空.

`derive_series` survives only as the fallback for values that are not work titles:
`その他` (the promo/other bucket), a bare unit name (`AiScReam`), and an empty title.
`虹ヶ咲` is the one abbreviated title and is expanded via `WORK_TITLE_ALIASES`.

`unit` has a similar trap: `unit_name` is empty for every card whose only affiliation
is a unit that doubles as a group — Saint Snow, A-RISE, Sunny Passion, いきづらい部！.
Leaving `unit` empty made `『Saint Snow』` filters match nothing (37 cards).
`derive_unit` falls back to `group_name` unless every slash-separated part is one of
`MAIN_GROUPS`; `fill_missing_units` recovers the last stragglers from sibling prints.

Run `python cards/gen_group_tree.py` (step 5 of §1) after any corpus change and read
`docs/GROUP_TREE.md`: it shows which series map to a group and which units carry which
spellings. `(UNMAPPED)` there means the engine's `map_series_to_group` has no arm for
that series.

### 4.3 Icon vocabulary and numerals

`text` arrives as plain Japanese with `[...]`/`【...】` tokens. They become
`{{file.png|label}}`. Labels are **not** the file stem: `heart_00.png` is labelled
`heart0`, and `icon_all.png` is labelled `ハート`. Both forms are already in the DB
and the parser matches on the whole string, so a "tidier" label breaks extraction.

The API used to leave `[桃ブレード]` … `[紫ブレード]` literal. It has since started
iconising them as `{{blade_heartNN.png|b_heartNN}}` (see 4.1) — the parser accepts both
spellings, and `test_api_format_drift.py` pins that they parse identically.

**Numerals can arrive space-padded.** 「コスト 10 以上」 instead of 「コスト10以上」.
Every number reader in the parser was written against the unspaced form and the miss is
silent — `PL!HS-sd1-001-SD` lost its `cost_limit: 10` gate and its conditional trigger
became unconditional. `_despace_digits` in `parser.py` strips only spaces that touch a
digit, once, at parse entry, so no individual regex has to know. Exactly one card in
2700 has the spaces; it is a one-off typo, not a format change, but it is still handled.

---

## 5. Why the old scrapers stopped working

This is the part that will bite you next time. Two independent scrapers broke for the
same reason: **the site was rebuilt onto a JSON API.**

The old `llocg_db/database.py` still runs — it just returns nothing:

| Its call | Result |
|---|---|
| `GET /cardlist/cardsearch_ex?expansion=..&limit=100` | HTTP 200, but **zero** `card="..."` matches |
| `POST /cardlist/detail/` with `cardno=` | **HTTP 404 for every card** |
| scrape of `<a class="productsList-Item">` on `/cardlist/` | 0 matches |

Verified against **BP07, a set we already had**, not a guess. The scraper that used
them (`scrape_all.py`) is archived in `cards/archive/` — kept only for its
`download_and_convert` reference implementation, which `fetch_missing_images.py`
matches (WEBP, quality 90).

The working endpoints are declared by the `PWOCG_CFG` object inlined in any cardlist
page. Read it first when the site changes again:

```powershell
$r = Invoke-WebRequest "https://llofficial-cardgame.com/cardlist/searchresults/?expansion=PBLL02" -UseBasicParsing
$c = $r.Content; $i = $c.IndexOf("var PWOCG_CFG"); $c.Substring($i, 1200)
```

`apiBase` = `https://llofficial-cardgame.com/manage`, endpoints:

| Endpoint | Use |
|---|---|
| `GET /manage/card-list-user/list?title=<CODE>&page=N&per_page=100&sort=no` | card list; `total` is authoritative |
| `GET /manage/card-list-user/detail?id=<numeric id>` | full card. **Keyed by numeric `id`, not card number** |
| `GET /manage/card-list-user/products` | product list — returns product SLUGS, not the codes `list` accepts |
| `GET /manage/card-list-user/createSearchForm` | the `title` master is the only authoritative code list |

There is no "give me all cards" call — page through `list` until `len == total`.

---

## 6. Read the two reports, do not skip them

`extract_card_abilities.py` prints a **MISSING MECHANICS ANALYSIS** and a
**validation** block. For PBLL02 it found 4 rule mismatches + 1 validation issue on the
first run. These are the actual work items:

```
Total abilities checked: 985
Total mismatches found: 4
>> distinct_name   PL!-pb2-018-P＋   distinct card names required but no distinct field
>> card_identity   PL!-pb2-041-L   card treated as N but no set_card_identity
>> all_blade       PL!-pb2-001-PP   ALL blade / any-colour handling but no all_blade_timing
>> or_location     PL!-pb2-038-L   OR location pattern but fewer than 2 locations
  GROUP FILTER ISSUES: PL!-pb2-042-L  missing group_names ('西木野真姫')
```

Do not convert these to `#[ignore]`, delete them, or weaken assertions. A gap is
**fixed end-to-end** — add the parser pattern, regenerate, add the engine branch, make
the test assert the card's full printed behaviour.

`python cards/pipeline_report.py` is the wider dashboard: action/condition histograms,
suspicious parses, emitted-key audit against `engine/src/core/card/*.rs`, and abilities
with no test coverage.

### Verifying a parser change was output-neutral

```bash
python cards/ability_extraction/extract_card_abilities.py
git diff --numstat cards/abilities.json   # must show only generated_at / engine_commit
```

This is the only reliable check that a refactor changed nothing. No test caught the
`action_047` incident recorded in `cards/ability_extraction/PARSER_NOTES.md` — the
byte-diff did.

---

## 7. The scripts, and which ones you should run

`refresh.py` is the only entry point you normally need. The rest are either libraries
it calls or diagnostic tools you reach for when something is wrong.

| Script | Role |
|---|---|
| **`refresh.py`** | **the driver — start here** |
| `scrape_expansion.py` | import one expansion (library + CLI; `--dry-run`, `--no-images`) |
| `redownload_all.py` | full API pull into a separate file (`--rebuild` offline, `--merge-missing`, `--prev`) |
| `diff_redownload.py` | what changed between the pull and the corpus |
| `compile_cards.py` | `cards.json` → `cards.bin.z` + `cards_gen.rs` |
| `ability_extraction/extract_card_abilities.py` | `cards.json` → `abilities.json` + bytecode + decoders (`--validate-only`, `--check`) |
| `test_inventory.py` | coverage inventory + `ABILITY_MATRIX.md` + `TEST_*` (`--check`, `--families`) |
| `gen_group_tree.py` | `GROUP_TREE.md`; also cross-checks the two Rust series→group copies |
| `fetch_missing_images.py` | card art the web UI is missing (`--check`) |
| `normalise_names.py` | backfill `name_key` (`--check`) |
| `scrape_qa.py` | append new official Q&A to `qa_data.json` |
| `pipeline_report.py` | diagnostics dashboard; exit 1 on unknown emitted keys |
| `audit_field_coverage.py`, `audit_fixture_annotations.py`, `audit_id_in_assert.py`, `jidou_test_audit.py`, `gen_pbl02_card_table.py` | test-quality audits, run on demand |
| `compile_abilities.py`, `generate_effect_decoder.py`, `generate_condition_decoder.py`, `build_lib.py`, `generator_types.py` | internals of step 3; not called directly |
| `_resolve.py`, `deck_compression.py`, `audit_vs_official.py` | one-off helpers |

Do **not** hand-edit `condition_decoder_gen.rs` / `effect_decoder_gen.rs` — they are
generated. Edit the Rust enum they read (`engine/src/core/card/condition.rs`,
`engine/src/core/card/effect.rs`) or the generator.

---

## 8. CI

`.github/workflows/engine-tests.yml` runs `cargo test --tests --locked` and
triggers on any change to `cards/cards.json`, `cards/abilities.json`, the
`ability_extraction/` tree, the compilers, or `generation_manifest.json`.
`cards/test_inventory.py --check` is a separate inventory gate.

A pack import that leaves the suite red will fail CI on push.

---

## 9. Commit contents

Commit these together — the generated artifacts and the source data must land in the
same commit or the tree is broken for everyone else:

```
cards/cards.json
cards/abilities.json
cards/build/cards.bin.z
cards/build/abilities.bin.z
cards/build/generation_manifest.json
engine/src/ability/abilities_gen.rs
engine/tests/TEST_COVERAGE.md
engine/tests/TEST_QUALITY.md
engine/tests/TEST_INVENTORY.{md,json}
docs/ABILITY_MATRIX.md
docs/ABILITY_FAMILIES.md
docs/GROUP_TREE.md
web_ui/img/cards_webp/*.webp
```

Not committed: `engine/src/core/cards_gen.rs` and `cards/build/cards_gen.rs` are
gitignored and rebuilt by `compile_cards.py`. `cards/_redownload/` is scratch.

---

## 10. Quick checklist

- [ ] Expansion code confirmed from the URL; card-number prefix **not** assumed
- [ ] `refresh.py --import <CODE>` (or `--redownload`) run to completion
- [ ] `git diff --numstat cards/cards.json` — the card delta is what you expect
- [ ] MISSING MECHANICS report read; every entry assigned work
- [ ] `docs/GROUP_TREE.md` re-read: no unexpected `(UNMAPPED)` rows, no new unit spellings
- [ ] `refresh.py --check` clean
- [ ] `refresh.py --test` green, or each failure traced to a named mechanic
- [ ] Parser changes proved output-neutral by `git diff --numstat cards/abilities.json`
- [ ] Generated artifacts committed alongside `cards.json`
