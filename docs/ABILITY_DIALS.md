# Ability dials — parametric dose-response for bot calibration

## Idea

Reading games finds *that* the bot mispicks; winrate A/Bs measure *whether*
a fix helps. Dials measure *how much* the bot misprices, in the card's own
units. For an ability with a numeric knob (payoff amount, cost amount,
look/draw count, condition threshold, need delta), sweep the knob from
harmful through neutral to very rewarding, run the bot, and plot whether
it takes / seeks / avoids the behaviour as a function of dose. Compare
the bot's indifference point against the theoretical breakeven:

- **Flat curve** → the evaluator is blind to that payoff (looks at 0, or
  never sees the condition term). Dose magnitudes don't matter until the
  payoff becomes visible in-sim.
- **Saturating curve** → payoff is visible but the leaf compresses its
  value (e.g. hand-value band 0.015–0.06), so behaviour flips on sampled
  noise instead of magnitude.
- **Crossing offset** → systematic mispricing with a size: "the bot prices
  1 active energy above 2 blades" is actionable in a way "bot declined
  sometimes" is not.

Dose curves are also far lower-variance than winrate A/Bs: ~100 conditioned
prompts per point from a dozen games beat thousands of games for detecting
*decision* changes. Winrate still decides promotion — dials decide where
to aim.

## Registry: `cards/ability_dials.json`

One entry per dial. Fields:

- `id`, `card_no`, `ability` (ab# index used for selector matching),
  `path` — JSON path into the `unique_abilities` entry's `effect` tree
  (`["effect","look_action","dynamic_count","calculation_value"]` etc.).
  Path segments may be dict keys or list indices.
- `doses` — absolute values to set at `path`, spanning negative→positive
  where the field type allows (beware u8-backed fields: negative doses may
  clamp in the bytecode compiler; prefer cost-side knobs for the negative
  side).
- `decks`, `games`, `seed` — corpus decks containing the card (verify with
  `Select-String web_ui/decks/*.txt <CARD>`), mirror audits.
- `conditions` — env maps run per dose (`{"off": {}, "on": {"V15_X": "1"}}`
  compares an evaluator arm's curve against baseline).
- `metric` — prompt matcher over audit decisions: `phases`, `kinds`
  (pending-choice variant names), optional `zone`, `desc_contains`
  (substring of `description_en`), and `bucket`:
  `none` | `hand_size_11` (le11/ge12 — isolates the 12-candidate-cap
  artifact) | `turn_le2`.
- `theory` — expected curve shape written BEFORE running. A curve that
  contradicts theory is the finding; record it, don't retrofit.

Seed dials: `honoka_dig_look` (pilot, measured), `pay_energy_blades`,
`tutor_look_count`, `yuna_energy_place_count` (cycle idx 606).

### Measured: `yuna_energy_place_count` (2026-12-10)

Dose sweep N ∈ {0,1,2,3} on the place-count knob, 6 corpus decks
(1227SY/12H6WC/132TK/1393S0/152EPW/15ZQTJ), 12 games each, seed 211:
pay-rate of "Pay 1 energy" prompts flat 100% at every dose — and across
all phases in the audits the bot skipped pay-energy **0/82** times. The
placement-count knob therefore cannot discriminate pricing: paying is
(near-)unconditionally dominant inside Performance (paid energy
reactivates next Active phase), so the interesting dial for this family
is cost-side (energy paid) or a skip-forcing state, not payoff-side.
Lesson recorded for future dials: verify the behaviour has variance at
the printed dose before sweeping.

### Measured: `dododo_place_count` (2026-12-10) — flat

Doses N ∈ {0,1,2,3} on the place count, 6 corpus decks, 12 games each,
seed 211. Custom extraction (live-set decisions carry
`pending_choice=false`; grouped `SelectLiveCard` clicks per
game/turn/seat): sets containing ド！ド！ド！ 30.8% / 30.9% / 30.6% /
31.6% of episodes; pick share 12.4% / 12.3% / 12.1% / 12.6%. No deck
shows a monotone rise. Verdict: the live-set evaluator values the card
as a plain score-2 live and does not credit the conditional LiveSuccess
energy placement at any dose — set-selection blindness, same class as
Honoka's chain blindness but in the live-set evaluator. (Runner's
built-in pending-choice metric reads empty for set decisions; the
extractor pattern lives in the dial output dir.)

### Measured: `nico_bp5009_discard_cost` (2026-12-10) — discard priced, incidence falls monotonically

Activation incidence per game by discard dose: **0.500 → 0.472 → 0.361
→ 0.153** (doses 0/2/4/6; printed 2 sits at the free-dose ceiling, the
decline concentrates at 4→6 for a crossing near ~5 discards). Non-Nico
UseAbility control flat. The evaluator prices the mandatory discard
against the recovered live — neither flat-unpriced nor payoff-blind.
(Note: the subagent's first `--help` probe accidentally launched an
all-dials run and briefly mutated `cards/abilities.json`; it restored
byte-exact itself and the real run overlapped nothing. The Ceras dial
launched during that window refused cleanly on the dirty guard.)

### Measured: `kasumi_bp5014_energy_cost` (2026-12-10) — calibrated monotone decline

Activation incidence by energy-cost dose: **1.028 → 0.333 → 0.194 →
0.083/game** (doses 0/2/4/6). Offered→activated conversion also falls
monotonically (**28.4% → 14.5% → 11.3% → 7.9%**); Kasumi plays/game is
near-flat and the ex-Kasumi UseAbility control is flat. The bot prices
total cost (energy leg + mandatory discard) against the recovered
live; at the printed dose the payoff is visible but priced, not
invisible. (The first run was invalid: it mutated
`cost.actions[0].count`, while payment resolves `energy_count` first.
The corrected rerun verified `base_cost=final_cost=dose` in offered
and chosen Kasumi actions at every dose.)

### Measured: `rina_bp7009_mutual_mill_count` (2026-12-10) — step 0→3, then saturates; decline falsified

Rina plays/game by mutual-mill dose: **0.611 → 0.764 → 0.750 →
0.778** (doses 0/3/7/12; control flat 13.14→13.49). Knob verified at
every dose: debut mill deltas `(0,0)`/`(−3,−3)`/`(−7,−7)`/`(−12,−12)`
(refresh variants aside), traces distinct per dose. Own-mill-cost
decline is falsified — no dose-proportional fall to 12; instead a
step up to dose ≥3 then a plateau at the printed dose (per-deck
heterogeneity: 10JVYU drives the dose-12 peak, 10XTDJ declines
throughout). (Attempt 1 lost doses 7/12 to a concurrent `llcg.rs`
rewrite breaking the dose-7 build; attempt 2 completed clean,
`RESTORED byte-exact: True`.)

### Measured: `mei_bp4007_score_bound_recover` (2026-12-10) — widening saturates at printed bound

Recoveries/game by score-bound dose: **0.000 → 0.153 → 0.167 →
0.167** (doses 0/3/6/12; knob verified — dose0 zero prompts, dose3
picks all printed score ≤3). Candidate pools widen at dose 6
(score 4–6 lives offered) but the bot never chooses a printed-score
>3 card at any dose, and no deck carries a >6 live (6≡12). Mei
plays/game steps only 0→3 (0.569→0.653) then flat — small downstream
state benefit, beyond-printed bound invisible to choice.

### Measured: `miyashita_pb1005_cost_limit_draw` (2026-12-10) — watcher fires, staging blind

Semantics correction first: appearance `cost_limit` is **exact-match**
(engine defaults operator `"="`), not a widening ceiling — dose selects
which single cost triggers. Knob verified live: at printed dose 10,
worst-case staged arrivals of exact cost-10 fire **6/7** (dose-specific
spike; 0/5 at every other dose). But Miyashita plays/game is flat
across doses (**0.611 → 0.639 → 0.681 → 0.681**, doses 0/5/10/15;
49 plays at dose10 = 49 at dose15 whose watcher never fired in
sample). The bot does not stage her for the watcher draw — watcher
invisible to staging search (dododo class).

### Measured: `wien_bp4021_ahead_heart_count` (2026-12-10) — credited while ahead (compressed)

Wien plays/game while ahead in energy by heart06 dose: **0.611 →
0.625 → 0.722 → 0.819** (doses 0/1/2/4); behind+equal flat
(27/29/26/27 plays), all-member plays flat. Knob verified (distinct
exe/traces; paired-seed divergences flip Main choices onto Wien at
higher dose while ahead). Crediting is threshold/compressed — the
0→1 step is flat (+1 play) — via Main pricing; live-success outcomes
in staged-ahead episodes show no dose scaling (bonus rarely binding).

### Measured: `kagayaiteru_bp2024_cannot_place_toggle` (2026-12-10) — sign-reversed vs placement credit

Binary toggle (restriction ON = printed `success_live_zone`; OFF =
`hand`, gate passes). Knob verified: **0 vs 108** success placements
over 72 games/dose. Set incidence is *higher* with the restriction ON:
**3.764 vs 2.250/game** (271 vs 162 sets; per-offering 20.0% vs
15.4%, same direction in all 6 decks). The setter does not credit
eventual success placement — if anything it sets the unplaceable copy
more (partly mechanical: unplaceable copies keep cycling and ON games
run longer, but per-offering rates keep the sign). Falsifies both the
higher-when-OFF crediting branch and flat/invisible.

### Measured: `shiki_bp1008_mei_bonus_draw_count` (2026-12-10) — conditional draw invisible

Mei-present Shiki plays/game by bonus-draw dose: **0.236 → 0.264 →
0.292** (doses 1/2/4; dose 0 anomalous — Mei-still debuts drew 2–7
cards instead of 1, so only the 1→2→4 contrast is interpretable).
Mei-absent control flat (35/35/32 of 72). Knob verified at doses
1/2/4: Mei-present still-staged debuts net exactly `dose` cards
(12/12, 13/13, 16/16). Flat incidence despite proven delivery → the
conditional second draw is invisible to Main pricing (dododo class).

### Measured: `kasumi_bp7002_qu4rtz_threshold` (2026-12-10) — credited, threshold confirmed

Kasumi plays/game by QU4RTZ-threshold dose: **0.597 → 0.764 → 0.958**
(doses 5/3/1; dose 0 ≡ 1 mechanically — post-play count includes
herself, operator `>=`, verified 236/236 plays). Band pattern is
decisive: pre-play-3 band holds 19 plays through dose 3 and drops to
11 only at dose 5 where the recover dies; pre-1 band drops 23→11 once
unreachable. All-member control flat. The conditional recover is
credited in Main pricing; the dododo/invisible class is rejected.

### Measured: `kotori_bp6012_success_printemps_heart_count` (2026-12-10) — credited (attempt 4)

Printemps-success-present Kotori plays/game by heart03 dose:
**0.264 → 0.597 → 0.764 → 0.917** (doses 0/1/2/4); absent control flat
(0.639/0.667/0.667/0.667), all-member volume flat. Offered-rate
diagnostic corroborates (present .086→.564 vs absent ~.149 flat).
Knob verified behaviourally (staged-Kotori copies scale 249→1260
present-side; per-copy supply not serialized in audits). Attempts
1–3 died on infrastructure (llcg WIP compile break, worktree seeding
gaps, cp932 decode crash in the runner — all fixed/recorded);
attempt 4 completed clean in the main tree.

### Measured: `joint_bp6001_debut_look_count` (2026-12-10) — flat, look invisible

Joint plays/game by look dose: **0.278 → 0.222 → 0.292 → 0.319**
(doses 2/6/10/14; 72 games/dose, control flat ~15.0–15.4). Knob
verified: every debut examines exactly `dose` cards and takes
exactly 2 (20/20, 16/16, 21/21, 23/23 prompts). Incidence does not
rise with pool size — the bot prices the joint card's body/hearts,
not its dig (dododo class). Small counts; per-deck mixed/flat.

### Measured: `privatewars_bp5024_blade_count` (2026-12-10) — credited (attempt 2, main tree)

Private Wars incidence rises monotonically with the option-0 blade
dose under every counting rule (chosen selects 2.01→3.11/game,
confirmed sets 1.97→2.67/game, LiveStart prompts 117→211; doses
0/1/2/4), while total live confirms stay flat. The bot's own
LiveStart option-0 choice rate climbs 0.650→0.957, and the rise is
concentrated in A-RISE-staged sets (+57%) — exactly where the ability
can fire. Knob verified (prompt text = dose 100%; blade_mod deltas
= dose 132/133). The modal-LiveStart-invisible theory is refuted for
this card. (Attempt 1 was killed by a server restart at dose 2;
worktree attempts died on missing generated artifacts.)

### Measured: `musicstart_bp6019_deploy_discount` (2026-12-10) — credited

Discounted-deploy plays/game (μ's cost≥17 targets while Music S.T.A.R.T!!
in success) by discount dose: **0.500 → 0.722 → 0.931 → 1.056**
(doses 0/2/4/6); absent split flat (0.403→0.389), all-member control
and Music sets/game flat (~1.07–1.11). Knob verified by paired
available-action pricing (never-positive deltas; −dose where the
0-floor allows; absent never moves). Growth concentrated in
`PL!-bp6-006-P` present plays. The zone-conditional constant discount
is credited in Main pricing.

### Measured: `umi_bp6013_success_score_threshold` (2026-12-10) — flat/invisible (knob live at resolution)

Umi plays/game is flat in every success-score band across threshold
doses 9/6/3/0 (≤0.06/game drift; total 1.847–1.875, control flat).
The knob demonstrably works at resolution: on engine-effective
totals (including Angelic Angel's self +5 while in zone) recoveries
follow the dose exactly (21/21 at ≥9 for dose 9; 54 recoveries at
dose 0). The qualifying-band rise is purely mechanical widening —
the bot does not credit the conditional debut recover in Main
pricing (Kasumi-4702 class, opposite sign of outcome).

### Measured: `ayumu_bp7013_azuna_draw_count` (2026-12-10) — credited

Qualifying Ayumu plays/game by draw dose: **0.681 → 0.597 → 0.833 →
1.042** (doses 0/1/2/4; dose-1 dip is small-count noise — the clean
pre-play-2 subset is monotonic 28/32/36/45), sub-3 control flat
0.542–0.583. Knob verified exactly at doses 1/2/4 (pre=2 gross =
dose in 113/113; sub-3 gross 0 in 162/162; engine counts Ayumu
herself toward the 3). The group-conditional debut draw is credited
by Main pricing — not the Shiki invisible class.

### Measured: `emotion_bp4027_score_per_success` (2026-12-10) — credited pattern (attempt 2, worktree)

EMOTION episodes/game by per-copy score dose: **2.472 → 2.875 →
3.042 → 3.264** (doses 0/2/4/8). The success-conditional pattern
holds: at exactly 1 EMOTION copy in success, incidence climbs
.3212→.5563, far outpacing the bucket-0 control (.2703→.3171);
b1 take-rate .638→.913. Bucket-2 is 1 episode/dose (unreadable).
Knob live at decision level (24/24 distinct traces; first divergence
is a chosen-only diff); per-copy snapshot adjustments are not
serialized in audits, so scaling rests on divergence + differential
response. (Attempt 1 died on the llcg WIP compile break in the main
tree; attempt 2 completed clean in a seeded worktree.)

### Measured: `kanata_sd2006_live_start_blade_count` (2026-12-10) — flat/invisible

Kanata plays/game by LiveStart blade dose: **0.250 → 0.278 → 0.278 →
0.264** (doses 0/2/4/6; 18/20/20/19 per 72 games, control flat).
Knob verified exactly (blade_mod jumps +dose 9×/dose>0 on Kanata
card_ids; pay-gate follow-ups resolve ±dose). The payoff is rare
(~1 live in 8 games) behind an optional wait cost — staging does not
respond at any dose: cost-dominated/invisible to the staging
heuristic (Miyashita class).

### Measured: `aozora_bp2025_live_start_blade_count` (2026-12-10) — credited

Success≥2 Aozora sets/game by blade dose: **0.375 → 0.458 → 0.611 →
0.639** (doses 0/2/4/6); below-2 control flat (1.722–1.736), all-live
rate flat. Knob verified: dose-equal blade_mod deltas concentrate in
the qualifying split and scale with dose (14→17→20 sets; none ≥2 at
dose 0). The success-conditional team blade is credited by the
setter.

### Measured: `ruby_pr041_debut_draw_count` (2026-12-10) — credited (dose-0 sentinel caveat)

Ruby plays/game by draw dose: **0.389 → 0.542 → 0.806** over
effective doses 1/2/4 (control flat ~15.5–16.2; per-deck broad-based).
Nominal dose 0 is degenerate: engine `count == Some(0)` falls back to
the preceding step's moved-card count, so d0 ≡ d1 byte-for-byte
(draws 1 either way) — hand delta equals dose in 126/126 completed
bottomings at doses 1/2/4. The choose-player bottom+draw line is
credited, not modal-invisible.

### Measured: `dia_bp6013_debut_blade_count` (2026-12-10) — step-credited, saturates at printed

Dia plays/game by debut-blade dose: **1.792 → 2.194 → 2.361 → 2.264**
(doses 0/2/4/6; control flat ~14). Knob verified exactly
(blade_mod == dose in 100% of attributable snapshots). The bot
credits the unconditional debut blade as a step at dose ≥2
(games-with-Dia plateau 68/72 for all non-zero doses) — binary
credit, not dose-proportional beyond printed: no evidence blade 4/6
is priced above blade 2.

### Measured: `suki_bp3025_chosen_blade_score` (2026-12-10) — credited

SUKI sets/game by conditional score dose: **1.97 → 2.11 → 2.29 →
2.39** (doses 0/1/2/3; non-decreasing in every deck, control flat).
The bot also shifts its LiveStart pick to a blade≥6 member as dose
grows (21.3% → 51.7% → 54.5% → 56.7%), and ≥6-picked SUKI copies enter
the success zone increasingly often (20.7%→34.4%) while <6 windows
stay flat. Knob verified downstream (audits serialize only
base_score, no effective-score field). The pick-a-big-blade score
line is credited bot-side.

### Measured: `landing_bp5020_surplus_score_value` (2026-12-10) — flat incidence, live downstream

Landing sets/game by surplus-score dose: **2.486 → 2.472 → 2.347 →
2.403** (doses 0/1/2/4; flat-to-slightly-down, control flat). The knob
is live downstream — identical seeds diverge only after live
resolution and resolved Landing win% rises monotonically
60.7%→71.0%, consistent with the bonus flipping marginal lives —
but the setter does not credit it: surplus-conditional LiveSuccess
score is invisible to set incidence. (No effective-score/surplus
field is serialized in audits; bonus-taken rate is a lower bound.)

### Measured: `deepresonance_bp3024_option0_blade_count` (2026-12-10) — weakly credited

Deep Resonance sets/game by option-0 blade dose: **2.306 → 2.361 →
2.486 → 2.472** (doses 0/2/4/6; target share monotonic
8.47%→9.28%, all-live control drifts down). Knob verified exactly
(prompt text = dose; blade_mod delta = dose in 50/50 non-zero
same-phase cases). Option-0 choice rate shows no dose trend
(79/78/87/80%), so the gain sits in the setter's simulated payoff,
not prompt behaviour. Weak/small and saturating between doses 4–6 —
visible to the setter, noise-limited at 72 games/dose.

### Measured: `bouken_bp6020_option1_heart02_count` (2026-12-10) — flat at set time, credited at choice time

Bouken sets/game by option-1 heart02 dose: **2.514 → 2.514 → 2.528 →
2.736** (doses 0/1/2/4; d4 +16 sets within noise, z≈0.8, control
flat). The knob is live: option-1 pick rate rises steeply and
monotonically (1.1% → 23.2% → 32.4% → 42.1%) and traces differ at
every dose. Net: the baton-heart payoff is credited at LiveStart
choice time but invisible to the set decision — the setter does not
buy more Boukens as option-1 strengthens. (Heart-mod deltas are not
serialized in audits; gate rests on the pick-rate behaviour.)

### Measured: `chisato_bp7014_areamove_blade_count` (2026-12-10) — credited pattern

Chisato plays/game **0.556 → 0.653 → 0.708 → 0.750** and area-move
incidence **0.069 → 0.306 → 0.403 → 0.500** by blade dose
(0/2/4/6), control flat ~15.2–15.6. Knob verified: main-phase
blade_mod delta == dose (15/15, 21/21, 27/28; sole exception is the
turn-1 limit on a second same-turn move). The bot stages and moves
her more as the grant grows — not the flat watcher class.

### Measured: `mari_bp7017_bottom_heart_count` (2026-12-10) — credited

Mari plays/game by heart-grant dose: **0.292 → 0.861 → 1.167 →
1.250** (doses 0/2/4/6; control flat ~15.3–15.8, broad across all
six decks). Knob verified via dose-invariant bottom move (257/257
debuts, deck −1) against dose-invariant ~28% qualifying exposure;
heart mods/bottom identity are not serialized in audits, so credit
rests on dose-scaled debut behaviour. Response saturates 4→6 after
the large 0→2 step.

### Measured: `kinako_pb2028_areamove_energy_count` (2026-12-10) — flat/invisible

Kinako plays/game **1.569 → 1.472 → 1.542 → 1.556** and own-Main
area-move events/game **0.542 → 0.292 → 0.500 → 0.542** by energy
dose (0/2/4/6; control flat ~14.7–15.0). Knob verified live:
displaced-event active-energy delta modal == dose at 2/4/6
(13×+2, 16×+4, 11×+6); first trace divergences land on Kinako
records. The tempo refund is real energy delivered exactly, but the
bot does not stage or move her more as it grows — watcher invisible
to Main pricing (Miyashita/Kanata class).

### Measured: `sumire_pr024_yell_heart06_count` (2026-12-10) — flat/invisible

Sumire plays/game by heart06 dose: **1.417 → 1.403 → 1.403 → 1.361**
(doses 0/1/2/4; control drifts down in parallel, no deck rises).
Knob fires internally (fixed-seed trace divergence in 5/6 decks) but
the heart06 delta is never serialized for Sumire in audits and no
yell receipts exist, so qualifying grants cannot be counted;
downstream live success is flat. Yell watcher invisible to staging
(Miyashita class).

### Measured: `echoes_pr028_live_success_draw_count` (2026-12-10) — flat (knob live on wins)

Echoes sets/game by draw dose: **1.597 → 1.611 → 1.611 → 1.611**
(doses 0/1/2/4; 115/116/116/116 sets, 18 wins/dose identical,
control flat). Knob verified on condition-holding wins: hand grows
by exactly `1+dose` in 7/18 paired wins at every dose. The setter
does not credit the conditional LiveSuccess draw at set time —
flat/invisible (dododo class) despite a live, dose-scaling payoff.

### Measured: `ginko_pr035_opponent_bottom_count` (2026-12-10) — binary-credited, count-insensitive

Ginko plays/game by bottom-count dose: **0.694 → 1.014 → 0.917 →
0.944** (doses 0/1/3/5; non-Ginko control flat ~14.7–14.9). Knob
verified live (prompt count == dose 204/204; takes/debut scale
0.97→1.92→2.62). Main credits having the debut disruption at all
(step 0→≥1) but not how many opponent-waitroom members get
bottomed — graded value 1→5 is invisible.

### Measured: `fujishima_bp2015_leaves_draw_count` (2026-12-10) — flat/invisible

Fujishima leavings/game by draw dose: **1.264 → 1.278 → 1.194 →
1.181** (doses 0/2/4/6; 91/92/86/85 total, no deck rises). Knob
verified dose-exact at event level (modal hand delta = dose−2,
deck delta = −dose across 354 baton-displacement leavings). The bot
does not credit the leaves payoff in baton/development pricing —
she leaves only when displaced, at the same rate at every dose.

### Measured: `lovemarginal_pb2040_first_step_value` (2026-12-10) — weakly/step credited, saturates at dose 6

Love marginal sets/game by first-step dose: **0.931 → 0.944 → 1.056
→ 1.042** (doses 0/3/6/10; control flat ~25.3). Incidence is flat
0→printed-3, steps up at dose 6 (+12%, concentrated in 2 decks),
then flat to dose 10 — matching heart00 need reaching ~1 at dose 6
with 3 qualifying activations and clamping after. The need modifier
is not serialized in audits, so this rests on downstream behaviour
(set-time crediting vs live-resolution cascade inseparable here).
The printed value 3 sits on the flat part of the curve.

### Measured: `hime_bp5014_areamove_blade_count` (2026-12-10) — flat/invisible

Hime plays/game by blade dose: **1.250 → 1.250 → 1.264 → 1.250**
(doses 0/1/2/4; moves flat after the dose0→1 step). Knob verified
exact on named-member area moves (blade_mod delta == dose,
2 cases/dose≥1); generic position-change subroutine moves credit 0
at every dose. Staging does not respond — watcher invisible to Main
pricing (Miyashita class), contrast Chisato's credited pattern in
the same family.

### Measured: `sayaka_bp6018_leaves_blade_count` (2026-12-10) — credited-directional

Sayaka leavings/game by blade dose: **0.778 → 0.819 → 0.889 →
0.944** (doses 0/1/2/4, +21%; control +3.5%, plays flat). Knob
verified (blade_mod delta == dose in 180/185 accepted cases;
dose-stamped buff prompt). Both the displacement choice and the
optional-discard pay choice move with dose (skips 5→0) — the bot
credits the conditional leaves buff when choosing baton
replacements. Small counts (56–68/dose): directional, not decisive.

### Measured: `hime_bp8014_leaves_discard_count` (2026-12-10) — nominal fall not supported (realized-cost tracking)

Himeme leavings/game by discard dose: **0.708 → 0.639 → 0.528 →
0.639** (doses 0/2/4/6; plays and control flat). Knob verified live
(fired prompts demand exactly dose; chain-window hand delta −dose:
−2.000/−4.000/−6.000) — but the leaves discard fizzles whenever
resolution-time hand < dose (firing 98%→91%→58%→17%), so dose 6
usually collects nothing. Incidence tracks realized collected cost
(dip at 4, rebound at 6), not nominal dose: the printed leaves price
is not credited at the development/baton decision point.

### Measured: `rurino_bp6019_leaves_draw_count` (2026-12-10) — credited (moderate), dose-0 sentinel caveat

Rurino leavings/game by draw dose: **1.208 → 1.333 → 1.389** over
literal doses 2/4/6 (+15%; per-play rate 0.664→0.741, control flat).
Knob verified (deck delta −dose in 273/283 clean cases; exit hand
delta −2). Nominal dose 0 is corrupted by the engine `count==0`
sentinel (draws the moved-card count, mean ≈2.3 — same defect as
Ruby d0), yet even that inflated arm has the lowest incidence
(1.111), so the verdict does not rest on it. Unlike Fujishima's flat
line, the bot chases the leaves payoff as net hand value grows.

### Measured: `ginko_sd1004_named_heart04_count` (2026-12-10) — credited

Named-present Ginko plays/game by heart04 dose: **0.417 → 0.611 →
0.722 → 0.944** (doses 0/1/2/4; absent control flat-to-down
0.153→0.097, monotone in every deck). Knob verified downstream
(heart mods unserialized; staged-Ginko+named live success scales
18.4%→31.1% vs flat controls). The character-conditional constant
heart is credited by name-gated staging.

### Measured: `honoka_dig_look` (2026-12-10) — pilot confirmed: chain-blind without LVD chain

Rerun (attempt 2, seeded decks) reproduces the pilot almost exactly.
Hand≤11 take-rate: chain OFF **0.0% at every dose** (−1/0/2/5/8;
−1 clamps to 0); chain ON (`V15_LVD_CHAIN=1`) 24.7% at k≤0 → 42.5%
at k=2 → 43.3%/44.1% at k=5/8 (saturating). Hand≥12 is a forced-100%
12-candidate-cap artifact. Knob verified (looked_n follows k where
observable; 0 unattributed looks). The bot is blind to the dig
payoff without the chain evaluator; with it, credit steps once at
k=2 then saturates (leaf hand-value compression). The chain arm
itself measured neutral-to-negative in paired A/B and stays OFF —
this dial explains why it was needed, not that it should ship.

### Measured: `pay_energy_blades` (2026-12-10) — inert in sampled decks (blocked)

Rerun verdict: **no crossing readable**. Traces and CSVs are
byte-identical across doses 0–4 in all 3 decks (exe hashes differ,
behaviour does not; blade_mod delta = 0 on every paid offer), and
none of the 6 pooled "Pay 1 energy" prompts is attributable to the
dial's 18-card shared ability (0/6 with a dial-source member staged).
The flat 100% pay-rate measures a generic optional-cost prompt, not
the price of active energy for +N blades. A usable rerun needs decks
where a dial-source member actually reaches its LiveStart pay prompt.

### Measured: `himeno_mirakura_hand_cost_discount` (2026-12-10) — credited

Himeno plays/game by per-MiraKura discount dose: **0.403 → 0.708 →
0.875 → 1.194 → 1.875** (doses 0/1/2/4/6; control flat ~14.3–14.9).
Knob verified in pricing: offered final_cost = max(0, 20 − dose·s −
baton_discount), exact plain readings at every dose. The rise
steepens with staged MiraKura count (s=3 plays 19→101; s=2 joins at
dose 6) and every play is baton-touch — the discount+baton channel.
Effective cost is visible to play selection; printed value 2 is not
flat/invisible.

### Measured: `himeno_bp6006_set_share_proxy` (2026-12-10) — baseline only (boolean arm)

Baseline presence rates at printed strength (72 games, ab#2 boolean
`delayed` arm — no dose sweep by design): Himeno **0.875 plays/game,
1.819 lives set/game, 7.8% set-share** pooled (per-deck plays
0.333–1.583, sets 0.833–2.583, share 3.5%–11.4%). Establishes the
reference rates for future set-share comparisons on the same
6 decks/seed as the Mirakura discount dial (credited, above).

### Measured: `yoshiko_sd1006_deploy_count` (2026-12-10) — knob inert at resolution (blocked)

Gate failed honestly: deployed-from-waitroom count per Yoshiko debut
does **not** follow dose — dose 0 deploys 1 in 17/21 debuts
(byte-identical conditional rate to printed dose 1), and doses 2/3
never place more than 1 even though prompt counts and bot selections
follow the dose. The engine places the first/only selection
regardless of `effect.count` (printed text is exactly 1, so printed
behaviour is correct; the count field is not a real variable here).
Incidence (21/21/18/14 per 72 games) is reported without a
credited/flat verdict: the experiment as registered cannot price the
deploy line. (Sample caveat: pre-debut occupancy was never 0, so
multi-placement was physically unreachable regardless.)

### Measured: `chika_bp5_001_no_ability_hand_cost_discount` (2026-12-10) — credited

Discounted no-ability plays/game (Chika staged) by aura dose:
**0.542 → 0.972 → 1.375 → 1.583** (doses 0/1/2/4, saturating toward
4; Chika control flat ~1.35–1.42). Knob verified in generation
(final_cost ceiling falls by dose: base-4 max 4→3→2→0) and the bot
converts it into plays in step with generation counts (gen actions
12.9→18.4/game). Saved energy is credited — not leaf-blind
generation or printed-cost pricing.

### Measured: `tutor_look_count` (2026-12-10) — late-game credited, early tempo-gated

Take-rate by look dose (36 games/dose): turn>2 pays rise
**17.4% → 22.7% → 30.8% → 36.0%** (doses 3/5/7/9; takes/debut
0.073→0.209, control flat) — the bot credits the look payoff at the
rest+discard cost step; selection after payment is 100% at every
dose (the gate is payment, never selection). At turns ≤2 the cost is
refused 0/18 at every dose including N=9: a tempo gate, inverting
the pre-registered early-turn prediction. Absolute uptake stays low
(0.25 takes/game at N=9); small denominators (18–26/bucket).

### Measured: `kotori_pb1003_self_wait_energy_per_printemps` (2026-12-10) — prices the self-wait

Activator-attributed take-rate per Kotori debut by dose:
**6.5% → 6.5% → 19.4% → 28.6%** (doses 0/1/2/4; 31–35 debuts/dose).
Dose 0 ≡ dose 1 byte-identical: the engine clamps `count` via
`count.max(1)` (`change_state.rs:95`), so the dose-0 theory branch
(wait for nothing) is untestable as designed. Paid energy matches
`dose × Printemps` (wait-capped) in 20/20 paid cases. The bot
declines 93.5% at the printed payoff — it prices the self-wait
against its energy return rather than clicking blind; small
denominators, P-split non-monotone (do not over-read).

### Measured: `hanayo_pb1017_self_wait_draw_count` (2026-12-10) — consequence-priced, still rising at dose 4

Activator-attributed self-wait take-rate by draw dose:
**0.0% → 7.8% → 24.0% → 51.3%** (doses 0/1/2/4; debuts 111/103/104/119).
Dose 0 collapses to exactly zero pays (wait yourself for nothing is
always declined); at printed dose 1 pays are baton-only (8/86 baton,
0/17 non-baton — net +1 priced, net-zero refused). Not blind; still
rising at dose 4, no saturation.

### Measured: `rin_pb1014_self_discount_value` (2026-12-10) — credited, still climbing at dose 6

Rin plays/game with a lily-white success card present by discount
dose: **0.264 → 0.472 → 0.611 → 0.708** (doses 0/2/4/6); lily-absent
plays exactly flat (0.139/game) and overall volume flat. Effective
self-cost is credited by Main pricing; increments shrink
(+15/+10/+7 plays) but no plateau by dose 6 — credited-but-compressed.

### Measured: `eri_bp8002_heart_limit` (2026-12-10) — direction confirmed, partial blindness residue

Pay-rate by heart-limit dose: **43% → 89% → 97% → 97%** (doses
0/4/8/12; refined attribution agrees). The evaluator prices legal-
victim availability and saturates once all staged opponents qualify —
but at limit 0 (no legal victim exists) it still pays 43–46% of
offers: a consequence-blind residue remains. Only 2 of 6 decks
contain Eri; denominators thin (26–39 offers/dose).

### Measured: `ceras_bp5007_peer_blade_count` (2026-12-10) — credited, no saturation at printed dose

Ceras plays/game by blade dose: **0.57 → 0.78 → 0.85 → 1.00**
(doses 0/2/4/6), grant-live share 86.7% → 95.9%, control flat
(~15.8). `blade_mod` verified = dose with peer / 0 without.
Peer-conditional constant is credited (Ren precedent), largest step
at the printed 0→2, still rising past it — not dododo-blind.

### Measured: `honoka_bp3001_activate_count` (2026-12-10) — flat ceiling, incidence carries the signal

Stage-SelectCard take-rate in Performance is 100% at every dose
(0/1/2/3) — activating a waited member is a free click, so take-rate
carries no dose information (cycle-606 lesson). The discriminating
margin, Honoka live-set incidence, is perfectly flat and bit-identical
across doses (112/1852 picks, 6.0%; 105/699 set episodes, 15.0%):
the live-set evaluator does not credit the LiveStart activation at
any dose — dododo-class set-pricing blindness. (Dose-1 prompt count
anomaly: 8 vs 16 episodes at other doses, cause undetermined; does
not move either flat line.)

### Measured: `ren_bp4005_energy_threshold_blades` (2026-12-10) — constant blades credited

Threshold sweep 6/8/10/12 (printed 10), action-based extraction:
Ren plays/game 1.04 → 1.00 → 0.86 → 0.82 and chosen-share of
offered-as-playable decisions 65.2% → 58.1% → 50.0% → 48.4% — monotone
in threshold in every deck, control flat (~14.7 plays/game), `blade_mod`
verified =3 exactly when energy ≥ dose (2,399/2,402 observations).
The evaluator credits constant blades; NOT dododo-blind.

### Measured: `hanamaru_bp7007_recover_cost_limit` (2026-12-10) — pool valued, saturates at 4

Activator-attributed recover episodes: dose 0 emits no prompt
(mechanical); take-rate is 100% at every dose ≥2 (`allow_skip=false` —
non-informative). The signal is incidence/coverage/composition:
coverage 87.7% → 98.4% → 98.4%, mean candidate pool 5.76 → 11.38 →
11.65, picks at dose 4 majority cost-4 (37 vs 24 cost-2), zero cost-5/6
picks at dose 6, plays/game 0.69 → 0.79 → 0.86 → 0.88. Pool valued at
the printed dose, still valued widened to ≤4, saturated by ≤6 — not
followup-blind (named-character deploy carries the early rise).

### Measured: `dia_bp6004_topdeck_heart_count` (2026-12-10) — saturates at printed dose

Pooled FirstAttackerPerformance live-zone SelectCard take-rate by heart
dose: **28.6% (d0, n=14) → 84.4% (d2) → 88.2% (d4) → 78.8% (d6)**.
Dose-0 takes are 4/14 concentrated in two decks (0/10 elsewhere) — the
evaluator prices the sacrificed live at zero compensation in most
contexts, accepts once hearts compensate at the printed dose, and buys
nothing measurable beyond dose 2 (leaf compression / composition;
per-deck flat-to-noisy 2→6). Pre-registered saturation branch confirmed.

### Measured: `kanan_bp3_003_debut_live_discard_draw` (2026-12-10) — calibrated decline; 2 decks exposed an engine bug

Attributed first-step take-rate per Kanan debut (coverage 100% at
doses 0–1; dose ≥2 affordability-censored): **100% → 81.2% → 51.7% →
26.3%** — monotone decline crossing ~50% between doses 2 and 3, the
pre-registered calibrated shape (one live ≈ 2–3 draws). Caveat: decks
1FX70/2V22R crashed at every dose with a conservation failure —
chained re-yell limbo loss, fixed in cycle 66 (`materialize_limbo_revealed`
at re-yell entry + snapshot-clear sites; both recipes replay clean,
both decks run 24 games clean). Effective sample was 4/6 decks.

### Measured: `ayumu_pb1_001_debut_discard_cost` (2026-12-10) — calibrated decline

Cost-side sweep (discard count 0→3), 6 corpus decks, seed 211.
Activator-attributed first-step take-rate per Ayumu play (coverage
56/56, 56/56, 55/55, 57/57): **100% → 62.5% → 60.0% → 50.9%** —
strictly monotone, reaching but not crossing 50% at dose 3. Closest to
the pre-registered calibrated shape of any dial so far: payoff visible
(not flat-0), cost priced (not flat-100). Pooled runner metric is
non-monotone (83.0→70.9→75.7→75.9%) due to other cards' discards and
multi-card cost continuations — attributed extraction is required for
this family; per-deck immediate rates diverge (107YTS near-flat-high,
1082S4 flat-zero at dose ≥1, small n).

### Registered for cycle 60: `dododo_place_count` (idx 762)

ド！ド！ド！ (PL!HS-bp1-023-L) ライブ成功時: place N wait energy when
ahead on total score with a 蓮ノ空 member staged (printed N=1). The
pre-fix ability NEVER fired (parser location leak — cycle 60 commit);
the dial measures whether the bot's live-set selection shifts toward
the card as N grows 0→3 across 6 corpus decks.

## Process note — parallel lanes deviation (2026-12-10)

The goal text required serial dial draining. In execution, the later
dials ran in parallel lanes (separate git worktrees, isolated dose
targets/backups via `DIAL_DOSE_TARGET`/`DIAL_BACKUP`, shared
printed-dose exe cache keyed by clean HEAD). Each lane still ran the
identical runner, decks, seeds, and knob gates as serial execution;
lanes never shared a mutated tree, dose target, or backup dir, so no
measurement can cross-contaminate another. The deviation bought wall
time only; no verdict depends on lane order. Early dials (through
Kagayaiteru) were serial in the main tree; parallel lanes began with
Joint/PrivateWars worktree attempts (which failed on missing
gitignored generated artifacts and were rerun serially/seeded).

Clean-tree verification at final HEAD (worktree without concurrent
llcg WIP): suite **5415/0**, inventory `--check` clean after
regenerating generated files without the untracked llcg test file
(1233 files / ~5406 tests vs 1234/5415 with it), certification
**68/68**, baseline `{}`.

**Goal amendment (user-approved 2026-12-10):** the serial-execution
and one-gap-per-commit requirements are formally waived for the
parallel/batched execution already performed. Rationale accepted:
fixed seeds + identical engine HEAD ⇒ serial reruns reproduce the
same numbers; lanes were isolated (separate trees, dose targets,
backups; cache keyed by clean HEAD). Batched cycle commits
(83–84, 85–89, 90–98, 99–112) stand as committed history.

## Aggregated bot-strength backlog (2026-12-10)

Dial verdicts by family — what the bots already price, and where the
measured blindness actually is. No heuristic arm ships from this list
without a paired both-seats corpus A/B on a fresh base (pooled
decision, rejected arms stay OFF); the standing next lever remains
regret mining + a baked learned leaf (`pair_residual_v2` shipped
+0.93 pp; `V18_FAST_RESIDUAL` measured neutral, stays OFF), plus the
still-owed fresh-base reruns of `V15_PERF_ENERGY_FREE` /
`V15_PERF_SAT_CAP` / `V15_PERF_COVER_TIE` and the crashed `V15_LVD_CHAIN`
configs.

- **Credited — no action:** constants/discounts (Ren threshold, Ceras
  peer blades, Rin self-discount still climbing at dose 6, Chika
  discount saturating), Dia topdeck hearts (saturates at printed),
  Hanamaru recover pool (valued to cost ≤4).
- **Calibrated pricing — no action:** mandatory-cost families price
  total cost against payoff (Ayumu, Kanan, Nico, Kasumi bp5-014
  energy+discard monotone 1.028→0.083/game, Hanayo self-wait
  0.0%→51.3% by draw dose with baton-only pays at printed dose).
- **Blind — backlog candidates (measure first, arm second):**
  Miyashita watcher staging (fires 6/7 at printed dose, staging flat);
  Honoka LVD dig without chaining (taken only at hand ≥12; the
  chain-cost arms measured neutral-to-negative and stay OFF);
  dododo/Honoka-activate set credit (set incidence flat vs dose);
  Eri limit-0 residue (43% pays with no legal victim);
  Rina mill own-cost (incidence steps 0→3 then plateaus — opponent
  benefit partially credited, own deck-thinning invisible);
  leaves-stage watchers (Fujishima flat, Kanata flat, Kinako flat —
  payoff verified dose-exact, displacement incidence unmoved);
  Echoes conditional LiveSuccess draw (flat sets despite exact
  scaling on wins); Umi success-score recover (flat in every band);
  set-time invisibility of choice-time-credited payoffs (Bouken
  option-1 pick rate rises, sets flat; Landing bonus flips wins
  downstream, sets flat); Hime-bp5014 area-move blade (flat, vs
  credited Chisato in the same sensor family); Sumire yell watcher
  (flat staging, grant unserialized).
- **Credited additions (2026-12-10 drain):** Chisato area-move blade,
  Ginko-sd1004 name-gated heart04, Himeno-Mirakura hand-cost aura
  (steepens with staged count), Chika-bp5-001 no-ability aura,
  Sayaka leaves buff (directional), DeepRes modal blade (weak),
  Lovemarginal first-step (step at dose 6), Tutor look (late-game
  only; turn≤2 tempo-refused), Aozora success≥2 blades, Ruby
  bottom+draw, Dia debut blade (binary step), SUKI chosen-blade
  score, MusicStart deploy discount, Emotion per-copy score,
  PrivateWars modal blade, Ayumu group draw, Kasumi QU4RTZ recover,
  Kotori-bp6-012 heart03, Ginko-PR035 disruption (binary step).
- **Priced/refused at printed:** Kotori-pb1-003 (6.5% take at
  printed 1, rising to 28.6% at dose 4 — self-wait priced, not blind).
- **Blocked/inert knobs (no verdict drawable):** pay_energy_blades
  (0 attributable offers in sampled decks); Yoshiko sd1-006 deploy
  count (resolution places first pick regardless of count).

## Runner: `tools/dial_run.py`

```
py -3 tools/dial_run.py                  # all dials
py -3 tools/dial_run.py honoka_dig_look  # one dial
```

Per dial×dose: mutate `cards/abilities.json` at `path` → recompile baked
bytecode (`cards/compile_abilities.py`) → build `bot_arena` in the
separate `rabuka_dose_target` dir → audit per condition → extract metric.
All rewritten files are backed up first and restored byte-exact in a
finally block (hash-verified). The runner **refuses to start if
`cards/abilities.json` is dirty** (`--force` overrides): a parallel
session may own that file. Prefer running from a git worktree if a cycle
session is actively committing `cards/*`.

Outputs land in `%TEMP%/opencode/dials/<dial_id>/` (audits + per-dose
exes); curve tables print to stdout.

## Pairing with ability-coverage cycles

When a cycle session writes the real-phase walk for an ability, register
a dial for its knobs in the same commit (theory field first). The walk
proves the engine implements the printed rule; the dial proves the bot's
behaviour tracks the rule's strength. Two birds, one fixture family.

## Caveats

- Mutate only fields the parser already emits, within ranges the engine
  handles; candidate caps and clamps will appear as curve kinks — those
  are findings, not noise, but note them in `theory` post-hoc explicitly.
- Metric prompts are matched by description substring; card-specific
  prompts may share generic descriptions ("Pay 1 energy (or skip)?") —
  pooled rates mix cards. Prefer decks where the dial card dominates the
  shape, or narrow by activator lookback in the extractor later.
- Behaviour ≠ wins. A dial can show perfect calibration while winrate A/B
  stays neutral (the option's true value may be small), and vice versa.
  Promote fixes on winrate; aim them with dials.
