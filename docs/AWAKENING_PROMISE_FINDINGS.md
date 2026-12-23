# Awakening Promise `PL!N-bp3-025-L` — findings and improvement options

Date: 2026-12-18 · Engine: Rust (`engine/`) · Bots: `v18` vs `v15` (see [HANDOFF_ML.md](../HANDOFF_ML.md))

## The card

> ライブ開始時: 自分のステージにいるメンバー1人の下にあるエネルギーカードを、好きな枚数
> エネルギーデッキに置いてもよい。そうした場合、ライブ終了時まで、そのメンバーは、
> これによって置いたエネルギーカード1枚につき、［赤ハート］［赤ハート］［赤ハート］を得る。

- Live, score 5, `need_heart` 1×heart01 + 5×heart02 + 3×heart03 + 4×heart0 (13 total,
  rank 87 of 409 lives by total requirement), special heart: draw 1.
- The ability is **optional and any-number**: move any number of **energy cards** from under
  **one** stage member back to the energy deck; that member gains **3 × heart02** per card
  moved, until live end.
- Nothing is spent: the energy returns to the energy deck. It is a pure conversion of
  under-member energy into hearts for the current live.

## Deck presence

| Corpus | Decks | Decks running AP |
|---|---|---|
| `tools/decklog/decks.txt` (real-player decks) | 7,276 | **116 (1.6 %)** |
| `web_ui/decks/*.txt` (checked in) | 1,267 files | **18 unique lists** (19 files, one duplicate) |

AP copy count in the 116 corpus decks: 1 copy ×25, 2 ×19, 3 ×11, **4 ×61**. It is a 4-of in
most decks that run it. All 116 corpus decks resolve against the current `cards.json`
(no missing card numbers).

## How specific the ability is

AP does nothing on its own: it only removes energy that some *other* card placed under a
member. Corpus-wide (`cards/abilities.json`):

- **33 cards** touch the `under_member` zone at all (place under, take out, copy from…).
- **16 base cards** can put an **energy card** under a member. They are matched by BASE
  number (`PL!N-bp3-001`), because rarity printings (`-P`, `-R＋`, `-SEC`, …) are the same
  card for deck-building and for the engine's `get_card_id`:

| Base card | AP decks running it (of 116) |
|---|---|
| `PL!N-bp7-007` | 90 |
| `PL!N-bp3-001` | 65 |
| `PL!N-pb1-011` | 64 |
| `PL!N-bp7-010` | 56 |
| `PL!N-bp7-005` | 51 |
| `PL!N-bp7-004` | 42 |
| `PL!N-bp7-017` | 36 |
| `PL!N-bp5-012` | 27 |
| `PL!N-bp8-001` | 27 |
| `PL!N-bp3-007` | 25 |
| `PL!N-bp8-005` | 24 |
| `PL!N-pb1-002` | 18 |
| `PL!N-bp8-027` | 12 |
| `PL!N-bp7-019` | 9 |
| `PL!N-bp5-008` | 5 |
| `PL!N-bp3-013` | 4 |

Every enabler is a 虹ヶ咲 (`PL!N`) card, and 70 of the 116 AP decks are pure
虹ヶ咲 (every card with a series is `PL!N`). AP is effectively a Nijigasaki
under-energy payoff.

Every deck that runs AP can feed it: **all 116 corpus AP decks** run at least one enabler
(min 2, median 7), and **all 18 checked-in AP decklists** do too (min 1). AP is a
build-around, never a random inclusion. The spread is still enormous - a deck with 2
enablers can stack maybe one energy on a member, the 33-enabler deck can stack many - and
that is the "large difference between the cards that can use it":

| AP decks | enablers per deck |
|---|---|
| 116 corpus decks | min 2, median 7, max 33 |
| 18 checked-in decklists | min 1, median 6, max 17 |

In the best deck (`bp8_KP7J0`: 13 enabler cards) a single member can stack several
energies, and 4 recycled cards already give **+12 heart02** — more than most members print
in total. (An earlier pass of this analysis matched only exact printings and therefore
reported zero enablers for many decks; that was the same-card-different-rarity trap, and
the base-number numbers above are the correct ones.)

## Ability levers (engine behaviour)

File: `engine/tests/test_modules/effects/energy/under_member/awakening_promise_per_recycled_energy_grants_hearts_pl_n_bp3_025_l_test.rs`
(14 tests, all passing) plus the AP block in `energy_and_member_under_sayaka_test.rs`.

| Lever | Values covered | Observable |
|---|---|---|
| Cards recycled | 1 / 2 / 3 / 4 | heart02 = 3 / 6 / 9 / 12 (linear, per card) |
| Answer granularity | all at once / one card per answer | both pay 3 per card moved |
| Decline | 0 | no energy moved, no hearts |
| Preexisting energy-deck card | 1 seeded | not counted (only cards this move moved) |
| Under-card type | energy vs member card | member card neither moves nor counts |
| Member chosen | centre / right | only that member gets hearts |
| Answer scope | 1 of 2, all, cross-member | first pick fixes the member |
| Heart colour | heart00/01/03/04/05/06 | all 0; only heart02 is granted |

### Defect found and fixed: the ability drained every member

Before this session the under-member selection was built over the **flat concatenation of
all three stage members' under piles**, and the reward targeted **every host** of a moved
card. One activation could therefore move energy from two members and give the full
3N hearts to both, although the card says 「メンバー1人」. The re-prompt also offered the
other members' remaining energy.

Fix (`engine/src/ability/choice/stage_discard.rs`): the first picked card fixes the member;
a multi-card answer is truncated to it, an answer may not name a card the prompt did not
offer, every re-prompt only offers what is left under it, and the host recorded for the
reward is therefore a single member. The new test
`the_selection_is_scoped_to_the_member_the_first_energy_came_from` failed before the fix
(offered `[0, 1]`, expected `[0]`) and passes after; a second test
`one_answer_spanning_two_members_moves_only_the_first_members_cards` pins the multi-index
form. A `[UNDER_MEMBER_MOVE] moved=… hosts=…` debug line was added for the next
investigation.

## Bot levers (arena)

Method: 8 real corpus AP decks, mirrored (same list both seats), 12 games per deck,
seed 11, `bot_arena --batch`, both seat orientations. `ap1`/`ap2` in the sample are the
same list (netdeck), so that archetype is weighted twice.

Baseline `v18` vs `v15`:

| Orientation | v18 score |
|---|---|
| v18 = P1 | 55/96 = 57.29 % |
| v18 = P2 | 45/96 = 46.88 % |
| **both seats pooled** | **100/192 = 52.08 %** |

That is the expected `v18` ≈ +3–4 pp edge over `v15`; the AP decks neither hide nor inflate it.

Knob sweep on the same 8-deck sample (`6 games/deck`, seed 11, v18 = P1; each row is
paired deal-for-deal against the baseline's first 6 games, n = 48, exact sign test).
These are screening numbers, not promotions: no lever is significant at this n.

| Lever | v18 score | Paired vs baseline | p (exact sign) |
|---|---|---|---|
| `V18_DETS=8` | 27/48 = 56.2 % | +3/−5 | 0.727 |
| `V18_TOPK=5` | 26/48 = 54.2 % | +0/−3 | 0.250 |
| `V18_GAP=0.08` | 23/48 = 47.9 % | +3/−9 | 0.146 |
| `V18_GAP=0.30` | 26/48 = 54.2 % | +3/−6 | 0.508 |
| `V15_NO_PAIR_RESIDUAL=1` | 30/48 = 62.5 % | +5/−4 | 1.000 |
| `V15_PAIR_RESIDUAL_W=0.25` | 31/48 = 64.6 % | +4/−2 | 0.688 |
| `V15_PAIR_RESIDUAL_W=0.75` | 26/48 = 54.2 % | +2/−5 | 0.453 |

All 18 unique checked-in AP decklists, 12 games each, both seats:
**159.5/312 = 51.12 %** for `v18` against `v15` (P1 49.77 %, P2 53.85 %). The spread per
deck is large (2/12 … 11/12), as expected for 12-game cells.

Full real-player corpus: all **116** AP decks from `tools/decklog/decks.txt`, 3 games each,
one seat (v18 = P1): **201/348 = 57.76 %**, 0 timeouts. The P1 seat is worth ~+5 pp on its
own (the 8-deck both-seat sample split 57.3 % / 46.9 %), so this is a seat-specific number,
not a strength estimate.

### Does the bot actually take the bonus?

Yes at the resolution prompt, and there was a projection defect on the way there.

`engine/tests/unit_tests/bot_awakening_promise_choice_tests.rs` drives the REAL choosers on
the AP prompt:

- `choose_choice_action` (used for every pending choice in a real game) recycles the cards
  and ends with the full heart bonus, for 2 under-energy (heart02 ×6) and 4 (×12).
- `choose_choice_action_fast_proj` (used inside the live-set projection) does the same.

The projection had a defect after that point: `project_live_start_full` resolves at most 3
prompts, one per answer, and the deferred 「そうした場合」 gate re-ran the heart gain after
every single-card answer. The final modifier therefore reflected only the LAST answer:
4 under-energy was projected as 1 energy of hearts (`board` red 3 instead of 12, `p_pass`
0 in both the 0-energy and 4-energy projections). Fix in `live_solver.rs`: when the pending
prompt is a count-0 under-member select, the projection answers the whole chain in ONE
multi-card selection (the same shape the engine tests use), so the gate runs once with the
complete moved set. `the_live_set_projection_credits_a_long_any_number_chain` failed before
(0 vs 0) and passes after (strictly higher with 4 energy).

### Dose-response: making the ability stronger

`cards/ability_dials.json` now has `awakening_promise_heart_per_energy`
(`path: effect.actions.1.count`, doses 0/1/3/6 = hearts per recycled card, 12 games per
dose, seed 213, `empty_select_is_skip` metric: an empty "Done" answer counts as skip).

First run on `13010L` (AP ×4, 6 enabler cards): **completely flat - the four audit traces are
byte-identical** and contain zero under-member prompts. AP was set 12 times in 12 games but
never while energy was under a member. That deck cannot exercise the lever at all.

Second run on the purpose-built fixture `web_ui/decks/_ap_probe_deck.txt` (AP ×4 plus 4×
each of the 12 strongest under-energy enablers, 48 members + 12 lives): the prompt DOES
occur, and the take/skip curve is monotone in the payoff:

| Hearts per card (dose) | under-member prompts | take | done/skip | activations | cards recycled | AP set clicks |
|---|---|---|---|---|---|---|
| 0 | 3 | 2 | **1** | 2 | 2 | 17 |
| 1 | 3 | 3 | 0 | 3 | 3 | 17 |
| 3 (printed) | 8 | 8 | 0 | 7 | 8 | 19 |
| 6 | 13 | 13 | 0 | 11 | 13 | 22 |

So the bot does take the bonus, and the one refusal happens only at dose 0 (no hearts): at
every positive dose it never declines. As the payoff grows the bot also reaches the ability
more often (2 → 3 → 7 → 11 activations, AP set clicks 17 → 22), though games diverge across
doses so those totals are not paired. Chains are short in practice (≈1 card per activation),
which is why the old 3-prompt projection cap rarely bound in real games - but it did bind
at 4 under-energy (see the projection fix above).

The avoid side is not reachable through this lever: recycling energy is never a loss by
itself (the energy returns to the energy deck and the hearts are a free gain), so a
non-negative dose gives the bot nothing to avoid. The single dose-0 skip is the closest
observation. A true avoid test needs a host whose under-cards are worth more than the
hearts (e.g. a per-under-card constant); the current pool has no such payoff large enough
to be a fair test.

## What players do with it (community sources)

The card's own wiki page states the same shape the engine tests found: base value is poor
(13 hearts for score 5), it has no enabler of its own, so a deck must be built around
"place energy under a member", and the number of such cards is limited
(`wikiwiki.jp/llocardgame`, PL!N-bp3-025 Awakening Promise).

The most concrete community use is requirement reduction, not heart padding:

- `captain23` (サブカル運送, "ラブカ Awakening Promise デッキ" and "Awakening Promise 4.0"):
  one recycled energy turns the 13-heart live into a 10-requirement live, two into 7, three
  into 4; "with the second energy released at live start, Awakening Promise is effectively
  5 score / 7 hearts". They pair it with red/grey sources (`サイコーハート`) and warn that
  `Love U my friends` (no grey) wastes the stocked energy.
- `さーな` (note, "【ラブカ】5弾 虹パ！"): same 13 → 10 → 7 → 4 ladder; notes that stacking
  several energies was hard at release and the 虹ヶ咲 Premium Booster added cards that
  place several at once, which widened the card's range.
- `Ozzz3333` (note, budget Ayumu deck): the line is 4 → 9 → 15 cost Ayumu, then play AP;
  turn 5 uses AP's three red hearts together with a blade grant to sing a 10-point live
  with two misses allowed. The article also stresses that 「エネルギー置き場」 (energy zone)
  and 「エネルギーデッキ」 (energy deck) are different zones.
- A 2026 score-efficiency ranking (note, ジャーマネ) puts AP #1 of 196 live cards at its
  maximum efficiency, 1.25 = score 5 ÷ 4 remaining hearts, i.e. the 3-energies-peeled line.

## Possible improvements

1. **Benchmark coverage.** AP appears in none of the 6 core benchmark decks and only in
   `bp8_KP7J0` of the BP08 holdouts. Add at least one enabler-rich AP deck (`13010L`,
   `2R2NKE`, `YBC2U`, `bp8_KP7J0`) to the standing suite so AP is exercised by every bench.
2. **Join deck lists on BASE card numbers.** The first pass of this analysis
   matched exact printings and concluded that many AP decks run no enabler;
   with base-number matching every AP deck has at least one. Any corpus
   statistic has to treat `-P`, `-R＋`, `-SEC` … as the same card (the engine's
   `get_card_id` already does).
3. **One under-member implementation.** The flat pooled path
   (`place_energy_under_member`) and the member-first path (`resolve_from_under_member`)
   do the same 「メンバー1人の下から」 job differently; the scoping bug lived only in the
   former. Consolidating them removes the class of bug, not just this instance.
4. **Prompt hygiene.** The first under-member prompt sets no `filtered_indices` (the
   re-prompt does). Action generation hides non-energy cards through `card_type`, but a UI
   that ignores it will show member cards that cannot be selected. Setting the filter to
   the energy indices makes the prompt self-describing.
5. **A dial for AP.** Add an entry to `cards/ability_dials.json` with
   `path: ["effect", "actions", 1, "count"]`, doses 0…6, on an enabler-rich deck. The
   fast projection chooser has no under-member arm (`choice_eval.rs` handles Stage/Hand,
   then falls back to a 4-candidate one-step eval), so a flat take-rate curve would show
   that the live-set projection does not price the 3-hearts-per-energy payoff.
6. **Diagnostics.** `[UNDER_MEMBER_MOVE] moved=… hosts=…` is now logged at debug level from
   `move_from_under_member`, so the next investigation can read the count and hosts from a
   targeted `RUST_LOG` run instead of re-deriving them.
7. **Bound the any-number search.** 「好きな枚数」 is resolved one pick at a time with a
   re-prompt after each, so a member holding k energies exposes a k-deep chain of
   branching choices (subsets/orders) inside every determinization × rollout. One batch
   process on an AP deck sat inside a single decision for over ten minutes and had to be
   killed (the per-game timeout cannot interrupt one decision). A single "choose k" action,
   or a solver rule that evaluates the whole chain once, would remove the blow-up. This is
   a hypothesis for the stall (the deck runs AP ×4 with 5 enablers), not a proven cause;
   it is not AP-specific in mechanism but AP is exactly the kind of card that triggers it.

## Repro

```powershell
# engine behaviour
cd engine
$env:CARGO_TARGET_DIR="C:/Users/trios/AppData/Local/Temp/rabuka_target"
cargo test --test effects_tests awakening_promise -- --test-threads=1

# full suite (the gate)
cargo test --tests

# arena baseline (batch decks live in $env:TEMP\opencode\ap_pair_a.json)
cargo run --profile arena --bin bot_arena -- --batch $env:TEMP\opencode\ap_pair_a.json
```
