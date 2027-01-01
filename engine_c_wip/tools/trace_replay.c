/* trace_replay.c -- Trace-v2 Rust/C differential replay runner.
 *
 * Consumes traces emitted by `engine/tests/helpers/trace.rs` when
 * `RABUKA_TRACE_DIR` is set (see run_rust_trace_parity.py for batch use).
 *
 * Unlike tests/replay.c (Option-D v1), this runner NEVER overwrites C's live
 * state with Rust's expected state before comparing an action result:
 *   - `SYNC` + `S` block : fixture / untracked test mutation. C IMPORTS the
 *     block, dumps its own state, and checks the round-trip (`sync_ok` /
 *     `sync_bad`). Never counted as a verified engine step.
 *   - `A ...` op(s) followed by `S` block : C EXECUTES each op on its live C
 *     state via production C entry points (rb_setup_execute_action,
 *     rb_resume_with_choice*, rb_play_double_baton_ex, ...), dumps its OWN
 *     canonical state, and compares it against Rust's post-action block.
 *     Divergences are counted in `actions_fail` and reported as DIFF lines.
 *     After a recorded divergence (or after a skipped/unexecutable op that
 *     poisoned the step) C resyncs to Rust's expected block so later,
 *     independent steps in the same test keep producing signal; every such
 *     resync is counted (`resyncs`) and skipped steps are counted separately
 *     (`ops_skipped`, `blocked_steps`) so a trace with unexecuted ops can never
 *     be reported as PASS.
 *   - `AR <ok|err>` : compares whether C's last action succeeded against
 *     whether Rust's returned Ok(()) (`ar_mismatch`).
 *   - `X <spec>` / `CHECK ...` : evaluated live on C (`checks_ok`/`checks_fail`).
 *
 * Per-trace status (printed on one `RESULT` line per trace file, always exit 0
 * per trace so a batch process can continue):
 *   PASS        >=1 verified engine action block, zero diffs, zero skips.
 *   DIVERGED    any post-action state diff, AR mismatch, sync round-trip diff,
 *               or failed C-side CHECK.
 *   PARTIAL     no diffs, but >=1 skipped/unexecutable op or poisoned block.
 *   SETUP_ONLY  no diffs and no verified action blocks (fixture-only trace).
 *
 * Build (from engine_c_wip, against the shared test DLL/import lib):
 *   cc -std=c11 -O1 -Iinclude -Isrc -Isrc/core/generated \
 *      tools/trace_replay.c /tmp/rb_test_cache/librabuka.a \
 *      -Wl,--stack,33554432 -o /tmp/rb_test_cache/trace_replay.exe
 */
#include "rabuka_internal.h"
#include "test_game.h"
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Defined in engine.c / match_runner.c / game_state_abilities.c without a header prototype. */
int rb_play_double_baton_ex(GameState *g, int pl, int hand_idx, int a1, int a2, int place);
int rb_setup_ability_candidates(const GameState *g, RbSetupAbilityCandidate *out, int max);
void rb_trigger_auto_ability_by_index(GameState *g, int trigger_type, int player_id,
                                      int explicit_card_id, int ability_index,
                                      const int *trigger_moved_cards, int n_moved,
                                      int triggering_member_id);
void rb_trigger_auto_ability(GameState *g, const char *ability_id,
                             const char *trigger_type, int player_id,
                             const char *source_card_no, int explicit_card_id,
                             const int *trigger_moved_cards, int n_moved,
                             int triggering_member_id);
int rb_process_pending_auto_abilities_for_player(GameState *g, int active_seat);

#define TR2_LINE 16384
#define TR2_MAX_BLOCK 1024
#define TR2_MAX_RUST_ID 32768
#define TR2_MAX_DIFF_PER_FILE 40

static char *xstrdup(const char *s) {
    size_t n = strlen(s) + 1;
    char *p = (char *)malloc(n);
    if (p) memcpy(p, s, n);
    return p;
}

typedef struct {
    char path[512];
    int actions_ok;
    int actions_fail;
    int ar_mismatch;
    int ar_checks;
    int sync_ok;
    int sync_bad;
    int checks_ok;
    int checks_fail;
    int idle_bad;
    int ops;
    int ops_skipped;
    int blocked_steps;
    int prompt_blocked;
    int resyncs;
    int load_missing;
    int te_unsupported;
    int diffs_printed;
} Tr2Stats;

static int c_of_rust[TR2_MAX_RUST_ID];
static int rust_of_c[RB_MAX_CARD_IDS];
static char card_no_cache[RB_MAX_CARD_IDS][64];
static char last_a[TR2_LINE] = "(initial)";
static char last_xspec[TR2_LINE] = "";
static int last_c_ok = 1;
static int verbose_flag = 0;
/* ── Hidden-ledger comparison mask (RB_TR2_COMPARE) ──────────────────────
 * The hidden ledgers (TM/CL/RC/WI/AI/SN/TE/AH/AP/AS/RA/LS/PC/TS/RS/YC/DR/
 * RM/RV/SU/ME/SH/PE/FU/BT) are imported on SYNC and compared on S-block equality when
 * their bit is set. The ledgers whose C bookkeeping matches Rust across the
 * whole corpus (measured 2026-12-30 on traces_id1, 5,741 traces: 5,564 PASS /
 * 177 DIVERGED with zero new diffs) are ON BY DEFAULT so any regression in
 * them fails the parity gate:
 *     RC WI AI AP AS DR AH SH YC SU
 * RB_TR2_COMPARE adds more prefixes on top of that default (comma-separated,
 * or "all" for every ledger); RB_TR2_COMPARE=none restores the historical
 * all-hidden baseline. */
/* #defines, not an enum: HM/HO/HC push the mask past 32 bits and an enum's
   enumerators are int-limited. */
#define TR2_HID_TM (1ull << 0)
#define TR2_HID_CL (1ull << 1)
#define TR2_HID_TE (1ull << 2)
#define TR2_HID_WI (1ull << 3)
#define TR2_HID_RC (1ull << 4)
#define TR2_HID_AI (1ull << 5)
#define TR2_HID_SN (1ull << 6)
#define TR2_HID_AH (1ull << 7)
#define TR2_HID_AP (1ull << 8)
#define TR2_HID_AS (1ull << 9)
#define TR2_HID_RA (1ull << 10)
#define TR2_HID_LS (1ull << 11)
#define TR2_HID_PC (1ull << 12)
#define TR2_HID_TS (1ull << 13)
#define TR2_HID_RS (1ull << 14)
#define TR2_HID_YC (1ull << 15)
#define TR2_HID_DR (1ull << 16)
#define TR2_HID_RM (1ull << 17)
#define TR2_HID_RV (1ull << 18)
#define TR2_HID_SU (1ull << 19)
#define TR2_HID_ME (1ull << 20)
#define TR2_HID_SH (1ull << 21)
#define TR2_HID_PE (1ull << 22)
#define TR2_HID_FU (1ull << 23)
#define TR2_HID_BT (1ull << 24)
#define TR2_HID_CR (1ull << 25)
#define TR2_HID_TP (1ull << 26)
#define TR2_HID_DT (1ull << 27)
#define TR2_HID_RZ (1ull << 28)
#define TR2_HID_DP (1ull << 29)
#define TR2_HID_GA (1ull << 30)
#define TR2_HID_HM (1ull << 31)
#define TR2_HID_HO (1ull << 32)
#define TR2_HID_HC (1ull << 33)
#define TR2_HID_COUNT 34
static const char *const tr2_hid_names[TR2_HID_COUNT] = {
    "TM", "CL", "TE", "WI", "RC", "AI", "SN", "AH", "AP", "AS", "RA",
    "LS", "PC", "TS", "RS", "YC", "DR", "RM", "RV", "SU", "ME", "SH", "PE",
    "FU", "BT", "CR", "TP", "DT", "RZ", "DP", "GA", "HM", "HO", "HC"
};
/* Clean ledgers — compared by default (see the header comment). */
#define TR2_HID_CLEAN_DEFAULT \
    (TR2_HID_RC | TR2_HID_WI | TR2_HID_AI | TR2_HID_AP | TR2_HID_AS | \
     TR2_HID_DR | TR2_HID_AH | TR2_HID_SH | TR2_HID_YC | TR2_HID_SU)
static unsigned long long tr2_compare_mask = TR2_HID_CLEAN_DEFAULT;

static unsigned long long tr2_hid_bit_of(const char *src) {
    if (!src || !src[0] || !src[1] || src[2] != ' ') return 0;
    for (int i = 0; i < TR2_HID_COUNT; i++)
        if (src[0] == tr2_hid_names[i][0] && src[1] == tr2_hid_names[i][1])
            return 1ull << i;
    return 0;
}

static void tr2_compare_mask_init(void) {
    const char *e = getenv("RB_TR2_COMPARE");
    if (!e || !*e) return;
    if (!strcmp(e, "none")) { tr2_compare_mask = 0; return; }
    if (!strcmp(e, "all")) { tr2_compare_mask = (1ull << TR2_HID_COUNT) - 1ull; return; }
    char buf[256];
    snprintf(buf, sizeof buf, "%s", e);
    for (char *t = strtok(buf, ","); t; t = strtok(NULL, ",")) {
        while (*t == ' ') t++;
        for (int i = 0; i < TR2_HID_COUNT; i++) {
            if (t[0] == tr2_hid_names[i][0] && t[1] == tr2_hid_names[i][1] &&
                (t[2] == 0 || t[2] == ' ')) {
                tr2_compare_mask |= 1ull << i;
                break;
            }
        }
    }
}
/* C392 / R0 cross-check: trace ab_idx is the card's LOCAL declared ability index
 * (0..rb_card_num_abilities-1), never a rust_id, global_aidx, or unique_abilities
 * index. Non-fatal diagnostic on stderr so canonical stdout is untouched and
 * pre-existing traces keep their verdicts while misuse is counted/visible. */
static int s_ability_slot_oob = 0;
static void check_declared_ability_slot(TestGame *tg, int cid, int ab_idx, const char *raw_tok,
                                        const char *op) {
    if (ab_idx >= RB_GAINED_ABILITY_INDEX_BASE) {
        /* Gained namespace: RB_GAINED_ABILITY_INDEX_BASE + gained_idx. */
        int gidx = ab_idx - RB_GAINED_ABILITY_INDEX_BASE;
        int ng = rb_card_num_gained_abilities(&tg->state, cid);
        if (gidx >= ng) {
            s_ability_slot_oob++;
            fprintf(stderr, "[ABILITY_SLOT_OOB] op=%s tok=%s cid=%d ns=gained ab_idx=%d gidx=%d max_gained=%d\n",
                    op, raw_tok ? raw_tok : "?", cid, ab_idx, gidx, ng);
        }
        return;
    }
    int nab = rb_card_num_abilities((uint32_t)cid);
    if (ab_idx >= nab) {
        s_ability_slot_oob++;
        fprintf(stderr, "[ABILITY_SLOT_OOB] op=%s tok=%s cid=%d ns=printed ab_idx=%d declared_n=%d\n",
                op, raw_tok ? raw_tok : "?", cid, ab_idx, nab);
    }
}

static void reset_maps(void) {
    for (int i = 0; i < TR2_MAX_RUST_ID; i++) c_of_rust[i] = -1;
    for (int i = 0; i < RB_MAX_CARD_IDS; i++) rust_of_c[i] = -1;
}

static const char *cid_no(int cid) {
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return "?";
    if (card_no_cache[cid][0]) return card_no_cache[cid];
    Card c;
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) {
        snprintf(card_no_cache[cid], sizeof card_no_cache[cid], "#%d", cid);
        return card_no_cache[cid];
    }
    const char *s = rb_card_string(c.card_no_idx);
    snprintf(card_no_cache[cid], sizeof card_no_cache[cid], "%s", s ? s : "?");
    rb_free_card(&c);
    return card_no_cache[cid];
}

/* Resolve rust_id -> C instance id (creating a distinct C card copy on first
 * sight). card_no_hint is required the first time a rust_id is seen. */
static int ensure_cid(TestGame *tg, int rid, const char *card_no_hint) {
    if (rid < 0 || rid >= TR2_MAX_RUST_ID) return -1;
    if (c_of_rust[rid] >= 0) return c_of_rust[rid];
    if (!card_no_hint || !card_no_hint[0] || card_no_hint[0] == '#') return -1;
    int cid = test_new_id(tg, card_no_hint);
    if (cid < 0) cid = rb_find_card_by_no(card_no_hint);
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return -1;
    c_of_rust[rid] = cid;
    rust_of_c[cid] = rid;
    return cid;
}

/* Parse a token of the form card_no@rust_id (or "-" for empty). */
static int parse_card_token(TestGame *tg, const char *tok, int *out_cid) {
    if (!tok || !strcmp(tok, "-") || !tok[0]) return 0;
    const char *at = strrchr(tok, '@');
    if (!at) return 0;
    char no[128];
    size_t len = (size_t)(at - tok);
    if (len >= sizeof no) len = sizeof no - 1;
    memcpy(no, tok, len);
    no[len] = 0;
    int rid = atoi(at + 1);
    int cid = ensure_cid(tg, rid, no);
    if (cid < 0) return -1;
    *out_cid = cid;
    return 1;
}

static RbBag *zone_bag(GameState *g, int pl, const char *name) {
    if (pl < 0 || pl > 1) return NULL;
    RbPlayer *P = &g->p[pl];
    if (!strcmp(name, "hand")) return &P->hand;
    if (!strcmp(name, "deck")) return &P->deck;
    if (!strcmp(name, "waitroom") || !strcmp(name, "discard")) return &P->discard;
    if (!strcmp(name, "live")) return &P->live;
    if (!strcmp(name, "success")) return &P->success;
    if (!strcmp(name, "energy")) return &P->energy;
    if (!strcmp(name, "energy_deck")) return &P->energy_deck;
    return NULL;
}

static int active_seat_of(const GameState *g) {
    int idx = rb_gsc_active_player_index(g);
    if (idx == 0 || idx == 1) return idx;
    return (g->first_attacker == 1) ? 1 : 0;
}

static int parse_int_csv(const char *s, int *out, int max);

/* Import one `CL <tag> <entries>` line (Rust's hidden constant-ownership
 * ledgers). Entries are comma-separated `<cid>:<val>` or `<cid>:<color>:<val>`,
 * keyed by rust_id; translate to C ids through c_of_rust and ADD into the
 * target ledger (CL N merges Rust's two need-heart sources). `CL X` is the
 * constant cost-set ledger, which C tracks via cost_is_constant_host(). */
static void import_cl_line(GameState *g, const char *tag, const char *s) {
    if (!g || !tag || !s || !*s || !strcmp(s, "-")) return;
    if (!strcmp(tag, "T") || !strcmp(tag, "R")) {
        int a = 0, b = 0;
        if (sscanf(s, "%d %d", &a, &b) == 2) {
            if (!strcmp(tag, "T")) {
                g->mods.p1_constant_total_score_bonus = (int16_t)a;
                g->mods.p2_constant_total_score_bonus = (int16_t)b;
            } else {
                g->mods.p1_success_zone_score_ref_bonus = (int16_t)a;
                g->mods.p2_success_zone_score_ref_bonus = (int16_t)b;
            }
        }
        return;
    }
    RbSparseI16 *target = NULL;
    int per_color = 0;
    if (!strcmp(tag, "B")) target = &g->mods.constant_blade;
    else if (!strcmp(tag, "C")) target = &g->mods.constant_cost;
    else if (!strcmp(tag, "S")) target = &g->mods.constant_score;
    else if (!strcmp(tag, "H")) { target = &g->mods.constant_heart; per_color = 1; }
    else if (!strcmp(tag, "N")) { target = &g->mods.constant_need_heart; per_color = 1; }
    else if (!strcmp(tag, "ZB")) target = &g->mods.success_zone_blade_bonuses;
    else if (!strcmp(tag, "ZS")) target = &g->mods.success_zone_score_bonuses;
    else if (!strcmp(tag, "ZH")) { target = &g->mods.success_zone_heart_bonuses; per_color = 1; }
    else if (!strcmp(tag, "X")) target = &g->mods.constant_cost_set;
    else return;
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", s);
    char *q = strtok(buf, ",");
    while (q) {
        int rid = 0, color = 0, val = 0;
        int nf = per_color ? sscanf(q, "%d:%d:%d", &rid, &color, &val)
                           : sscanf(q, "%d:%d", &rid, &val);
        if (nf == (per_color ? 3 : 2) && rid >= 0 && rid < TR2_MAX_RUST_ID && val != 0) {
            int cid = c_of_rust[rid];
            if (cid >= 0 && cid < RB_MAX_CARD_IDS) {
                int key = per_color ? (cid * 8 + color) : cid;
                rb_si16_add(target, key, (int16_t)val, 0);
            }
        }
        q = strtok(NULL, ",");
    }
}

/* ---- Trace-v3 hidden-ledger import helpers ------------------------------
 * Rust emits these on every canonical block; C imports them authoritatively
 * on SYNC/RESYNC (clearing its own copy first). normalize_line excludes the
 * prefixes whose bit is clear in tr2_compare_mask; the verified-clean ledgers
 * are ON by default (see TR2_HID_CLEAN_DEFAULT). All card ids are rust_ids
 * mapped through c_of_rust, which pass 1 (Z/ST/U/REV) has already populated. */
static int tr_rid_to_cid(int rid) {
    if (rid < 0 || rid >= TR2_MAX_RUST_ID) return -1;
    int cid = c_of_rust[rid];
    if (cid < 0 || cid >= RB_MAX_CARD_IDS) return -1;
    return cid;
}

/* RC — standing heart-recolour conversions (Q353):
 * <rid>:<dest>:<n_src>[:<color>:<snap>:<shifted>...];...  or "-". */
static void import_rc_line(GameState *g, const char *s) {
    rb_mods_clear_recolour(&g->mods);
    if (!s || !*s || !strcmp(s, "-")) return;
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", s);
    char *ent = buf;
    while (ent && *ent) {
        char *semi = strchr(ent, ';');
        if (semi) *semi = 0;
        int rid = -1, dest = -1, nsrc = 0;
        if (sscanf(ent, "%d:%d:%d", &rid, &dest, &nsrc) == 3) {
            int cid = tr_rid_to_cid(rid);
            if (cid >= 0) {
                RbHeartRecolour *conv = rb_mods_add_recolour(&g->mods, cid, dest);
                const char *p = ent;
                for (int k = 0; k < 3 && p; k++) {
                    const char *c = strchr(p, ':');
                    p = c ? c + 1 : NULL;
                }
                for (int i = 0; i < nsrc && p && *p; i++) {
                    int col = 0, snap = 0, shifted = 0;
                    if (sscanf(p, "%d:%d:%d", &col, &snap, &shifted) != 3) break;
                    if (conv && rb_mods_recolour_add_src(conv, col, snap) && conv->n_src > 0)
                        conv->src[conv->n_src - 1].shifted = (int16_t)shifted;
                    const char *c1 = strchr(p, ':');
                    const char *c2 = c1 ? strchr(c1 + 1, ':') : NULL;
                    const char *c3 = c2 ? strchr(c2 + 1, ':') : NULL;
                    p = c3 ? c3 + 1 : NULL;
                }
            }
        }
        ent = semi ? semi + 1 : NULL;
    }
}

/* HM — heart colour multipliers (`set_heart_type`, heart.rs:212-231
 * `set_heart_color_multiplier`): <rid>:<color_index>,... or "-". Its sibling
 * HO — 「元々持つハートはNになる」 overrides (<rid>:<color>:<count>) and HC —
 * heart copies (<rid>:<src_rid>). Three maps the TE ledger cannot rebuild: TE
 * records the temp-effect payload, which is a card id, never the colour. A
 * SYNC taken before a live check therefore lost the conversion
 * (bot_converts_member_with_most_non_pink_hearts_under_josho judged the
 * converted member's hearts unconverted). */
static void import_hm_line(GameState *g, const char *s) {
    rb_si16_clear(&g->mods.heart_multiplier);
    if (!s || !*s || !strcmp(s, "-")) return;
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", s);
    for (char *q = strtok(buf, ","); q; q = strtok(NULL, ",")) {
        int rid = -1, color = -1;
        if (sscanf(q, "%d:%d", &rid, &color) != 2) continue;
        int cid = tr_rid_to_cid(rid);
        if (cid >= 0 && color >= 0)
            rb_mods_set_heart_color_multiplier(&g->mods, cid, color);
    }
}

static void import_ho_line(GameState *g, const char *s) {
    rb_si16_clear(&g->mods.heart_color_override);
    rb_si16_clear(&g->mods.heart_override_count);
    if (!s || !*s || !strcmp(s, "-")) return;
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", s);
    for (char *q = strtok(buf, ","); q; q = strtok(NULL, ",")) {
        int rid = -1, color = -1, count = 0;
        if (sscanf(q, "%d:%d:%d", &rid, &color, &count) != 3) continue;
        int cid = tr_rid_to_cid(rid);
        if (cid >= 0 && color >= 0)
            rb_mods_set_heart_override(&g->mods, cid, color, count);
    }
}

static void import_hc_line(GameState *g, const char *s) {
    rb_si16_clear(&g->mods.heart_copy);
    if (!s || !*s || !strcmp(s, "-")) return;
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", s);
    for (char *q = strtok(buf, ","); q; q = strtok(NULL, ",")) {
        int rid = -1, src_rid = -1;
        if (sscanf(q, "%d:%d", &rid, &src_rid) != 2) continue;
        int cid = tr_rid_to_cid(rid);
        int src = tr_rid_to_cid(src_rid);
        if (cid >= 0 && src >= 0) rb_mods_set_heart_copy(&g->mods, cid, src);
    }
}

/* Rust's AbilityTrigger::canonical_key() English vocabulary -> the wire token
 * C's rb_trigger_is/trigger_text_matches actually match against (rabuka.h
 * RB_TSTR_*). Without this, an imported "live_start" invalidation never
 * matched the C check for "ライブ開始時" and silenced abilities fired anyway. */
static const char *tr_trigger_wire_token(const char *key) {
    if (!strcmp(key, "activation")) return RB_TSTR_ACTIVATION;
    if (!strcmp(key, "auto")) return RB_TSTR_AUTO;
    if (!strcmp(key, "constant")) return RB_TSTR_CONSTANT;
    if (!strcmp(key, "debut")) return RB_TSTR_DEBUT;
    if (!strcmp(key, "live_start")) return RB_TSTR_LIVE_START;
    if (!strcmp(key, "live_success")) return RB_TSTR_LIVE_SUCCESS;
    return key;
}

/* AI — ability invalidations: <rid>:<trigger>:<duration>:<created_turn>;... */
static void import_ai_line(GameState *g, const char *s, int first) {
    if (first) g->n_ability_invalidations = 0;
    if (!s || !*s || !strcmp(s, "-")) return;
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", s);
    char *ent = buf;
    while (ent && *ent) {
        char *semi = strchr(ent, ';');
        if (semi) *semi = 0;
        char *c1 = strchr(ent, ':');
        char *c2 = c1 ? strchr(c1 + 1, ':') : NULL;
        char *c3 = c2 ? strchr(c2 + 1, ':') : NULL;
        if (c1 && c2 && c3) {
            *c1 = *c2 = *c3 = 0;
            int cid = tr_rid_to_cid(atoi(ent));
            if (cid >= 0) {
                RbAbilityInvalidation *e = rb_ability_invalidation_new(g);
                if (e) {
                    e->card_id = cid;
                    snprintf(e->trigger, sizeof e->trigger, "%s",
                             tr_trigger_wire_token(c1 + 1));
                    snprintf(e->duration, sizeof e->duration, "%s", c2 + 1);
                    e->created_turn = atoi(c3 + 1);
                }
            }
        }
        ent = semi ? semi + 1 : NULL;
    }
}

/* GA — authoritative gained-ability store (`gained_card_abilities` in Rust,
 * `gained_slots` in C). FNV-1a 32-bit over full_text + 0 + triggers, matching
 * engine/tests/helpers/trace.rs:ga_hash. */
static uint32_t tr2_ga_hash(const char *full_text, const char *triggers) {
    uint32_t h = 0x811c9dc5u;
    for (const char *s = full_text ? full_text : ""; *s; s++) {
        h ^= (uint8_t)*s;
        h *= 0x01000193u;
    }
    h ^= 0u;
    h *= 0x01000193u;
    for (const char *s = triggers ? triggers : ""; *s; s++) {
        h ^= (uint8_t)*s;
        h *= 0x01000193u;
    }
    return h;
}

/* Import one `GA <rid>:<hash>[,<hash>...];...` line (or `GA -`). Rust's
 * `clear_gained_abilities_for_card` mutates no rendered board line, so without
 * this ledger the pre-op SYNC was suppressed and C kept a revoked 常時 grant
 * on its own gained store, re-applying withdrawn blades on the next recalc
 * (revoking_the_gained_constant_withdraws_every_blade). Authoritative on SYNC:
 * drop any C slot whose ordered hash list disagrees with Rust's (a matching
 * prefix keeps its tail removed; otherwise clear the whole slot). */
static void import_ga_line(GameState *g, const char *s) {
    int ga_rid[128], ga_n[128], n_ga = 0;
    uint32_t ga_hash[128][8];
    if (s && *s && strcmp(s, "-")) {
        char buf[TR2_LINE];
        snprintf(buf, sizeof buf, "%s", s);
        char *ent = buf;
        while (ent && *ent && n_ga < 128) {
            char *semi = strchr(ent, ';');
            if (semi) *semi = 0;
            char *colon = strchr(ent, ':');
            if (colon) {
                *colon = 0;
                int rid = atoi(ent);
                int k = 0;
                char *hs = colon + 1;
                while (hs && *hs && k < 8) {
                    char *comma = strchr(hs, ',');
                    if (comma) *comma = 0;
                    ga_hash[n_ga][k++] = (uint32_t)strtoul(hs, NULL, 10);
                    hs = comma ? comma + 1 : NULL;
                }
                ga_rid[n_ga] = rid;
                ga_n[n_ga] = k;
                n_ga++;
            }
            ent = semi ? semi + 1 : NULL;
        }
    }
    for (int slot = 0; slot < g->n_gained_slots; slot++) {
        int cid = g->gained_slots[slot].card_id;
        if (cid < 0 || cid >= RB_MAX_CARD_IDS) continue;
        int rid = rust_of_c[cid];
        int exp = -1;
        for (int k = 0; k < n_ga; k++)
            if (ga_rid[k] == rid) { exp = k; break; }
        int want_n = exp >= 0 ? ga_n[exp] : 0;
        int have_n = g->gained_slots[slot].n;
        if (want_n == have_n) {
            int same = 1;
            for (int i = 0; i < want_n; i++) {
                const Ability *ab = g->gained_slots[slot].abilities[i];
                if (tr2_ga_hash(ab ? ab->full_text : NULL, ab ? ab->triggers : NULL)
                    != ga_hash[exp][i]) { same = 0; break; }
            }
            if (same) continue;
        }
        int prefix = (exp >= 0 && want_n < have_n);
        if (prefix) {
            for (int i = 0; i < want_n; i++) {
                const Ability *ab = g->gained_slots[slot].abilities[i];
                if (tr2_ga_hash(ab ? ab->full_text : NULL, ab ? ab->triggers : NULL)
                    != ga_hash[exp][i]) { prefix = 0; break; }
            }
        }
        if (prefix) {
            while (g->gained_slots[slot].n > want_n)
                rb_remove_gained_ability(g, cid, g->gained_slots[slot].n - 1);
        } else {
            rb_clear_gained_abilities_for_card(g, cid);
        }
    }
}

/* SN — performance snapshots:
 * <seat>:<turn>:<th8>:<surplus8>:<score>:<success>:<notes>:<n_lives>
 *   [: <rid>,<score>,<passed>,<req8>,<fill8> ...]  ;  ...   or "-".
 *
 * Authoritative on SYNC: Rust's canonical SN is the hidden state a fixture
 * poke may have mutated (tests inject snapshot.total_hearts directly), and
 * Rust's GameState is not rebuilt by a fixture poke. C-only carriers that the
 * SN line does not serialize (raw allocations, yell cards/blade hearts,
 * p0_wins/p1_wins) are preserved from the matching pre-SYNC snapshot entry so
 * the live-success pass can still rerun after the fixture mutation. */
static void import_sn_line(GameState *g, const char *s, int preserve_live_history) {
    int n_old = preserve_live_history ? g->n_snapshots : 0;
    RbLiveSnapshot *old = NULL;
    if (n_old > 0) {
        old = (RbLiveSnapshot *)malloc((size_t)n_old * sizeof(*old));
        if (old) memcpy(old, g->snapshots, (size_t)n_old * sizeof(*old));
        else n_old = 0;
    }
    g->n_snapshots = 0;
    if (!s || !*s || !strcmp(s, "-")) { free(old); return; }
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", s);
    char *ent = buf;
    int idx = 0;
    while (ent && *ent) {
        char *semi = strchr(ent, ';');
        if (semi) *semi = 0;
        char *f[64];
        int nf = 0;
        char *p = ent;
        while (p && nf < 64) {
            f[nf++] = p;
            char *c = strchr(p, ':');
            if (c) { *c = 0; p = c + 1; } else p = NULL;
        }
        if (nf >= 8) {
            int seat = atoi(f[0]);
            int turn = atoi(f[1]);
            int th[8] = {0}, su[8] = {0};
            parse_int_csv(f[2], th, 8);
            parse_int_csv(f[3], su, 8);
            int score = atoi(f[4]);
            int success = atoi(f[5]);
            int notes = atoi(f[6]);
            int nl = atoi(f[7]);
            if (nl < 0) nl = 0;
            if (nl > RB_MAX_LIVE_CARDS) nl = RB_MAX_LIVE_CARDS;
            if (nf >= 8 + nl * 5) {
                RbLiveSnapshot tmp;
                memset(&tmp, 0, sizeof tmp);
                tmp.player = (int8_t)seat;
                tmp.turn = (uint8_t)turn;
                int sum = 0;
                for (int c = 0; c < 8; c++) {
                    tmp.total_hearts[c] = (uint8_t)th[c];
                    tmp.surplus_per_color[c] = (int16_t)su[c];
                    sum += su[c];
                }
                tmp.surplus_hearts = (int16_t)sum;
                tmp.total_score = (uint8_t)score;
                tmp.success = (uint8_t)success;
                tmp.note_icons = (int16_t)notes;
                tmp.n_lives = (uint8_t)nl;
                const RbLiveSnapshot *oldp = NULL;
                if (idx < n_old && old && old[idx].player == (int8_t)seat &&
                    (int)old[idx].turn == turn) {
                    oldp = &old[idx];
                    tmp.p0_wins = oldp->p0_wins;
                    tmp.p1_wins = oldp->p1_wins;
                    tmp.n_yell_cards = oldp->n_yell_cards;
                    memcpy(tmp.yell_cards, oldp->yell_cards, sizeof tmp.yell_cards);
                    memcpy(tmp.yell_blade_hearts, oldp->yell_blade_hearts,
                           sizeof tmp.yell_blade_hearts);
                }
                for (int i = 0; i < nl; i++) {
                    int cid = tr_rid_to_cid(atoi(f[8 + i * 5]));
                    tmp.lives[i] = (int16_t)(cid >= 0 ? cid : -1);
                    tmp.live_score_detail[i] = (uint8_t)atoi(f[8 + i * 5 + 1]);
                    tmp.live_passed[i] = (uint8_t)atoi(f[8 + i * 5 + 2]);
                    int req[8] = {0}, fill[8] = {0};
                    parse_int_csv(f[8 + i * 5 + 3], req, 8);
                    parse_int_csv(f[8 + i * 5 + 4], fill, 8);
                    for (int c = 0; c < 8; c++) {
                        tmp.live_required[i][c] = (uint8_t)req[c];
                        tmp.live_filled[i][c] = (uint8_t)fill[c];
                    }
                    if (oldp && i < oldp->n_lives && oldp->lives[i] == tmp.lives[i]) {
                        memcpy(tmp.alloc_filled[i], oldp->alloc_filled[i], 8);
                    } else {
                        /* No preserved raw allocation: reconstruct from the
                           serialized filled buckets when Rust already populated. */
                        for (int c = 0; c < 8; c++)
                            tmp.alloc_filled[i][c] = (uint8_t)fill[c];
                    }
                }
                if (rb_gsc_snapshot_reserve(g, g->n_snapshots + 1)) {
                    g->snapshots[g->n_snapshots++] = tmp;
                }
            }
        }
        ent = semi ? semi + 1 : NULL;
        idx++;
    }
    free(old);
}

typedef struct { int card_rid; int amount; int color; } TrTeItem;

static int tr_parse_te_items(const char *payload, TrTeItem *out, int max) {
    int n = 0;
    if (!payload || !*payload || !strcmp(payload, "-")) return 0;
    char buf[4096];
    snprintf(buf, sizeof buf, "%s", payload);
    char *p = buf;
    while (p && *p && n < max) {
        char *comma = strchr(p, ',');
        if (comma) *comma = 0;
        int card = -1, amt = 0, col = -1;
        int nf = sscanf(p, "%d:%d:%d", &card, &amt, &col);
        if (nf >= 2) {
            out[n].card_rid = card;
            out[n].amount = amt;
            out[n].color = (nf >= 3) ? col : -1;
            n++;
        }
        p = comma ? comma + 1 : NULL;
    }
    return n;
}

static void tr_push_te(GameState *g, int card_cid, int dur, int blade, int score,
                       int cost, int heart_col, int heart_amt, int revert_kind,
                       int prev, int prev2) {
    RbTempEffect *te = rb_temp_effect_new(g);
    if (!te) return;
    te->card_id = (int16_t)card_cid;
    te->dur = (int16_t)dur;
    te->blade = (int16_t)blade;
    te->score = (int16_t)score;
    te->cost = (int16_t)cost;
    if (heart_col >= 0 && heart_col < 8) te->heart[heart_col] = (int16_t)heart_amt;
    te->revert_kind = (int16_t)revert_kind;
    te->previous_value = (int16_t)prev;
    te->previous_value2 = (int16_t)prev2;
    te->gained_card_id = -1;
    te->gained_index = -1;
}

/* TE — temporary effects: <effect_type>|<duration>|<target_seat>|<kind>|<payload>;...
 * Additive revert records map 1:1 onto C's RbTempEffect. Set/override/gained
 * kinds are counted as unsupported rather than silently mis-mapped. */
static void import_te_line(GameState *g, const char *s, Tr2Stats *st) {
    g->n_temp_effects = 0;
    if (!s || !*s || !strcmp(s, "-")) return;
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", s);
    char *ent = buf;
    while (ent && *ent) {
        char *semi = strchr(ent, ';');
        if (semi) *semi = 0;
        char *f[5] = {0};
        char *p = ent;
        for (int i = 0; i < 4 && p; i++) {
            f[i] = p;
            char *bar = strchr(p, '|');
            if (bar) { *bar = 0; p = bar + 1; } else p = NULL;
        }
        if (p) f[4] = p;
        if (f[0] && f[1] && f[2] && f[3] && f[4]) {
            const char *etype = f[0];
            int dur = rb_parse_duration(f[1]);
            int tseat = atoi(f[2]);
            const char *kind = f[3];
            const char *payload = f[4];
            int is_gain_blade = !strncmp(etype, "gain_blade", 10);
            int is_gain_heart = !strncmp(etype, "gain_heart", 10);
            int is_mod_cost = !strcmp(etype, "modify_cost");
            int is_mod_score = !strncmp(etype, "modify_score_", 13) &&
                               strcmp(etype, "modify_score_set") != 0;
            if (!strcmp(etype, "grant_blade_heart")) {
                tr_push_te(g, -1, dur, 0, 0, 0, -1, 0, RB_REVERT_ORANGE_GRANT, tseat, 0);
            } else if (is_gain_blade || is_gain_heart || is_mod_cost || is_mod_score) {
                if (!strcmp(kind, "all")) {
                    if (st) st->te_unsupported++;
                } else {
                    TrTeItem items[16];
                    int ni = tr_parse_te_items(payload, items, 16);
                    for (int i = 0; i < ni; i++) {
                        int cid = tr_rid_to_cid(items[i].card_rid);
                        if (cid < 0) continue;
                        int col = items[i].color;
                        if (is_gain_heart && (col < 0 || col >= 8)) col = 1; /* heart01 */
                        if (is_gain_blade)
                            tr_push_te(g, cid, dur, items[i].amount, 0, 0, -1, 0,
                                       RB_REVERT_NONE, 0, 0);
                        else if (is_gain_heart)
                            tr_push_te(g, cid, dur, 0, 0, 0, col, items[i].amount,
                                       RB_REVERT_NONE, 0, 0);
                        else if (is_mod_cost)
                            tr_push_te(g, cid, dur, 0, 0, items[i].amount, -1, 0,
                                       RB_REVERT_NONE, 0, 0);
                        else
                            tr_push_te(g, cid, dur, 0, items[i].amount, 0, -1, 0,
                                       RB_REVERT_NONE, 0, 0);
                    }
                }
            } else if (st) {
                st->te_unsupported++;
            }
        }
        ent = semi ? semi + 1 : NULL;
    }
}

/* Hidden C-side history saved across a full SYNC reset. A delta SYNC (Rust's
 * open prompt matches C's live prompt) uses a zeroed ImportSaved and leaves
 * the paused ability queue / choice untouched. */
typedef struct {
    int preserve_live_history;
    int n_temp_save;
    int n_use_save;
    int use_turn_save;
    int *use_rid, *use_abidx, *use_cnt;
    int n_wi;
    int wi_ids[64], wi_owner[64];
} ImportSaved;

static void load_block(TestGame *tg, char **lines, int n, Tr2Stats *st,
                       int preserve_live_history);

/* Import a canonical state block into the CURRENT GameState (no reset). */
static void import_block_lines(TestGame *tg, char **lines, int n, Tr2Stats *st,
                               const ImportSaved *sv) {
    int preserve_live_history = sv->preserve_live_history;
    int n_temp_save = sv->n_temp_save;
    int n_use_save = sv->n_use_save;
    int use_turn_save = sv->use_turn_save;
    int *use_rid = sv->use_rid, *use_abidx = sv->use_abidx, *use_cnt = sv->use_cnt;
    int n_wi = sv->n_wi;
    /* Cards that left the stage in this block's ME movements: their spent
       ターンN回 uses reset (Q59). Re-applied after the saved ledger restore. */
    int cleared_use_ids[8];
    int n_cleared_use = 0;
    int wi_ids[64], wi_owner[64];
    memcpy(wi_ids, sv->wi_ids, sizeof wi_ids);
    memcpy(wi_owner, sv->wi_owner, sizeof wi_owner);
    GameState *g = &tg->state;
    /* GR — Rust GameResult token, applied after pass 1 has parsed FA (the
       role->seat mapping needs first_attacker). -1 = line absent. */
    int gr_kind = -1;
    /* Full per-state reset (including ability queue, choice routing, mods and
     * rules side tables) WITHOUT touching the monotonic card-copy pool: all
     * rust_id -> C id assignments stay valid and distinct.
     *
     * Rust's fixture pokes (`game.state.player1.stage_hearts = Some(...)`,
     * `put_on_deck_top`, etc.) emit SYNC but NEVER rebuild GameState, so
     * `performance_snapshots` and the live-history fields derived from it
     * survive across them. C's `test_game_new()` memsets the whole TestGame,
     * which wiped `n_snapshots` and made every later LVD re-derive hearts from
     * the base stage pipeline alone (losing the yell blade hearts stored in
     * the performance snapshot). Save/restore that hidden live history on
     * SYNC imports; RESYNCs after a divergence still reset it cleanly.
     *
     * ability_invalidations is untracked semantic state (not in canonical_lines),
     * yet Rust's GameState keeps it across fixture SYNCs. test_game_new() would
     * wipe it, so a live-end invalidation registered before a fixture poke
     * (e.g. Kanon's 登場 silencing 米女メイ's ライブ開始時, then stage_energy()
     * emitting SYNC at LiveCardSetSecondAttacker) would be lost and the silenced
     * ability would fire. Preserve the invalidation ledger across the import. */
    for (int i = 0; i < n; i++) {
        char buf[TR2_LINE];
        snprintf(buf, sizeof buf, "%s", lines[i]);
        char *tok[16];
        int nt = 0;
        char *p = strtok(buf, " \t");
        while (p && nt < 16) { tok[nt++] = p; p = strtok(NULL, " \t"); }
        if (!nt) continue;
        if (!strcmp(tok[0], "Z") && nt >= 3) {
            int pl = atoi(tok[1]) - 1;
            RbBag *b = zone_bag(g, pl, tok[2]);
            if (!b) continue;
            b->n = 0;
            if (nt >= 4 && strcmp(tok[3], "-")) {
                char *q = strtok(tok[3], ",");
                while (q && b->n < RB_MAX_ZONE) {
                    int cid = -1;
                    int r = parse_card_token(tg, q, &cid);
                    if (r == 1) rb_bag_push(b, cid);
                    else if (r < 0) st->load_missing++;
                    q = strtok(NULL, ",");
                }
            }
        } else if (!strcmp(tok[0], "ST") && nt >= 5) {
            int pl = atoi(tok[1]) - 1;
            if (pl < 0 || pl > 1) continue;
            for (int a = 0; a < 3; a++) {
                int cid = -1;
                int r = parse_card_token(tg, tok[2 + a], &cid);
                if (r == 1) { g->p[pl].stage[a] = cid; g->p[pl].stage_wait[a] = 0; }
                else {
                    g->p[pl].stage[a] = -1;
                    g->p[pl].stage_wait[a] = 0;
                    if (r < 0) st->load_missing++;
                }
            }
        } else if (!strcmp(tok[0], "U") && nt >= 4) {
            int pl = atoi(tok[1]) - 1, a = atoi(tok[2]);
            if (pl < 0 || pl > 1 || a < 0 || a >= RB_STAGE_SIZE) continue;
            RbBag *b = &g->p[pl].under_cards[a];
            b->n = 0;
            if (strcmp(tok[3], "-")) {
                char *q = strtok(tok[3], ",");
                while (q && b->n < RB_MAX_ZONE) {
                    int cid = -1;
                    int r = parse_card_token(tg, q, &cid);
                    if (r == 1) rb_bag_push(b, cid);
                    else if (r < 0) st->load_missing++;
                    q = strtok(NULL, ",");
                }
            }
        } else if (!strcmp(tok[0], "REV") && nt >= 2) {
            rb_clear_revealed_cards(g);
            if (strcmp(tok[1], "-")) {
                char *q = strtok(tok[1], ",");
                while (q) {
                    int cid = -1;
                    int r = parse_card_token(tg, q, &cid);
                    if (r == 1)
                        rb_revealed_push_raw(g, cid);
                    else if (r < 0) st->load_missing++;
                    q = strtok(NULL, ",");
                }
            }
            /* REV alone is a card-only fixture push (has_meta = 0). RV, when
               present, rebuilds per-entry metadata through the push below. */
        } else if (!strcmp(tok[0], "E") && nt >= 3) {
            test_set_energy_active(tg, atoi(tok[1]) - 1, atoi(tok[2]));
        } else if (!strcmp(tok[0], "FA") && nt >= 2) {
            int fa = atoi(tok[1]) ? 1 : 0;
            g->first_attacker = fa;
            g->second_attacker = fa ^ 1;
        } else if (!strcmp(tok[0], "PH") && nt >= 2) {
            /* Raw line is "PH <display phase (may contain spaces)> <turn>". */
            const char *body = lines[i] + 3;
            const char *last_sp = strrchr(body, ' ');
            if (last_sp) {
                char phname[128];
                size_t len = (size_t)(last_sp - body);
                if (len >= sizeof phname) len = sizeof phname - 1;
                memcpy(phname, body, len);
                phname[len] = 0;
                int turn = atoi(last_sp + 1);
                /* NOTE: RbPhase enum order puts MULLIGAN_*, LIVE_SET_SECOND and
                 * PERFORMANCE_SECOND AFTER RB_PHASE_DONE, so scan to the max
                 * enum value (and stop when rb_phase_display goes blank). */
                for (int ph = 0; ph <= RB_PHASE_PERFORMANCE_SECOND; ph++) {
                    const char *disp = rb_phase_display((RbPhase)ph);
                    if (disp && !strcmp(disp, phname)) { g->phase = (RbPhase)ph; break; }
                }
                g->turn = turn;
            }
        } else if (!strcmp(tok[0], "TP") && nt >= 2) {
            /* Rust GameState.current_turn_phase — an independent field, not a
               function of current_phase (rule 10.5.1 can pause with
               TurnPhase::Live and Phase::Draw). Must be imported in pass 1:
               active_player() derives the active seat from it, and g->active
               is computed right after this loop. Parsing it in pass 2 left
               g->active stuck on the old turn during P2's main phase. */
            if (!strcmp(tok[1], "Live"))
                g->current_turn_phase = RB_GSC_TP_LIVE;
            else if (!strcmp(tok[1], "SecondAttackerNormal"))
                g->current_turn_phase = RB_GSC_TP_SECOND_ATTACKER_NORMAL;
            else
                g->current_turn_phase = RB_GSC_TP_FIRST_ATTACKER_NORMAL;
        } else if (!strcmp(tok[0], "GR") && nt >= 2) {
            if (!strcmp(tok[1], "first")) gr_kind = 0;
            else if (!strcmp(tok[1], "second")) gr_kind = 1;
            else if (!strcmp(tok[1], "draw")) gr_kind = 2;
            else gr_kind = 3;
        }
    }
    if (gr_kind >= 0) {
        /* Rust GameResult is role-based; C's `winner` is a seat index (0/1),
           2 = draw, -1 = ongoing. */
        if (gr_kind == 0) g->winner = g->first_attacker;
        else if (gr_kind == 1) g->winner = g->second_attacker;
        else if (gr_kind == 2) g->winner = 2;
        else g->winner = -1;
    }
    g->active = active_seat_of(g);

    /* Pass 2: orientations and modifiers (mods were zeroed by test_game_new,
     * and M lines carry absolute totals). */
    int wi_imp_ids[128], wi_imp_owner[128], n_wi_imp = 0;
    int wi_from_block = 0, ai_seen = 0, te_seen = 0, ga_seen = 0;
    char ga_line[TR2_LINE] = "-";
    /* Rust's `M heart` lines are EFFECTIVE totals per colour:
       get_heart_modifier adds the Heart00 (index 0) wildcard bucket to every
       non-zero colour query. Importing those totals verbatim doubled the
       wildcard (bucket 0 = 2, buckets 1..7 = 2 -> effective 4). Collect the 8
       effective values per card and reconstruct the raw buckets after the
       loop: bucket0 = v[0], specific[c] = v[c] - v[0]. */
    int heart_imp_card[256], heart_imp_val[256][8], n_heart_imp = 0;
    /* `M blade <id> <total>` carries the ADDITIVE TOTAL (entry.set + entry.add)
       and `M bladeset <id> <set>` the ABSOLUTE override; applying the total to
       the add channel AND the set line to the set channel would double-count
       (add 3 + set 3). Defer both and split after the loop:
       set = bladeset, add = total - set. */
    int blade_imp_card[256], blade_imp_total[256], blade_imp_set[256], n_blade_imp = 0;
    /* The same total/set split for the score and cost channels: `M score` /
       `M cost` carry Rust's entry.total() (set + additive) while `M scoreset` /
       `M costset` carry the absolute override. Importing the total as an
       additive delta turned a SET (Q304: cost set to 10) into a +10 increase
       (printed 15 + 10 = 25). */
    int score_imp_card[256], score_imp_total[256], score_imp_set[256], n_score_imp = 0;
    int cost_imp_card[256], cost_imp_total[256], cost_imp_set[256], n_cost_imp = 0;
    for (int i = 0; i < n; i++) {
        char buf[TR2_LINE];
        snprintf(buf, sizeof buf, "%s", lines[i]);
        char *tok[16];
        int nt = 0;
        char *p = strtok(buf, " \t");
        while (p && nt < 16) { tok[nt++] = p; p = strtok(NULL, " \t"); }
        if (nt < 2) continue;
        if (!strcmp(tok[0], "O") && nt >= 3) {
            int rid = atoi(tok[1]);
            int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
            if (cid >= 0) {
                rb_mods_set_orientation(&g->mods, cid, tok[2]);
                for (int pl = 0; pl < 2; pl++)
                    for (int a = 0; a < RB_STAGE_SIZE; a++)
                        if (g->p[pl].stage[a] == cid)
                            g->p[pl].stage_wait[a] = !strcmp(tok[2], "wait");
            }
        } else if (!strcmp(tok[0], "M") && nt >= 4) {
            int rid = atoi(tok[2]);
            int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
            if (cid < 0) continue;
            if (!strcmp(tok[1], "blade") || !strcmp(tok[1], "bladeset")) {
                int is_set = !strcmp(tok[1], "bladeset");
                int sv = atoi(tok[3]);
                int hi = -1;
                for (int k = 0; k < n_blade_imp; k++)
                    if (blade_imp_card[k] == cid) { hi = k; break; }
                if (hi < 0 && n_blade_imp < 256) {
                    hi = n_blade_imp++;
                    blade_imp_card[hi] = cid;
                    blade_imp_total[hi] = 0;
                    blade_imp_set[hi] = 0;
                }
                if (hi >= 0) {
                    if (is_set) blade_imp_set[hi] = sv;
                    else blade_imp_total[hi] = sv;
                }
            }
            else if (!strcmp(tok[1], "score") || !strcmp(tok[1], "scoreset")) {
                int is_set = !strcmp(tok[1], "scoreset");
                int sv = atoi(tok[3]);
                int hi = -1;
                for (int k = 0; k < n_score_imp; k++)
                    if (score_imp_card[k] == cid) { hi = k; break; }
                if (hi < 0 && n_score_imp < 256) {
                    hi = n_score_imp++;
                    score_imp_card[hi] = cid;
                    score_imp_total[hi] = 0;
                    score_imp_set[hi] = 0;
                }
                if (hi >= 0) {
                    if (is_set) score_imp_set[hi] = sv;
                    else score_imp_total[hi] = sv;
                }
            }
            else if (!strcmp(tok[1], "cost") || !strcmp(tok[1], "costset")) {
                int is_set = !strcmp(tok[1], "costset");
                int sv = atoi(tok[3]);
                int hi = -1;
                for (int k = 0; k < n_cost_imp; k++)
                    if (cost_imp_card[k] == cid) { hi = k; break; }
                if (hi < 0 && n_cost_imp < 256) {
                    hi = n_cost_imp++;
                    cost_imp_card[hi] = cid;
                    cost_imp_total[hi] = 0;
                    cost_imp_set[hi] = 0;
                }
                if (hi >= 0) {
                    if (is_set) cost_imp_set[hi] = sv;
                    else cost_imp_total[hi] = sv;
                }
            }
            else if (!strcmp(tok[1], "btype")) rb_mods_set_blade_type(&g->mods, cid, atoi(tok[3]));
            else if (!strcmp(tok[1], "heart") && nt >= 5) {
                int color = atoi(tok[3]);
                if (color >= 0 && color < 8) {
                    int hi = -1;
                    for (int k = 0; k < n_heart_imp; k++)
                        if (heart_imp_card[k] == cid) { hi = k; break; }
                    if (hi < 0 && n_heart_imp < 256) {
                        hi = n_heart_imp++;
                        heart_imp_card[hi] = cid;
                        for (int c = 0; c < 8; c++) heart_imp_val[hi][c] = 0;
                    }
                    if (hi >= 0) heart_imp_val[hi][color] = atoi(tok[4]);
                }
            }
            else if (!strcmp(tok[1], "need") && nt >= 5) rb_mods_add_need_heart(&g->mods, cid, atoi(tok[3]), atoi(tok[4]));
        } else if (!strcmp(tok[0], "DA") && nt >= 3) {
            /* Delayed cannot-active counters (mods.delayed_cannot_active). */
            int rid = atoi(tok[1]);
            int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
            if (cid >= 0) rb_mods_add_delayed_cannot_active(&g->mods, cid, (uint8_t)atoi(tok[2]));
        } else if (!strcmp(tok[0], "TM") && nt >= 3) {
            /* Turn movement ledger (temporal_condition/has_moved). */
            g->position_change_occurred_this_turn = atoi(tok[1]) ? 1 : 0;
            int rids[64];
            int nr = parse_int_csv(tok[2], rids, 64);
            for (int i = 0; i < nr; i++) {
                int cid = (rids[i] >= 0 && rids[i] < TR2_MAX_RUST_ID) ? c_of_rust[rids[i]] : -1;
                if (cid >= 0 && cid < RB_MAX_CARD_IDS) rb_moved_this_turn_set(g, cid);
            }
        } else if (!strcmp(tok[0], "PE") && nt >= 2) {
            /* Hidden stage position-change events (fixture-pushed in Rust).
               Rows are rust_id:old_position:new_position; C stores the C card
               id and both positions for movement:"position_change" conditions
               with area_direction:"from". */
            g->n_position_change_events = 0;
            int cap = (int)(sizeof(g->position_change_events) /
                            sizeof(g->position_change_events[0]));
            char pbuf[TR2_LINE];
            snprintf(pbuf, sizeof pbuf, "%s", tok[1]);
            char *row = pbuf;
            while (row && *row && strcmp(row, "-") &&
                   g->n_position_change_events < cap) {
                char *comma = strchr(row, ',');
                if (comma) *comma = 0;
                int rid = -1, oldp = 0, newp = 0;
                if (sscanf(row, "%d:%d:%d", &rid, &oldp, &newp) == 3) {
                    int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID)
                                  ? c_of_rust[rid] : -1;
                    if (cid >= 0) {
                        RbPositionChangeEvent *ev =
                            &g->position_change_events[g->n_position_change_events++];
                        ev->card_id = cid;
                        ev->old_position = oldp;
                        ev->position = newp;
                    }
                }
                row = comma ? comma + 1 : NULL;
            }
        } else if (!strcmp(tok[0], "FU") && nt >= 3) {
            /* Hidden live_card_zone.face_up flags (fixture-set before
               check_timing, rule 10.5.1). C stores the seat flags at
               live_face_up[0] and [1]. */
            g->live_face_up[0] = atoi(tok[1]) ? 1 : 0;
            g->live_face_up[1] = atoi(tok[2]) ? 1 : 0;
        } else if (!strcmp(tok[0], "RZ") && nt >= 2) {
            /* Hidden resolution-zone snapshot: rows are rust_id:owner with
               owner 255 = the unknown sentinel (Rust's short owners vector /
               add_card's seat-0 default is exported as its literal value). A
               fixture that pokes `resolution_zone.add_card_for_owner`
               directly used to be invisible to the replay — the zone is not a
               rendered Z line, so emit_action saw no canonical_lines diff and
               never SYNCed — and the check-timing owner-return then drained
               nothing (invalid_resolution_card_returns_to_its_owner).
               Materialize through rb_resolution_add_for_owner so the owner
               stamp and the 0xFF fallback behave exactly as a played game. */
            g->resolution.n = 0;
            rb_i16vec_clear(&g->resolution_owners);
            if (strcmp(tok[1], "-")) {
                char rzbuf[TR2_LINE];
                snprintf(rzbuf, sizeof rzbuf, "%s", tok[1]);
                char *row = rzbuf;
                while (row && *row && g->resolution.n < RB_MAX_ZONE) {
                    char *comma = strchr(row, ',');
                    if (comma) *comma = 0;
                    int rid = -1, owner = 255;
                    char *colon = strchr(row, ':');
                    if (colon) { *colon = 0; owner = atoi(colon + 1); }
                    rid = atoi(row);
                    int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
                    if (cid >= 0) rb_resolution_add_for_owner(g, cid, owner);
                    row = comma ? comma + 1 : NULL;
                }
            }
        } else if (!strcmp(tok[0], "DP") && nt >= 4) {
            /* Hidden Rule-10.4 duplicate-member pending pairs: rows are
               `<member>:<under csv|->` joined by ';' for one area. A fixture
               that stacked through stage_member_for_check_timing was
               invisible (the zone is not a rendered line), so the check-
               timing drain moved nothing and three cards read as lost
               (rule_10_4_keeps_newest_member_and_routes_older_stacks).
               Materialize straight into the per-seat pending table; the next
               check timing drains it exactly as a played stack. */
            int dpl = atoi(tok[1]) - 1;
            int dparea = atoi(tok[2]);
            if (dpl < 0 || dpl > 1 || dparea < 0 || dparea >= RB_STAGE_SIZE) continue;
            RbPlayer *DP = &g->p[dpl];
            char dpbuf[TR2_LINE];
            snprintf(dpbuf, sizeof dpbuf, "%s", tok[3]);
            char *pair = dpbuf;
            while (pair && *pair) {
                int slot = -1;
                for (int k = 0; k < RB_DUP_PAIRS_PER_AREA; k++)
                    if (DP->dup_member_n[dparea][k] <= 0) { slot = k; break; }
                if (slot < 0) break;
                char *semi = strchr(pair, ';');
                if (semi) *semi = 0;
                char *colon = strchr(pair, ':');
                int member = -1;
                char *under_csv = NULL;
                if (colon) { *colon = 0; under_csv = colon + 1; }
                member = atoi(pair);
                if (member >= 0) {
                    int rid = member;
                    int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
                    if (cid >= 0) {
                        DP->dup_member[dparea][slot] = (int16_t)cid;
                        DP->dup_member_n[dparea][slot] = 1;
                        int un = 0;
                        if (under_csv && strcmp(under_csv, "-")) {
                            char ucopy[TR2_LINE];
                            snprintf(ucopy, sizeof ucopy, "%s", under_csv);
                            char *ut = strtok(ucopy, ",");
                            while (ut && un < RB_DUP_UNDER_MAX) {
                                int urid = atoi(ut);
                                int ucid = (urid >= 0 && urid < TR2_MAX_RUST_ID)
                                               ? c_of_rust[urid] : -1;
                                if (ucid >= 0) DP->dup_under[dparea][slot][un++] = (int16_t)ucid;
                                ut = strtok(NULL, ",");
                            }
                        }
                        DP->dup_under_n[dparea][slot] = (int16_t)un;
                    }
                }
                pair = semi ? semi + 1 : NULL;
            }
        } else if (!strcmp(tok[0], "BT") && nt >= 6) {
            /* Hidden fixture-pushed baton touch facts + recently_moved_from_zone.
               Rust ids are mapped through c_of_rust; "-" / -1 mean None. The
               6th field (nt >= 7) is the FULL baton_touch_arriving_card_ids
               list — the card_count baton filter counts stage members against
               the LIST, not the singular last-arrival id (leaf_prices /
               two_hasunosora: two-baton fixtures clear the singular Option
               while the list persists). */
            int rep_rid = atoi(tok[3]), arr_rid = atoi(tok[4]);
            g->baton_touch_count_p1 = atoi(tok[1]);
            g->baton_touch_count_p2 = atoi(tok[2]);
            if (rep_rid >= 0 && rep_rid < TR2_MAX_RUST_ID)
                g->baton_touch_replaced_member_id = c_of_rust[rep_rid];
            if (arr_rid >= 0 && arr_rid < TR2_MAX_RUST_ID)
                g->baton_touch_arriving_card_id = c_of_rust[arr_rid];
            g->n_baton_touch_arriving_card_ids = 0;
            if (nt >= 7 && strcmp(tok[6], "-")) {
                char btbuf[TR2_LINE];
                snprintf(btbuf, sizeof btbuf, "%s", tok[6]);
                char *bt = strtok(btbuf, ",");
                while (bt && g->n_baton_touch_arriving_card_ids < 16) {
                    int rid = atoi(bt);
                    int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
                    if (cid >= 0 && cid < RB_MAX_CARD_IDS)
                        g->baton_touch_arriving_card_ids[g->n_baton_touch_arriving_card_ids++] = cid;
                    bt = strtok(NULL, ",");
                }
            }
            /* "-" (None) leaves C's live label alone: C's own movement
               tracking may carry an engine-written value that Rust's
               fixture-side field does not mirror. */
            if (strcmp(tok[5], "-"))
                snprintf(g->recently_moved_from_zone, sizeof g->recently_moved_from_zone,
                         "%s", tok[5]);
        } else if (!strcmp(tok[0], "DT") && nt >= 3) {
            /* Hidden per-seat deployed_this_turn (Rule 9.6.2.1.2.1): Rust
               fixtures call track_deployment directly, so the lock is not
               derivable from visible state. Replace both bitsets
               authoritatively; ids are rust_ids mapped via c_of_rust. */
            for (int pl = 0; pl < 2; pl++) {
                rb_deployed_clear_player(g, pl);
                char dbuf[TR2_LINE];
                snprintf(dbuf, sizeof dbuf, "%s", tok[pl + 1]);
                char *dt = dbuf;
                while (dt && *dt && strcmp(dt, "-")) {
                    char *comma = strchr(dt, ',');
                    if (comma) *comma = 0;
                    int rid = atoi(dt);
                    int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID)
                                  ? c_of_rust[rid] : -1;
                    if (cid >= 0) rb_deployed_mark(g, pl, cid);
                    dt = comma ? comma + 1 : NULL;
                }
            }
        } else if (!strcmp(tok[0], "CL") && nt >= 3) {
            import_cl_line(g, tok[1], tok[2]);
        } else if (!strcmp(tok[0], "RV") && nt >= 2) {
            /* Per-reveal metadata aligned with the preceding REV line:
               owner_plus1:kind:source. Two-field records remain readable for
               older traces; absent source imports as None. */
            int n = g->revealed.n;
            int saved[RB_MAX_REVEALED_CARDS];
            for (int i = 0; i < n && i < RB_MAX_REVEALED_CARDS; i++)
                saved[i] = g->revealed.v[i].card;
            int owners[RB_MAX_REVEALED_CARDS], kinds[RB_MAX_REVEALED_CARDS];
            int sources[RB_MAX_REVEALED_CARDS];
            for (int i = 0; i < n; i++) {
                owners[i] = 0; kinds[i] = 0; sources[i] = -1;
            }
            char vbuf[TR2_LINE];
            snprintf(vbuf, sizeof vbuf, "%s", tok[1]);
            char *ent = vbuf;
            int idx = 0;
            while (ent && *ent && idx < n) {
                char *comma = strchr(ent, ',');
                if (comma) *comma = 0;
                int op1 = 0, kind = 0, source_rid = -1;
                if (sscanf(ent, "%d:%d:%d", &op1, &kind, &source_rid) >= 2) {
                    owners[idx] = op1 > 0 ? op1 - 1 : -1;
                    kinds[idx] = kind;
                    sources[idx] = tr_rid_to_cid(source_rid);
                }
                idx++;
                ent = comma ? comma + 1 : NULL;
            }
            rb_clear_revealed_cards(g);
            for (int i = 0; i < n; i++)
                rb_revealed_push_source(g, saved[i], kinds[i], owners[i],
                                        sources[i]);
        } else if (!strcmp(tok[0], "YC") && nt >= 2) {
            g->yell_occurred = atoi(tok[1]) ? 1 : 0;
        } else if (!strcmp(tok[0], "SU") && nt >= 4) {
            g->live_surplus_ready_this_turn = atoi(tok[1]) ? 1 : 0;
            g->self_live_surplus_count = atoi(tok[2]);
            g->opponent_live_surplus_count = atoi(tok[3]);
        } else if (!strcmp(tok[0], "RM") && nt >= 2) {
            int rids[64];
            int nr = parse_int_csv(tok[1], rids, 64);
            int cids[64];
            int nc = 0;
            for (int i = 0; i < nr; i++) {
                int cid = (rids[i] >= 0 && rids[i] < TR2_MAX_RUST_ID)
                              ? c_of_rust[rids[i]] : -1;
                if (cid >= 0) cids[nc++] = cid;
            }
            rb_gsc_set_recently_moved_cards(g, cids, nc);
        } else if (!strcmp(tok[0], "DR") && nt >= 3) {
            int dr0 = atoi(tok[1]) ? 1 : 0;
            int dr1 = atoi(tok[2]) ? 1 : 0;
            if (dr0 && !g->p[0].deck_refreshed_this_turn) rb_deck_refresh_mark_pending(g, 0);
            if (dr1 && !g->p[1].deck_refreshed_this_turn) rb_deck_refresh_mark_pending(g, 1);
            g->p[0].deck_refreshed_this_turn = dr0;
            g->p[1].deck_refreshed_this_turn = dr1;
        } else if (!strcmp(tok[0], "RS") && nt >= 2) {
            /* Recently-changed window rows: cid:fromc:toc:cause_pid:cause_card.
               Import into the window lists, the from/to bitsets, and a
               turn_state_changes row carrying the cause card for the C
               cause-scoped condition fallback. */
            char rbuf[TR2_LINE];
            snprintf(rbuf, sizeof rbuf, "%s", tok[1]);
            char *row = rbuf;
            while (row && *row) {
                char *comma = strchr(row, ',');
                if (comma) *comma = 0;
                char *f1 = strchr(row, ':');
                char *f2 = f1 ? strchr(f1 + 1, ':') : NULL;
                char *f3 = f2 ? strchr(f2 + 1, ':') : NULL;
                char *f4 = f3 ? strchr(f3 + 1, ':') : NULL;
                if (f1 && f2 && f3 && f4) {
                    int trid = atoi(row);
                    int fromc = f1[1] ? f1[1] : 'o';
                    int toc = f2[1] ? f2[1] : 'o';
                    int cc_rid = atoi(f4 + 1);
                    int cid = (trid >= 0 && trid < TR2_MAX_RUST_ID) ? c_of_rust[trid] : -1;
                    int cause_cid = (cc_rid >= 0 && cc_rid < TR2_MAX_RUST_ID) ? c_of_rust[cc_rid] : -1;
                    /* Rust stores cause player id directly in the window
                       ("p1"/"p2"); a standalone activating_card has no C zone
                       so its owner cannot be recovered from cause_cid. */
                    int cause_pl = (f3[2] == '1') ? 0 : (f3[2] == '2') ? 1 : -1;
                    *f1 = *f2 = *f3 = *f4 = 0;
                    if (cid >= 0) {
                        rb_state_change_push(g, cid, (signed char)fromc, (signed char)toc,
                                             (signed char)cause_pl, cause_cid);
                        rb_state_change_set(g, cid, fromc == 'w' ? 1 : 0, toc == 'w' ? 1 : 0);
                        if (g->n_turn_state_changes < 64) {
                            int ti = g->n_turn_state_changes++;
                            g->turn_state_changes[ti][0] = cause_cid;
                            g->turn_state_changes[ti][1] = cid;
                            g->turn_state_changes[ti][2] = fromc;
                            g->turn_state_changes[ti][3] = toc;
                        }
                    }
                }
                row = comma ? comma + 1 : NULL;
            }
        } else if (!strcmp(tok[0], "TS") && nt >= 2) {
            /* Turn-scoped attributed state-change rows (Rust `turn_state_changes`):
               src:target:fromc:toc, rust ids mapped through c_of_rust. */
            g->n_turn_state_changes = 0;
            char tbuf[TR2_LINE];
            snprintf(tbuf, sizeof tbuf, "%s", tok[1]);
            char *row = tbuf;
            while (row && *row && g->n_turn_state_changes < 64) {
                char *comma = strchr(row, ',');
                if (comma) *comma = 0;
                int srid = -1, trid = -1; char fromc = 'o', toc = 'o';
                if (sscanf(row, "%d:%d:%c:%c", &srid, &trid, &fromc, &toc) == 4) {
                    int scid = (srid >= 0 && srid < TR2_MAX_RUST_ID) ? c_of_rust[srid] : -1;
                    int tcid = (trid >= 0 && trid < TR2_MAX_RUST_ID) ? c_of_rust[trid] : -1;
                    int r = g->n_turn_state_changes++;
                    g->turn_state_changes[r][0] = scid;
                    g->turn_state_changes[r][1] = tcid;
                    g->turn_state_changes[r][2] = fromc;
                    g->turn_state_changes[r][3] = toc;
                }
                row = comma ? comma + 1 : NULL;
            }
        } else if ((!strcmp(tok[0], "AH") || !strcmp(tok[0], "AP") ||
                    !strcmp(tok[0], "PC")) && nt >= 2) {
            /* Hidden turn-scoped per-card histories (Rust's
               cards_activated_this_turn / cards_appeared_this_turn /
               cards_paid_cost_this_turn), keyed by rust_id. Fixtures push
               these directly before SYNC; without them C's conditions see
               empty histories. */
            int rids[256], nr = parse_int_csv(tok[1], rids, 256);
            for (int i = 0; i < nr; i++) {
                int cid = (rids[i] >= 0 && rids[i] < TR2_MAX_RUST_ID)
                              ? c_of_rust[rids[i]] : -1;
                if (cid < 0 || cid >= RB_MAX_CARD_IDS) continue;
                if (!strcmp(tok[0], "AH"))
                    rb_i16vec_push(&g->cards_activated_this_turn, cid);
                else if (!strcmp(tok[0], "AP") && g->n_cards_appeared_this_turn < 64)
                    g->cards_appeared_this_turn[g->n_cards_appeared_this_turn++] = cid;
                else if (!strcmp(tok[0], "PC"))
                    rb_i16vec_push(&g->cards_paid_cost_this_turn, cid);
            }
        } else if (!strcmp(tok[0], "RA") && nt >= 2) {
            /* Hidden recently-appeared batch (fixtures push here directly).
               Map rust ids through c_of_rust into g->recently_appeared. */
            int rids[256], nr = parse_int_csv(tok[1], rids, 256);
            rb_i16vec_clear(&g->recently_appeared);
            for (int i = 0; i < nr; i++) {
                int cid = (rids[i] >= 0 && rids[i] < TR2_MAX_RUST_ID)
                              ? c_of_rust[rids[i]] : -1;
                if (cid >= 0) rb_i16vec_push(&g->recently_appeared, cid);
            }
        } else if (!strcmp(tok[0], "LS") && nt >= 6) {
            /* Hidden live-success result flags: opp p1won p1noex p2won p2noex */
            g->opponent_live_success_this_turn = atoi(tok[1]);
            g->live_success[0] = atoi(tok[2]);
            g->p1_live_success_no_excess = atoi(tok[3]);
            g->live_success[1] = atoi(tok[4]);
            g->p2_live_success_no_excess = atoi(tok[5]);
        } else if (!strcmp(tok[0], "AS") && nt >= 2) {
            /* Hidden appearance provenance: rid:source,... in Rust's push
               order (first entry per card wins). Imported into
               card_appearance_source without touching the AP list. */
            char sbody[4096];
            snprintf(sbody, sizeof sbody, "%s", tok[1]);
            char *row = sbody;
            while (row && *row) {
                char *comma = strchr(row, ',');
                if (comma) *comma = 0;
                char *colon = strchr(row, ':');
                if (colon) {
                    *colon = 0;
                    int rid = atoi(row);
                    int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
                    RbCoreZone zid = rb_core_zone_from_source_str(colon + 1);
                    int z = rb_zone_id_to_movement_zone(zid);
                    if (cid >= 0 && cid < RB_MAX_CARD_IDS && z >= 0) {
                        rb_i16vec_push(&g->card_appearance_source_card, cid);
                        rb_i16vec_push(&g->card_appearance_source_zone, z);
                    }
                }
                row = comma ? comma + 1 : NULL;
            }
        } else if (!strcmp(tok[0], "RC") && nt >= 2) {
            import_rc_line(g, tok[1]);
        } else if (!strcmp(tok[0], "HM") && nt >= 2) {
            import_hm_line(g, tok[1]);
        } else if (!strcmp(tok[0], "HO") && nt >= 2) {
            import_ho_line(g, tok[1]);
        } else if (!strcmp(tok[0], "HC") && nt >= 2) {
            import_hc_line(g, tok[1]);
        } else if (!strcmp(tok[0], "WI") && nt >= 3) {
            /* Wait-immunity members: tok[1] = T (triggered) | C (constant),
               tok[2] = rid:seat,... or "-". */
            wi_from_block = 1;
            int is_const = !strcmp(tok[1], "C");
            if (strcmp(tok[2], "-")) {
                char wbuf[4096];
                snprintf(wbuf, sizeof wbuf, "%s", tok[2]);
                char *q = strtok(wbuf, ",");
                while (q && n_wi_imp < 128) {
                    int rid = -1, seat = -1;
                    if (sscanf(q, "%d:%d", &rid, &seat) == 2) {
                        int cid = tr_rid_to_cid(rid);
                        if (cid >= 0 && seat >= 0 && seat <= 1) {
                            wi_imp_ids[n_wi_imp] = cid;
                            wi_imp_owner[n_wi_imp] = seat | (is_const ? 0x100 : 0);
                            n_wi_imp++;
                        }
                    }
                    q = strtok(NULL, ",");
                }
            }
        } else if (!strcmp(tok[0], "AI") && nt >= 2) {
            import_ai_line(g, tok[1], !ai_seen);
            ai_seen = 1;
        } else if (!strcmp(tok[0], "SN") && nt >= 2) {
            import_sn_line(g, tok[1], preserve_live_history);
        } else if (!strcmp(tok[0], "TE") && nt >= 2) {
            import_te_line(g, tok[1], st);
            te_seen = 1;
        } else if (!strcmp(tok[0], "ME") && nt >= 3) {
            /* Turn-wide typed movement log + batch_start (Rust turn_movements). */
            int bstart = atoi(tok[1]);
            rb_bmv_clear(&g->turn_movements);
            g->n_batch_movements = 0;
            rb_bmv_clear(&g->turn_area_movements);
            g->last_energy_placed_by_effect = 0;
            g->last_energy_placed_by_player = -1;
            char mbuf[TR2_LINE];
            snprintf(mbuf, sizeof mbuf, "%s", tok[2]);
            char *row = mbuf;
            int idx = 0;
            while (row && *row) {
                char *comma = strchr(row, ',');
                if (comma) *comma = 0;
                char *p1 = strchr(row, ':');
                char *p2 = p1 ? strchr(p1 + 1, ':') : NULL;
                char *p3 = p2 ? strchr(p2 + 1, ':') : NULL;
                char *p4 = p3 ? strchr(p3 + 1, ':') : NULL;
                char *p5 = p4 ? strchr(p4 + 1, ':') : NULL;
                if (p1 && p2 && p3 && p4 && p5) {
                    *p1 = *p2 = *p3 = *p4 = *p5 = 0;
                    int rid = atoi(row);
                    /* -1 is Rust's anonymous energy pseudo-card id, not a
                       missing card: push_movement_event(-1, "energy_deck",
                       "energy_zone", ...) is real typed evidence that arms
                       energy_placed watchers. Keep it as -1 instead of
                       dropping the whole movement event. */
                    int cid = rid < 0 ? -1 : (rid < TR2_MAX_RUST_ID ? c_of_rust[rid] : -2);
                    int fz = (int)rb_core_zone_from_source_str(p1 + 1);
                    int tz = (int)rb_core_zone_from_source_str(p2 + 1);
                    int crid = atoi(p3 + 1);
                    int ccid = (crid >= 0 && crid < TR2_MAX_RUST_ID) ? c_of_rust[crid] : -1;
                    int cpl = atoi(p4 + 1);
                    int eff = atoi(p5 + 1);
                    if (rid == -1 || (cid >= 0 && cid < RB_MAX_CARD_IDS)) {
                        RbBatchMovement ev;
                        memset(&ev, 0, sizeof ev);
                        ev.moved_card_id = cid;
                        ev.source_zone = fz;
                        ev.dest_zone = tz;
                        ev.cause_player_id = cpl;
                        ev.cause_card_id = ccid;
                        ev.effect_only = eff;
                        rb_bmv_push(&g->turn_movements, &ev);
                        /* tracking.rs:352-362 — a card that leaves the stage
                           (non-stage destination) resets its spent ターンN回
                           uses this turn. The import writes the lists directly
                           instead of going through rb_record_card_movement, so
                           the ledger rule is applied here too. */
                        if (fz == RB_CORE_ZONE_STAGE && tz != RB_CORE_ZONE_STAGE) {
                            rb_use_ledger_forget_card(&g->queue, cid);
                            if (n_cleared_use < 8) cleared_use_ids[n_cleared_use++] = cid;
                        }
                        if (fz == RB_CORE_ZONE_STAGE && tz == RB_CORE_ZONE_STAGE) {
                            rb_bmv_push(&g->turn_area_movements, &ev);
                            g->position_change_occurred_this_turn = 1;
                        }
                        if (idx >= bstart) {
                            if (g->n_batch_movements < (int)(sizeof(g->batch_movements) / sizeof(g->batch_movements[0])))
                                g->batch_movements[g->n_batch_movements++] = ev;
                            if ((tz == RB_CORE_ZONE_ENERGY || tz == RB_CORE_ZONE_UNDER_MEMBER) && eff) {
                                g->last_energy_placed_by_effect = 1;
                                g->last_energy_placed_by_player = cpl;
                            }
                            if (fz == RB_CORE_ZONE_STAGE && tz == RB_CORE_ZONE_STAGE && eff) {
                                rb_fire_opponent_cause_watchers_for_move(g, cid, cpl);
                            }
                        }
                    }
                }
                idx++;
                row = comma ? comma + 1 : NULL;
            }
        } else if (!strcmp(tok[0], "SH") && nt >= 3) {
            int pl = atoi(tok[1]) - 1;
            if (pl == 0 || pl == 1) {
                int hv[8] = {0};
                int nh = parse_int_csv(tok[2], hv, 8);
                for (int c = 0; c < 8; c++) g->stage_hearts[pl][c] = (c < nh) ? hv[c] : 0;
                g->stage_hearts_valid[pl] = 1;
            }
        } else if (!strcmp(tok[0], "CR") && nt >= 3) {
            /* Per-seat yell-revealed card counts (Rust
               player{1,2}_cheer_revealed_cards.len()). Authoritative on SYNC:
               hidden like BT, needed by the two-sided location differential. */
            g->n_player1_cheer_revealed_cards = atoi(tok[1]);
            g->n_player2_cheer_revealed_cards = atoi(tok[2]);
        } else if (!strcmp(tok[0], "GA") && nt >= 2) {
            snprintf(ga_line, sizeof ga_line, "%s", lines[i] + 3);
            ga_seen = 1;
        }
    }
    for (int k = 0; k < n_heart_imp; k++) {
        int cid = heart_imp_card[k];
        int wild = heart_imp_val[k][0];
        if (wild) rb_mods_add_heart(&g->mods, cid, 0, wild);
        for (int c = 1; c < 8; c++) {
            int spec = heart_imp_val[k][c] - wild;
            if (spec) rb_mods_add_heart(&g->mods, cid, c, spec);
        }
    }
    for (int k = 0; k < n_blade_imp; k++) {
        int cid = blade_imp_card[k];
        /* add = total - set, set = bladeset. The set override ALSO enters the
           constant_blade_set ledger: the recorded live state carried it with
           Rust's own constant bookkeeping (constant_blade_set_bonuses), which
           the wire cannot express, so the next rb_recalc_constants withdraws
           it when its かぎり condition lapses (hs_pr044 revoke). An
           executor-derived (non-constant) set override imported here would be
           withdrawn one recalc early; the corpus's blade-set shapes are 常時
           constants, so the ledger matches the dominant provenance. */
        int add = blade_imp_total[k] - blade_imp_set[k];
        if (add) rb_mods_add_blade(&g->mods, cid, add);
        if (blade_imp_set[k]) {
            rb_mods_set_blade(&g->mods, cid, blade_imp_set[k]);
            rb_si16_add(&g->mods.constant_blade_set, cid, blade_imp_set[k], 0);
        }
    }
    for (int k = 0; k < n_score_imp; k++) {
        int cid = score_imp_card[k];
        int add = score_imp_total[k] - score_imp_set[k];
        if (add) rb_mods_add_score(&g->mods, cid, add);
        if (score_imp_set[k]) rb_mods_set_score(&g->mods, cid, score_imp_set[k]);
    }
    for (int k = 0; k < n_cost_imp; k++) {
        int cid = cost_imp_card[k];
        int add = cost_imp_total[k] - cost_imp_set[k];
        if (add) rb_mods_add_cost(&g->mods, cid, add);
        if (cost_imp_set[k]) rb_mods_set_cost(&g->mods, cid, cost_imp_set[k]);
    }
    if (!te_seen && n_temp_save > 0 && preserve_live_history) {
        /* Legacy traces without a TE line: keep C's saved ledger. With TE the
         * block is authoritative (import_te_line rebuilt the count from 0), so
         * resurrecting the saved count would retain effects Rust already
         * reverted. */
        g->n_temp_effects = n_temp_save;
    }
    if (n_use_save > 0) {
        g->queue.use_turn = use_turn_save;
        g->queue.n_uses = 0;
        for (int i = 0; i < n_use_save; i++) {
            int cid = (use_rid[i] >= 0 && use_rid[i] < TR2_MAX_RUST_ID)
                          ? c_of_rust[use_rid[i]] : -1;
            if (cid < 0 || cid >= RB_MAX_CARD_IDS) continue;
            rb_queue_use_push(&g->queue,
                              (cid << 16) | (use_abidx[i] & 0xFFFF),
                              use_cnt[i]);
        }
    }
    /* The saved ledger snapshot predates the imported ME movements, so a card
       that LEFT the stage in this block still shows its spent uses. Rust's
       push_movement_event resets them at the move (tracking.rs:352-362); apply
       the same reset to the restored snapshot. */
    for (int k = 0; k < n_cleared_use; k++)
        rb_use_ledger_forget_card(&g->queue, cleared_use_ids[k]);
    /* Restore wait immunity AFTER the canonical block has been imported, so
     * the staged-member check sees the block's actual stage layout. A trace-v3
     * block carries the authoritative WI lines; the saved C copy is only the
     * fallback for older traces without them. */
    if (wi_from_block) {
        rb_rules_wait_immune_restore(g, wi_imp_ids, wi_imp_owner, n_wi_imp);
    } else if (n_wi > 0) {
        for (int i = 0; i < n_wi; i++) {
            int rid = wi_ids[i];
            wi_ids[i] = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        }
        rb_rules_wait_immune_restore(g, wi_ids, wi_owner, n_wi);
    }
    /* Hidden constant-ownership ledgers (`CL` lines) were imported above.
     * No heuristic seeding from committed M totals: that cannot distinguish
     * constant-owned modifiers from live_end/one-shot grants. */
    /* GA is authoritative on SYNC too (including delta SYNC), so a revoked
       gained 常時 is dropped before the next recompute. */
    if (ga_seen) import_ga_line(g, ga_line);
    else import_ga_line(g, "-");
}

/* Full per-state reset + canonical import. Rust fixture pokes emit SYNC but
 * never rebuild GameState, so hidden C history that Rust keeps (snapshots,
 * temp effects, invalidations, wait immunity, turn-limited uses) is saved and
 * restored across the reset. */
static void load_block(TestGame *tg, char **lines, int n, Tr2Stats *st,
                       int preserve_live_history) {
    ImportSaved sv;
    memset(&sv, 0, sizeof sv);
    sv.preserve_live_history = preserve_live_history;
    GameState *g = &tg->state;
    RbAbilityInvalidation *inv_save_ptr = g->ability_invalidations;
    int n_inv_save = g->n_ability_invalidations;
    int cap_inv_save = g->cap_ability_invalidations;
    sv.n_wi = rb_rules_wait_immune_save(g, sv.wi_ids, sv.wi_owner, 64);
    /* The card-copy pool is monotonic across load_block(): translate to rust_id
     * before the reset and back to the new C id afterwards. */
    for (int i = 0; i < sv.n_wi; i++) {
        int cid = sv.wi_ids[i];
        sv.wi_ids[i] = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
    }
    RbLiveSnapshot *snap_save = g->snapshots;
    int n_snap_save = g->n_snapshots, cap_snap_save = g->cap_snapshots;
    int stage_hearts_save[2][8], stage_hearts_valid_save[2];
    int live_success_save[2], live_score_save[2], live_pre_valid_save[2];
    RbSparseI16 live_pre_score_save[2] = {{0}, {0}};
    int live_surplus_ready_save, live_victory_stage_save, live_victory_pending_save;
    int live_batch_mode_save, p1_live_won_save, p2_live_won_save;
    int p1_no_excess_save, p2_no_excess_save;
    int ls_triggered_save, ls_p1_fired_save, ls_p2_fired_save;
    int ls_p1_extra_save, ls_p2_extra_save;
    RbPerfNeedHeartMod *perf_nhm_ptr_save = g->perf_need_heart_union.e;
    int perf_nhm_n_save = g->perf_need_heart_union.n;
    int perf_nhm_cap_save = g->perf_need_heart_union.cap;
    RbTempEffect *temp_save_ptr = g->temp_effects;
    /* Rust's fixture SYNC never rebuilds GameState, so a runtime-gained
       ability (gained_card_abilities) survives it. test_game_new() would wipe
       the owned gained store, so detach it across the reset and reattach it
       after (load_block's card-copy pool is monotonic, ids stay valid). */
    RbGainedSlot *gained_save = g->gained_slots;
    int n_gained_save = g->n_gained_slots;
    int cap_gained_save = g->cap_gained_slots;
    Ability **retired_gained_save = g->retired_gained_abilities;
    int n_retired_gained_save = g->n_retired_gained_abilities;
    int cap_retired_gained_save = g->cap_retired_gained_abilities;
    /* Deferred opponent-live-start heart mods queued by a 登場 ability that
       THIS import itself replayed (AS appearance lines run the debut inside
       load_block): Rust's GameState keeps pending_live_start_heart_mods
       across fixture SYNCs (SYNC never rebuilds GameState), so the C must
       too, or the queued mod dies before the opponent's live start ever
       applies it (riko_bp5_live_card_set_after_debut_is_the_one_modified:
       expected M need 8226 0 1 never emitted). */
    RbPendingLiveStartHeartMod pm_save[RB_PENDING_LIVE_START_HEART_MOD_CAP];
    int n_pm_save = g->n_pending_opp_live_start_heart_mods;
    /* cannot_activate_by_effect state has no carrier in the trace block: Rust's
       fixture SYNC never rebuilds GameState, and phases.rs:738 clears the set
       only at the turn rollover (C: src/turn/phase.c). A block reset therefore
       drops the restriction, so a later change_state no longer sees it and
       activates a waiting member that Rust keeps waiting (measured:
       nico_blocks_kotori_activation). Save the per-player flags and the
       delayed cannot_active_cards list with the other hidden ledgers. */
    int pca_save[2] = { g->player_cannot_activate[0], g->player_cannot_activate[1] };
    /* debut_count_this_turn / position_change_occurred_this_turn are per-turn
       counters on Rust's Player/GameState that a fixture SYNC never rebuilds
       (the trace block carries no line for them), so test_game_new() below
       would zero them where Rust keeps them. Measured: miyashita_ai_q160_
       displaced_debuts_still_count — the fixture removes a debuted member from
       the stage, the SYNC reset the counter to 0, and the third debut's
       「このターン、自分が3人以上登場している場合」 read 1 instead of 3. */
    int debut_count_save[2] = { g->debut_count_this_turn[0], g->debut_count_this_turn[1] };
    int pos_change_save = g->position_change_occurred_this_turn;
    int cac_n_save = g->cannot_active_cards.n;
    if (cac_n_save > 64) cac_n_save = 64;
    int cac_save[64];
    for (int i = 0; i < cac_n_save; i++) cac_save[i] = g->cannot_active_cards.v[i];
    memcpy(pm_save, g->pending_opp_live_start_heart_mods, sizeof pm_save);
    sv.n_temp_save = preserve_live_history ? g->n_temp_effects : 0;
    int cap_temp_save = g->cap_temp_effects;
    sv.use_turn_save = g->queue.use_turn;
    if (preserve_live_history && g->queue.n_uses > 0) {
        sv.use_rid = (int *)malloc((size_t)g->queue.n_uses * sizeof(int));
        sv.use_abidx = (int *)malloc((size_t)g->queue.n_uses * sizeof(int));
        sv.use_cnt = (int *)malloc((size_t)g->queue.n_uses * sizeof(int));
        if (sv.use_rid && sv.use_abidx && sv.use_cnt) {
            for (int i = 0; i < g->queue.n_uses; i++) {
                int cid = g->queue.use_keys[i] >> 16;
                int abidx = g->queue.use_keys[i] & 0xFFFF;
                if (cid < 0 || cid >= RB_MAX_CARD_IDS) continue;
                int rid = rust_of_c[cid];
                if (rid < 0 || rid >= TR2_MAX_RUST_ID) continue;
                sv.use_rid[sv.n_use_save] = rid;
                sv.use_abidx[sv.n_use_save] = abidx;
                sv.use_cnt[sv.n_use_save] = g->queue.use_counts[i];
                sv.n_use_save++;
            }
        }
    }
    if (preserve_live_history) {
        memcpy(stage_hearts_save, g->stage_hearts, sizeof stage_hearts_save);
        memcpy(stage_hearts_valid_save, g->stage_hearts_valid, sizeof stage_hearts_valid_save);
        memcpy(live_success_save, g->live_success, sizeof live_success_save);
        memcpy(live_score_save, g->live_score, sizeof live_score_save);
        memcpy(live_pre_valid_save, g->live_pre_valid, sizeof live_pre_valid_save);
        rb_si16_copy(&live_pre_score_save[0], &g->live_pre_score[0]);
        rb_si16_copy(&live_pre_score_save[1], &g->live_pre_score[1]);
        live_surplus_ready_save = g->live_surplus_ready_this_turn;
        live_victory_stage_save = g->live_victory_stage;
        live_victory_pending_save = g->live_victory_pending;
        live_batch_mode_save = g->live_batch_mode;
        p1_live_won_save = g->p1_live_won;
        p2_live_won_save = g->p2_live_won;
        p1_no_excess_save = g->p1_live_success_no_excess;
        p2_no_excess_save = g->p2_live_success_no_excess;
        ls_triggered_save = g->live_success_triggered_this_turn;
        ls_p1_fired_save = g->live_success_p1_fired;
        ls_p2_fired_save = g->live_success_p2_fired;
        ls_p1_extra_save = g->live_success_p1_extra;
        ls_p2_extra_save = g->live_success_p2_extra;
    }
    int n_snap_before = g->n_snapshots;
    /* Rust GameState keeps the turn-scoped baton-touch arrival ledger and the
       yell reveal snapshots across fixture SYNCs (SYNC never rebuilds
       GameState). test_game_new() below would wipe them, so save/restore the
       same way as the other hidden ledgers. */
    int sv_bt_card[16], sv_bt_repl[16][4], sv_bt_repl_n[16], sv_n_bt_arr;
    RbRevealSnapVec sv_init_rev = {0}, sv_reyell = {0};
    int sv_reyell_replace;
    if (preserve_live_history) {
        sv_n_bt_arr = g->n_baton_touch_arrivals;
        memcpy(sv_bt_card, g->baton_touch_arrival_card, sizeof sv_bt_card);
        memcpy(sv_bt_repl, g->baton_touch_arrival_replaced, sizeof sv_bt_repl);
        memcpy(sv_bt_repl_n, g->baton_touch_arrival_replaced_n, sizeof sv_bt_repl_n);
        rb_reveal_snap_copy(&sv_init_rev, &g->initial_yell_reveals);
        rb_reveal_snap_copy(&sv_reyell, &g->re_yell_reveals);
        sv_reyell_replace = g->re_yell_replace;
    } else {
        memset(&sv_n_bt_arr, 0, sizeof sv_n_bt_arr);
        sv_reyell_replace = 0;
    }
    /* Hidden mod state the M lines cannot reconstruct: heart_override (a
       set-type effect), heart_copy, heart_multiplier(+amt) and the recolour
       list. Rust's fixture SYNC never rebuilds GameState, so these survive it;
       test_game_new() would wipe them. Measured on
       live_each_time_victory_road_late_test::no_live_success_no_trigger: the
       live_start SelectHeartColor override on PL!-bp3-012-N was dropped at the
       fixture SYNC that pokes stage_hearts, so C's SH ledger lost heart01:1.
       Detach the pointers so rb_mods_free() does not release them. */
    RbSparseI16 sv_heart_copy = g->mods.heart_copy;
    RbSparseI16 sv_heart_mult = g->mods.heart_multiplier;
    RbSparseI16 sv_heart_mult_amt = g->mods.heart_multiplier_amt;
    RbSparseI16 sv_heart_ovr_color = g->mods.heart_color_override;
    RbSparseI16 sv_heart_ovr_count = g->mods.heart_override_count;
    RbHeartRecolour *sv_recolour = g->mods.recolour;
    int sv_n_recolour = g->mods.n_recolour;
    int sv_cap_recolour = g->mods.cap_recolour;
    memset(&g->mods.heart_copy, 0, sizeof g->mods.heart_copy);
    memset(&g->mods.heart_multiplier, 0, sizeof g->mods.heart_multiplier);
    memset(&g->mods.heart_multiplier_amt, 0, sizeof g->mods.heart_multiplier_amt);
    memset(&g->mods.heart_color_override, 0, sizeof g->mods.heart_color_override);
    memset(&g->mods.heart_override_count, 0, sizeof g->mods.heart_override_count);
    g->mods.recolour = NULL;
    g->mods.n_recolour = 0;
    g->mods.cap_recolour = 0;
    rb_mods_free(&g->mods);
    rb_si16_free(&g->live_pre_score[0]);
    rb_si16_free(&g->live_pre_score[1]);
    rb_queue_clear(&g->queue);
    rb_resolver_state_free(&g->inline_resolver);
    rb_selected_cards_free(g);
    if (preserve_live_history) {
        g->gained_slots = NULL;
        g->n_gained_slots = 0;
        g->cap_gained_slots = 0;
        g->retired_gained_abilities = NULL;
        g->n_retired_gained_abilities = 0;
        g->cap_retired_gained_abilities = 0;
    } else {
        rb_gained_store_free(g);
        gained_save = NULL;
        n_gained_save = 0;
        cap_gained_save = 0;
        retired_gained_save = NULL;
        n_retired_gained_save = 0;
        cap_retired_gained_save = 0;
    }
    rb_delayed_gained_free(g);
    rb_i16vec_free(&g->cards_activated_this_turn);
    rb_i16vec_free(&g->cards_paid_cost_this_turn);
    rb_i16vec_free(&g->revealed_cost_cards);
    rb_i16vec_free(&g->performance_resume_yell_cards);
    rb_i16vec_free(&g->resolution_owners);
    rb_reveal_snap_free(&g->initial_yell_reveals);
    rb_reveal_snap_free(&g->re_yell_reveals);
    rb_revealed_free(g);
    if (!preserve_live_history) {
        rb_temp_effects_free(g);
        rb_ability_invalidations_free(g);
        rb_perf_need_heart_union_free(g);
        temp_save_ptr = NULL;
        cap_temp_save = 0;
        cap_inv_save = 0;
        perf_nhm_ptr_save = NULL;
        perf_nhm_n_save = 0;
        perf_nhm_cap_save = 0;
    }
    test_game_new(tg);
    g = &tg->state;
    if (preserve_live_history) {
        g->temp_effects = temp_save_ptr;
        g->n_temp_effects = sv.n_temp_save;
        g->cap_temp_effects = cap_temp_save;
        g->ability_invalidations = inv_save_ptr;
        g->n_ability_invalidations = n_inv_save;
        g->cap_ability_invalidations = cap_inv_save;
        g->perf_need_heart_union.e = perf_nhm_ptr_save;
        g->perf_need_heart_union.n = perf_nhm_n_save;
        g->perf_need_heart_union.cap = perf_nhm_cap_save;
        g->gained_slots = gained_save;
        g->n_gained_slots = n_gained_save;
        g->cap_gained_slots = cap_gained_save;
        g->retired_gained_abilities = retired_gained_save;
        g->n_retired_gained_abilities = n_retired_gained_save;
        g->cap_retired_gained_abilities = cap_retired_gained_save;
        g->snapshots = snap_save;
        g->n_snapshots = n_snap_save;
        g->cap_snapshots = cap_snap_save;
        memcpy(g->stage_hearts, stage_hearts_save, sizeof stage_hearts_save);
        memcpy(g->stage_hearts_valid, stage_hearts_valid_save, sizeof stage_hearts_valid_save);
        memcpy(g->live_success, live_success_save, sizeof live_success_save);
        memcpy(g->live_score, live_score_save, sizeof live_score_save);
        memcpy(g->live_pre_valid, live_pre_valid_save, sizeof live_pre_valid_save);
        rb_si16_copy(&g->live_pre_score[0], &live_pre_score_save[0]);
        rb_si16_copy(&g->live_pre_score[1], &live_pre_score_save[1]);
        rb_si16_free(&live_pre_score_save[0]);
        rb_si16_free(&live_pre_score_save[1]);
        g->live_surplus_ready_this_turn = live_surplus_ready_save;
        g->live_victory_stage = live_victory_stage_save;
        g->live_victory_pending = live_victory_pending_save;
        g->live_batch_mode = live_batch_mode_save;
        g->p1_live_won = p1_live_won_save;
        g->p2_live_won = p2_live_won_save;
        g->p1_live_success_no_excess = p1_no_excess_save;
        g->p2_live_success_no_excess = p2_no_excess_save;
        g->live_success_triggered_this_turn = ls_triggered_save;
        g->live_success_p1_fired = ls_p1_fired_save;
        g->live_success_p2_fired = ls_p2_fired_save;
        g->live_success_p1_extra = ls_p1_extra_save;
        g->live_success_p2_extra = ls_p2_extra_save;
        g->n_baton_touch_arrivals = sv_n_bt_arr;
        memcpy(g->baton_touch_arrival_card, sv_bt_card, sizeof sv_bt_card);
        memcpy(g->baton_touch_arrival_replaced, sv_bt_repl, sizeof sv_bt_repl);
        memcpy(g->baton_touch_arrival_replaced_n, sv_bt_repl_n, sizeof sv_bt_repl_n);
        rb_reveal_snap_copy(&g->initial_yell_reveals, &sv_init_rev);
        rb_reveal_snap_copy(&g->re_yell_reveals, &sv_reyell);
        g->re_yell_replace = sv_reyell_replace;
        g->player_cannot_activate[0] = pca_save[0];
        g->player_cannot_activate[1] = pca_save[1];
        g->debut_count_this_turn[0] = debut_count_save[0];
        g->debut_count_this_turn[1] = debut_count_save[1];
        g->position_change_occurred_this_turn = pos_change_save;
        for (int i = 0; i < cac_n_save; i++) rb_i16vec_push(&g->cannot_active_cards, cac_save[i]);
    } else {
        inv_save_ptr = NULL;
        n_inv_save = 0;
        cap_inv_save = 0;
    }
    /* Re-attach the hidden mod state detached above (fresh, zeroed mods). */
    g->mods.heart_copy = sv_heart_copy;
    g->mods.heart_multiplier = sv_heart_mult;
    g->mods.heart_multiplier_amt = sv_heart_mult_amt;
    g->mods.heart_color_override = sv_heart_ovr_color;
    g->mods.heart_override_count = sv_heart_ovr_count;
    g->mods.recolour = sv_recolour;
    g->mods.n_recolour = sv_n_recolour;
    /* Restore the deferred live-start heart mods queued before (or by) this
       import — see the save note above. */
    memcpy(g->pending_opp_live_start_heart_mods, pm_save, sizeof pm_save);
    g->n_pending_opp_live_start_heart_mods = n_pm_save;
    g->mods.cap_recolour = sv_cap_recolour;
    if (getenv("RB_LIVE_TRACE"))
        fprintf(stderr, "[LOAD_BLOCK] n_snap %d -> %d\n", n_snap_before, g->n_snapshots);
    import_block_lines(tg, lines, n, st, &sv);
    free(sv.use_rid); free(sv.use_abidx); free(sv.use_cnt);
    rb_reveal_snap_free(&sv_init_rev);
    rb_reveal_snap_free(&sv_reyell);
}

/* Delta SYNC: a fixture mutated observable state while C's paused ability
 * context matches Rust's open prompt. Re-import only the canonical-owned
 * fields so the pending choice / queue / resolver survive the mutation. */
static void apply_delta_block(TestGame *tg, char **lines, int n, Tr2Stats *st) {
    GameState *g = &tg->state;
    rb_mods_free(&g->mods);
    rb_mods_init(&g->mods);
    static const char *zn[7] = {"hand", "deck", "waitroom", "live", "success", "energy", "energy_deck"};
    for (int pl = 0; pl < 2; pl++) {
        for (int z = 0; z < 7; z++) {
            RbBag *b = zone_bag(g, pl, zn[z]);
            if (b) b->n = 0;
        }
        for (int a = 0; a < RB_STAGE_SIZE; a++) {
            g->p[pl].stage[a] = RB_EMPTY_SLOT;
            g->p[pl].stage_wait[a] = 0;
            g->p[pl].under_cards[a].n = 0;
        }
        g->p[pl].energy_active = 0;
        g->p[pl].deck_refreshed_this_turn = 0;
    }
    rb_revealed_clear(g);
    g->n_snapshots = 0;
    g->n_ability_invalidations = 0;
    g->n_temp_effects = 0;
    rb_bmv_clear(&g->turn_movements);
    g->n_batch_movements = 0;
    rb_bmv_clear(&g->turn_area_movements);
    g->last_energy_placed_by_effect = 0;
    g->last_energy_placed_by_player = -1;
    g->n_turn_state_changes = 0;
    rb_state_change_clear(&g->recently_state_changed);
    rb_i16vec_clear(&g->cards_activated_this_turn);
    g->n_cards_appeared_this_turn = 0;
    rb_i16vec_clear(&g->cards_paid_cost_this_turn);
    rb_i16vec_clear(&g->recently_appeared);
    rb_i16vec_clear(&g->card_appearance_source_card);
    rb_i16vec_clear(&g->card_appearance_source_zone);
    g->n_position_change_events = 0;
    g->live_face_up[0] = 0;
    g->live_face_up[1] = 0;
    g->position_change_occurred_this_turn = 0;
    g->yell_occurred = 0;
    memset(g->stage_hearts, 0, sizeof g->stage_hearts);
    memset(g->stage_hearts_valid, 0, sizeof g->stage_hearts_valid);
    memset(g->live_success, 0, sizeof g->live_success);
    memset(g->live_score, 0, sizeof g->live_score);
    ImportSaved sv;
    memset(&sv, 0, sizeof sv);
    import_block_lines(tg, lines, n, st, &sv);
}

/* Strip @rust_id suffixes from Z/ST/U/REV tokens, and (optionally) drop PD/PF lines. */
static void normalize_line(const char *src, char *dst, size_t cap, int drop_pd) {
    /* Hidden ledgers are excluded from S-block equality unless enabled via
       RB_TR2_COMPARE (see tr2_compare_mask_init). Imported on SYNC, but C's
       bookkeeping is not yet 1:1 with Rust's for most of them; enabling a
       prefix compares C's own emission (dump_hidden_lines) against Rust's. */
    unsigned long long hb = tr2_hid_bit_of(src);
    if (hb && !(tr2_compare_mask & hb)) { dst[0] = 0; return; }
    if (drop_pd && (!strncmp(src, "PD", 2) || !strncmp(src, "PF", 2))) { dst[0] = 0; return; }
    size_t w = 0;
    if (!strncmp(src, "RV ", 3)) {
        /* Older traces emitted owner:kind. Canonicalize them to the current
           owner:kind:source shape so backward-compatible imports still compare
           equal against the C emitter. */
        const char *p = src;
        while (*p && w + 1 < cap) dst[w++] = *p++;
        dst[w] = 0;
        char *end = dst + w;
        for (char *e = dst + 3; e && e < end;) {
            char *next = strchr(e, ',');
            char *entry_end = next ? next : end;
            int colons = 0;
            for (char *q = e; q < entry_end; q++) if (*q == ':') colons++;
            if (colons == 1 && entry_end < dst + cap - 3) {
                memmove(entry_end + 3, entry_end, (size_t)(end - entry_end) + 1);
                memcpy(entry_end, ":-1", 3);
                end += 3;
                if (next) next += 3;
            }
            e = next ? next + 1 : NULL;
        }
        return;
    }
    int is_zone = (!strncmp(src, "Z ", 2) || !strncmp(src, "ST ", 3) ||
                   !strncmp(src, "U ", 2) || !strncmp(src, "REV ", 4));
    for (size_t i = 0; src[i] && w + 1 < cap;) {
        if (is_zone && src[i] == '@') {
            i++;
            while (src[i] && src[i] != ',' && src[i] != ' ') i++;
            continue;
        }
        dst[w++] = src[i++];
    }
    dst[w] = 0;
    /* Trim trailing spaces left behind (e.g. "Z 1 hand " -> "Z 1 hand"). */
    while (w > 0 && dst[w - 1] == ' ') dst[--w] = 0;
}

static int cmp_str(const void *a, const void *b) {
    return strcmp((const char *)a, (const char *)b);
}
static int cmp_int(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    return (x > y) - (x < y);
}
static int cmp_ga_row(const void *a, const void *b) {
    int x = ((const int *)a)[0], y = ((const int *)b)[0];
    return (x > y) - (x < y);
}

/* Canonical PD body matching Rust's choice_type() + pending_choice_count()
 * (engine/tests/helpers/choices.rs) via R4's exact 7-variant RbChoiceVariant. */
static void tr2_pd_body(TestGame *tg, char *live, size_t cap) {
    if (tg->state.pending_loop_protocol) {
        snprintf(live, cap, "Unknown:0");
        return;
    }
    if (!rb_has_pending_choice(&tg->state)) {
        snprintf(live, cap, "none");
        return;
    }
    const RbChoice *c = rb_get_pending_choice(&tg->state);
    RbChoiceVariant v = rb_choice_variant(c);
    int cnt = (v == RB_CHOICE_VAR_SELECT_CARD && c) ? c->count : 0;
    snprintf(live, cap, "%s:%d", rb_choice_variant_name(v), cnt);
}

/* Does C's live pending prompt match Rust's PD line? Used after load_block()
 * (SYNC imports and resyncs do NOT serialize the ability queue / open prompt):
 * if they differ, subsequent select/resume steps lack C's matching prompt
 * context and must be counted as prompt_blocked rather than C action diffs. */
static int prompt_matches_live(TestGame *tg, char **blk, int nb) {
    const char *exp_pd = NULL;
    for (int i = 0; i < nb; i++) {
        if (!strncmp(blk[i], "PD ", 3)) { exp_pd = blk[i] + 3; break; }
    }
    if (!exp_pd) return 1;
    char live[256];
    tr2_pd_body(tg, live, sizeof live);
    return strcmp(live, exp_pd) == 0;
}

/* ── Hidden-ledger emitters (RB_TR2_COMPARE) ─────────────────────────────
 * Each emitter mirrors the corresponding Rust canonical_lines_of branch
 * exactly (field order, separators, "-" when empty, presence condition), so
 * the normalized strings compare 1:1. Only emitted for prefixes enabled in
 * tr2_compare_mask; the default sweep emits none of them, keeping the
 * historical baseline byte-identical. TE/RV/RS/ME/X are not emitted yet:
 * C does not retain the original Rust descriptor for them (see the blind
 * spot register in docs/TRACE_V2_RECOMPUTE_AND_PRUNING.md). */

static int tr2_emit_rid_csv_final(int *rids, int nr, char *out, size_t cap) {
    qsort(rids, (size_t)nr, sizeof rids[0], cmp_int);
    int u = 0;
    for (int i = 0; i < nr; i++)
        if (i == 0 || rids[i] != rids[i - 1]) rids[u++] = rids[i];
    int w = 0;
    for (int i = 0; i < u; i++)
        w += snprintf(out + w, (w < (int)cap) ? cap - (size_t)w : 0,
                      "%s%d", i ? "," : "", rids[i]);
    return u;
}

static int tr2_emit_rid_csv(const int *cids, int n, char *out, size_t cap) {
    int rids[256], nr = 0;
    for (int i = 0; i < n && nr < 256; i++) {
        int cid = cids[i];
        int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
        if (rid >= 0) rids[nr++] = rid;
    }
    return tr2_emit_rid_csv_final(rids, nr, out, cap);
}

static int tr2_emit_rid_csv_i16(const int16_t *cids, int n, char *out, size_t cap) {
    int rids[256], nr = 0;
    for (int i = 0; i < n && nr < 256; i++) {
        int cid = cids[i];
        int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
        if (rid >= 0) rids[nr++] = rid;
    }
    return tr2_emit_rid_csv_final(rids, nr, out, cap);
}

static const char *tr2_trigger_canonical(const char *wire) {
    if (!wire) return "";
    if (!strcmp(wire, RB_TSTR_ACTIVATION)) return "activation";
    if (!strcmp(wire, RB_TSTR_AUTO)) return "auto";
    if (!strcmp(wire, RB_TSTR_CONSTANT)) return "constant";
    if (!strcmp(wire, RB_TSTR_DEBUT)) return "debut";
    if (!strcmp(wire, RB_TSTR_LIVE_START)) return "live_start";
    if (!strcmp(wire, RB_TSTR_LIVE_SUCCESS)) return "live_success";
    return wire;
}

static const char *tr2_rbzone_name(int z) {
    switch (z) {
        case RB_ZONE_HAND: return "hand";
        case RB_ZONE_DECK: return "deck";
        case RB_ZONE_STAGE: return "stage";
        case RB_ZONE_DISCARD: return "discard";
        case RB_ZONE_ENERGY: return "energy";
        case RB_ZONE_LIVE: return "live_card_zone";
        case RB_ZONE_SUCCESS: return "success_live_zone";
        case RB_ZONE_RESOLUTION: return "resolution";
        default: return "";
    }
}

static int tr2_append_csv(char *dst, size_t cap, int w, const int *v, int n) {
    for (int i = 0; i < n; i++)
        w += snprintf(dst + w, (w < (int)cap) ? cap - (size_t)w : 0,
                      "%s%d", i ? "," : "", v[i]);
    return w;
}

typedef struct {
    char (*ent)[48];
    int ne;
    int per_color;
} Tr2ClCtx;

static void tr2_cl_visit(int key, int16_t val, void *vp) {
    Tr2ClCtx *c = (Tr2ClCtx *)vp;
    if (!val || c->ne >= 512) return;
    int cid = c->per_color ? key / 8 : key;
    int col = c->per_color ? key % 8 : 0;
    int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
    if (rid < 0) return;
    if (c->per_color)
        snprintf(c->ent[c->ne], sizeof c->ent[0], "%d:%d:%d", rid, col, val);
    else
        snprintf(c->ent[c->ne], sizeof c->ent[0], "%d:%d", rid, val);
    c->ne++;
}

static void tr2_emit_cl_tag(const RbSparseI16 *m, const char *tag, int per_color,
                            char out[][TR2_LINE], int *np, int max_out) {
    if (*np >= max_out) return;
    static char ent[512][48];
    Tr2ClCtx ctx = { ent, 0, per_color };
    rb_si16_foreach(m, tr2_cl_visit, &ctx);
    if (ctx.ne == 0) return;
    qsort(ent, (size_t)ctx.ne, sizeof ent[0], cmp_str);
    int w = snprintf(out[*np], TR2_LINE, "CL %s ", tag);
    for (int i = 0; i < ctx.ne && w < TR2_LINE; i++)
        w += snprintf(out[*np] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                      "%s%s", i ? "," : "", ent[i]);
    (*np)++;
}

/* One "TAG rid:a[:b],..." line for the heart-map ledgers (HM/HO/HC), entries in
   ascending rust-id order (Rust sorts its HashMap keys the same way). */
typedef struct { int rid; int a; int b; } Tr2HeartEntry;
static int tr2_emit_heart_ledger(char out[][TR2_LINE], int n, int max_out,
                                 const char *tag, Tr2HeartEntry *e, int cnt) {
    if (n >= max_out) return n;
    for (int i = 1; i < cnt; i++) {
        Tr2HeartEntry t = e[i];
        int j = i - 1;
        while (j >= 0 && (e[j].rid > t.rid || (e[j].rid == t.rid && e[j].a > t.a))) {
            e[j + 1] = e[j];
            j--;
        }
        e[j + 1] = t;
    }
    if (cnt == 0) {
        snprintf(out[n++], TR2_LINE, "%s -", tag);
        return n;
    }
    int w = snprintf(out[n], TR2_LINE, "%s ", tag);
    for (int i = 0; i < cnt && w < TR2_LINE; i++) {
        if (e[i].b >= 0)
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%d:%d:%d", i ? "," : "", e[i].rid, e[i].a, e[i].b);
        else
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%d:%d", i ? "," : "", e[i].rid, e[i].a);
    }
    return n + 1;
}

static int dump_hidden_lines(TestGame *tg, char out[][TR2_LINE], int n, int max_out) {
    GameState *g = &tg->state;
    unsigned long long mask = tr2_compare_mask;
    if (!mask) return n;

    /* CL — constant-ownership ledgers (X has no C counterpart). */
    if (mask & TR2_HID_CL) {
        tr2_emit_cl_tag(&g->mods.constant_blade, "B", 0, out, &n, max_out);
        tr2_emit_cl_tag(&g->mods.constant_cost, "C", 0, out, &n, max_out);
        tr2_emit_cl_tag(&g->mods.constant_cost_set, "X", 0, out, &n, max_out);
        tr2_emit_cl_tag(&g->mods.constant_score, "S", 0, out, &n, max_out);
        tr2_emit_cl_tag(&g->mods.success_zone_blade_bonuses, "ZB", 0, out, &n, max_out);
        tr2_emit_cl_tag(&g->mods.success_zone_score_bonuses, "ZS", 0, out, &n, max_out);
        tr2_emit_cl_tag(&g->mods.constant_heart, "H", 1, out, &n, max_out);
        tr2_emit_cl_tag(&g->mods.success_zone_heart_bonuses, "ZH", 1, out, &n, max_out);
        tr2_emit_cl_tag(&g->mods.constant_need_heart, "N", 1, out, &n, max_out);
        if (n < max_out && (g->mods.p1_constant_total_score_bonus != 0 ||
                            g->mods.p2_constant_total_score_bonus != 0))
            snprintf(out[n++], TR2_LINE, "CL T %d %d",
                     g->mods.p1_constant_total_score_bonus,
                     g->mods.p2_constant_total_score_bonus);
        if (n < max_out && (g->mods.p1_success_zone_score_ref_bonus != 0 ||
                            g->mods.p2_success_zone_score_ref_bonus != 0))
            snprintf(out[n++], TR2_LINE, "CL R %d %d",
                     g->mods.p1_success_zone_score_ref_bonus,
                     g->mods.p2_success_zone_score_ref_bonus);
    }
    /* RC — standing heart-recolour conversions. */
    if ((mask & TR2_HID_RC) && n < max_out) {
        RbMods *m = &g->mods;
        if (m->n_recolour <= 0) {
            snprintf(out[n++], TR2_LINE, "RC -");
        } else {
            int w = snprintf(out[n], TR2_LINE, "RC ");
            for (int i = 0; i < m->n_recolour && i < 64 && w < TR2_LINE; i++) {
                RbHeartRecolour *c = &m->recolour[i];
                int rid = (c->card_id >= 0 && c->card_id < RB_MAX_CARD_IDS)
                              ? rust_of_c[c->card_id] : -1;
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                              "%s%d:%d:%d", i ? ";" : "", rid, c->dest, c->n_src);
                for (int j = 0; j < c->n_src && w < TR2_LINE; j++)
                    w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                                  ":%d:%d:%d", c->src[j].color, c->src[j].snap,
                                  c->src[j].shifted);
            }
            n++;
        }
    }
    /* HM / HO / HC — heart colour multipliers (`set_heart_type`),
       「元々持つハートはNになる」 overrides and heart copies. Three sibling maps
       of the M ledger's family that the TE ledger cannot rebuild (TE carries a
       temp-effect payload card id, never the colour). */
    if ((mask & TR2_HID_HM) && n < max_out) {
        Tr2HeartEntry e[256];
        int cnt = 0;
        RbSparseI16 *hm = &g->mods.heart_multiplier;
        for (uint32_t i = 0; i < hm->cap && cnt < 256; i++) {
            uint16_t k1 = hm->s[i].k1;
            if (!k1) continue;
            int cid = (int)k1 - 1;
            int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
            if (rid < 0) continue;
            e[cnt].rid = rid; e[cnt].a = hm->s[i].val; e[cnt].b = -1; cnt++;
        }
        n = tr2_emit_heart_ledger(out, n, max_out, "HM", e, cnt);
    }
    if ((mask & TR2_HID_HO) && n < max_out) {
        Tr2HeartEntry e[256];
        int cnt = 0;
        RbSparseI16 *ho = &g->mods.heart_color_override;
        for (uint32_t i = 0; i < ho->cap && cnt < 256; i++) {
            uint16_t k1 = ho->s[i].k1;
            if (!k1) continue;
            int cid = (int)k1 - 1;
            int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
            if (rid < 0) continue;
            e[cnt].rid = rid; e[cnt].a = ho->s[i].val;
            e[cnt].b = (int)rb_si16_get(&g->mods.heart_override_count, cid, 0);
            cnt++;
        }
        n = tr2_emit_heart_ledger(out, n, max_out, "HO", e, cnt);
    }
    if ((mask & TR2_HID_HC) && n < max_out) {
        Tr2HeartEntry e[256];
        int cnt = 0;
        RbSparseI16 *hc = &g->mods.heart_copy;
        for (uint32_t i = 0; i < hc->cap && cnt < 256; i++) {
            uint16_t k1 = hc->s[i].k1;
            if (!k1) continue;
            int cid = (int)k1 - 1;
            int src = hc->s[i].val;
            int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
            int srid = (src >= 0 && src < RB_MAX_CARD_IDS) ? rust_of_c[src] : -1;
            if (rid < 0 || srid < 0) continue;
            e[cnt].rid = rid; e[cnt].a = srid; e[cnt].b = -1; cnt++;
        }
        n = tr2_emit_heart_ledger(out, n, max_out, "HC", e, cnt);
    }
    /* WI — wait-immunity members, triggered (T) and constant (C). */
    if ((mask & TR2_HID_WI) && n < max_out) {
        int ids[128], own[128];
        int cnt = rb_rules_wait_immune_save(g, ids, own, 128);
        for (int half = 0; half < 2 && n < max_out; half++) {
            int w = snprintf(out[n], TR2_LINE, "WI %s ", half ? "C" : "T");
            int first = 1;
            for (int i = 0; i < cnt; i++) {
                int is_const = (own[i] & 0x100) != 0;
                if (is_const != half) continue;
                int rid = (ids[i] >= 0 && ids[i] < RB_MAX_CARD_IDS) ? rust_of_c[ids[i]] : -1;
                if (rid < 0) continue;
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                              "%s%d:%d", first ? "" : ",", rid, own[i] & 0xFF);
                first = 0;
            }
            if (first) snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0, "-");
            n++;
        }
    }
    /* AI — ability invalidations. */
    if ((mask & TR2_HID_AI) && n < max_out) {
        if (g->n_ability_invalidations <= 0) {
            snprintf(out[n++], TR2_LINE, "AI -");
        } else {
            int w = snprintf(out[n], TR2_LINE, "AI ");
            for (int i = 0; i < g->n_ability_invalidations && w < TR2_LINE; i++) {
                RbAbilityInvalidation *e = &g->ability_invalidations[i];
                int rid = (e->card_id >= 0 && e->card_id < RB_MAX_CARD_IDS)
                              ? rust_of_c[e->card_id] : -1;
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                              "%s%d:%s:%s:%d", i ? ";" : "", rid,
                              tr2_trigger_canonical(e->trigger), e->duration,
                              e->created_turn);
            }
            n++;
        }
    }
    /* SN — performance snapshots. */
    if ((mask & TR2_HID_SN) && n < max_out) {
        if (g->n_snapshots <= 0) {
            snprintf(out[n++], TR2_LINE, "SN -");
        } else {
            int w = snprintf(out[n], TR2_LINE, "SN ");
            for (int i = 0; i < g->n_snapshots && w < TR2_LINE; i++) {
                RbLiveSnapshot *sn = &g->snapshots[i];
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                              "%s%d:%d:", i ? ";" : "", (int)sn->player, (int)sn->turn);
                int th[8], su[8];
                for (int c = 0; c < 8; c++) {
                    th[c] = sn->total_hearts[c];
                    su[c] = sn->surplus_per_color[c];
                }
                w = tr2_append_csv(out[n], TR2_LINE, w, th, 8);
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0, ":");
                w = tr2_append_csv(out[n], TR2_LINE, w, su, 8);
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                              ":%d:%d:%d:%d", (int)sn->total_score, (int)sn->success,
                              (int)sn->note_icons, (int)sn->n_lives);
                for (int l = 0; l < sn->n_lives && w < TR2_LINE; l++) {
                    int cid = sn->lives[l];
                    int lrid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
                    int req[8], fill[8];
                    for (int c = 0; c < 8; c++) {
                        req[c] = sn->live_required[l][c];
                        fill[c] = sn->live_filled[l][c];
                    }
                    w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                                  ":%d:%d:%d:", lrid, (int)sn->live_score_detail[l],
                                  (int)sn->live_passed[l]);
                    w = tr2_append_csv(out[n], TR2_LINE, w, req, 8);
                    w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0, ":");
                    w = tr2_append_csv(out[n], TR2_LINE, w, fill, 8);
                }
            }
            n++;
        }
    }
    /* AH/AP/PC — turn-scoped per-card histories (sorted unique rids). */
    if ((mask & TR2_HID_AH) && n < max_out && g->cards_activated_this_turn.n > 0) {
        char buf[TR2_LINE];
        int nt = g->cards_activated_this_turn.n;
        int tmp[256];
        if (nt > 256) nt = 256;
        for (int i = 0; i < nt; i++) tmp[i] = g->cards_activated_this_turn.v[i];
        if (tr2_emit_rid_csv(tmp, nt, buf, sizeof buf) > 0) {
            snprintf(out[n], TR2_LINE, "AH %.*s", TR2_LINE - 4, buf);
            n++;
        }
    }
    if ((mask & TR2_HID_AP) && n < max_out && g->n_cards_appeared_this_turn > 0) {
        char buf[TR2_LINE];
        if (tr2_emit_rid_csv(g->cards_appeared_this_turn, g->n_cards_appeared_this_turn,
                             buf, sizeof buf) > 0) {
            snprintf(out[n], TR2_LINE, "AP %.*s", TR2_LINE - 4, buf);
            n++;
        }
    }
    if ((mask & TR2_HID_PC) && n < max_out && g->cards_paid_cost_this_turn.n > 0) {
        char buf[TR2_LINE];
        if (tr2_emit_rid_csv_i16(g->cards_paid_cost_this_turn.v,
                                 g->cards_paid_cost_this_turn.n,
                                 buf, sizeof buf) > 0) {
            snprintf(out[n], TR2_LINE, "PC %.*s", TR2_LINE - 4, buf);
            n++;
        }
    }
    /* AS — appearance provenance (order preserved, first per card). */
    if ((mask & TR2_HID_AS) && n < max_out && g->card_appearance_source_card.n > 0) {
        int w = snprintf(out[n], TR2_LINE, "AS ");
        for (int i = 0; i < g->card_appearance_source_card.n && w < TR2_LINE; i++) {
            int cid = g->card_appearance_source_card.v[i];
            int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%d:%s", i ? "," : "", rid,
                          tr2_rbzone_name(g->card_appearance_source_zone.v[i]));
        }
        n++;
    }
    /* RA — recently-appeared batch (sorted unique rids). */
    if ((mask & TR2_HID_RA) && n < max_out && g->recently_appeared.n > 0) {
        char buf[TR2_LINE];
        if (tr2_emit_rid_csv_i16(g->recently_appeared.v, g->recently_appeared.n, buf, sizeof buf) > 0) {
            snprintf(out[n], TR2_LINE, "RA %.*s", TR2_LINE - 4, buf);
            n++;
        }
    }
    /* LS — live-success result flags. */
    if ((mask & TR2_HID_LS) && n < max_out &&
        (g->opponent_live_success_this_turn || g->live_success[0] ||
         g->p1_live_success_no_excess || g->live_success[1] ||
         g->p2_live_success_no_excess)) {
        snprintf(out[n++], TR2_LINE, "LS %d %d %d %d %d",
                 g->opponent_live_success_this_turn ? 1 : 0,
                 g->live_success[0] ? 1 : 0,
                 g->p1_live_success_no_excess ? 1 : 0,
                 g->live_success[1] ? 1 : 0,
                 g->p2_live_success_no_excess ? 1 : 0);
    }
    /* TS — turn-scoped attributed state-change rows (sorted strings). */
    if ((mask & TR2_HID_TS) && n < max_out && g->n_turn_state_changes > 0) {
        static char rows[64][48];
        int nr = 0;
        for (int i = 0; i < g->n_turn_state_changes && nr < 64; i++) {
            int scid = g->turn_state_changes[i][0];
            int tcid = g->turn_state_changes[i][1];
            int srid = (scid >= 0 && scid < RB_MAX_CARD_IDS) ? rust_of_c[scid] : -1;
            int trid = (tcid >= 0 && tcid < RB_MAX_CARD_IDS) ? rust_of_c[tcid] : -1;
            int fc = g->turn_state_changes[i][2];
            int tc = g->turn_state_changes[i][3];
            snprintf(rows[nr], sizeof rows[0], "%d:%d:%c:%c", srid, trid,
                     fc ? fc : 'o', tc ? tc : 'o');
            nr++;
        }
        qsort(rows, (size_t)nr, sizeof rows[0], cmp_str);
        int w = snprintf(out[n], TR2_LINE, "TS ");
        for (int i = 0; i < nr && w < TR2_LINE; i++)
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%s", i ? "," : "", rows[i]);
        n++;
    }
    /* YC — yell flag. */
    if ((mask & TR2_HID_YC) && n < max_out && g->yell_occurred)
        snprintf(out[n++], TR2_LINE, "YC 1");
    /* DR — deck-refreshed flags. */
    if ((mask & TR2_HID_DR) && n < max_out &&
        (g->p[0].deck_refreshed_this_turn || g->p[1].deck_refreshed_this_turn))
        snprintf(out[n++], TR2_LINE, "DR %d %d",
                 g->p[0].deck_refreshed_this_turn ? 1 : 0,
                 g->p[1].deck_refreshed_this_turn ? 1 : 0);
    /* RM — recently-moved batch (order preserved). */
    if ((mask & TR2_HID_RM) && n < max_out && g->recently_moved.n > 0) {
        int w = snprintf(out[n], TR2_LINE, "RM ");
        for (int i = 0; i < g->recently_moved.n && w < TR2_LINE; i++) {
            int cid = g->recently_moved.v[i];
            int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%d", i ? "," : "", rid);
        }
        n++;
    }
    /* RV — per-reveal owner/kind/source metadata, aligned with REV. */
    int rv_count = 0;
    for (int i = 0; i < g->revealed.n; i++)
        if (g->revealed.v[i].has_meta) rv_count = i + 1;
    if ((mask & TR2_HID_RV) && n < max_out && rv_count > 0) {
        int w = snprintf(out[n], TR2_LINE, "RV ");
        int count = rv_count;
        for (int i = 0; i < count && w < TR2_LINE; i++) {
            int owner = rb_revealed_owner_at(g, i);
            int kind = rb_revealed_kind_raw_at(g, i);
            int source = rb_revealed_source_at(g, i);
            int source_rid = (source >= 0 && source < RB_MAX_CARD_IDS)
                                 ? rust_of_c[source] : -1;
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%d:%d:%d", i ? "," : "", owner + 1, kind,
                          source_rid);
        }
        n++;
    }
    /* SU — live-surplus flags. */
    if ((mask & TR2_HID_SU) && n < max_out &&
        (g->live_surplus_ready_this_turn || g->self_live_surplus_count != 0 ||
         g->opponent_live_surplus_count != 0))
        snprintf(out[n++], TR2_LINE, "SU %d %d %d",
                 g->live_surplus_ready_this_turn ? 1 : 0,
                 g->self_live_surplus_count, g->opponent_live_surplus_count);
    /* SH — pre-computed stage hearts. */
    if (mask & TR2_HID_SH) {
        for (int pl = 0; pl < 2 && n < max_out; pl++) {
            if (!g->stage_hearts_valid[pl]) continue;
            int w = snprintf(out[n], TR2_LINE, "SH %d ", pl + 1);
            w = tr2_append_csv(out[n], TR2_LINE, w, g->stage_hearts[pl], 8);
            n++;
        }
    }
    /* PE — stage position-change events (order preserved, rust ids). */
    if ((mask & TR2_HID_PE) && n < max_out && g->n_position_change_events > 0) {
        int w = snprintf(out[n], TR2_LINE, "PE ");
        for (int i = 0; i < g->n_position_change_events && w < TR2_LINE; i++) {
            const RbPositionChangeEvent *ev = &g->position_change_events[i];
            int rid = (ev->card_id >= 0 && ev->card_id < RB_MAX_CARD_IDS)
                          ? rust_of_c[ev->card_id] : -1;
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%d:%d:%d", i ? "," : "", rid,
                          ev->old_position, ev->position);
        }
        n++;
    }
    /* FU — live_card_zone.face_up flags. */
    if ((mask & TR2_HID_FU) && n < max_out &&
        (g->live_face_up[0] || g->live_face_up[1]))
        snprintf(out[n++], TR2_LINE, "FU %d %d",
                 g->live_face_up[0] ? 1 : 0, g->live_face_up[1] ? 1 : 0);
    /* RZ — resolution-zone snapshot (rust_id:owner rows), mirroring Rust's
       exporter so a fixture-poked zone round-trips through SYNC imports and
       stays comparable under RB_TR2_COMPARE=RZ. Owner 255 = unknown. */
    if ((mask & TR2_HID_RZ) && n < max_out && g->resolution.n > 0) {
        int w = snprintf(out[n], TR2_LINE, "RZ ");
        for (int i = 0; i < g->resolution.n && w < TR2_LINE; i++) {
            int cid = g->resolution.v[i];
            int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
            int owner = (i < g->resolution_owners.n)
                            ? (int)g->resolution_owners.v[i] : 255;
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%d:%d", i ? "," : "", rid, owner);
        }
        n++;
    }
    /* DP — Rule-10.4 duplicate-member pending pairs, mirroring Rust's
       exporter: one line per non-empty area, pairs `<rid>:<rid csv|->`. */
    if (mask & TR2_HID_DP) {
        for (int pl = 0; pl < 2 && n < max_out; pl++) {
            for (int a = 0; a < RB_STAGE_SIZE && n < max_out; a++) {
                int any = 0;
                for (int k = 0; k < RB_DUP_PAIRS_PER_AREA; k++)
                    if (g->p[pl].dup_member_n[a][k] > 0) { any = 1; break; }
                if (!any) continue;
                int w = snprintf(out[n], TR2_LINE, "DP %d %d ", pl + 1, a);
                int first = 1;
                for (int k = 0; k < RB_DUP_PAIRS_PER_AREA && w < TR2_LINE; k++) {
                    if (g->p[pl].dup_member_n[a][k] <= 0) continue;
                    int mcid = g->p[pl].dup_member[a][k];
                    int mrid = (mcid >= 0 && mcid < RB_MAX_CARD_IDS) ? rust_of_c[mcid] : -1;
                    w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                                  "%s%d:", first ? "" : ";", mrid);
                    first = 0;
                    if (g->p[pl].dup_under_n[a][k] <= 0) {
                        w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0, "-");
                        continue;
                    }
                    for (int u = 0; u < g->p[pl].dup_under_n[a][k] && u < RB_DUP_UNDER_MAX; u++) {
                        int ucid = g->p[pl].dup_under[a][k][u];
                        int urid = (ucid >= 0 && ucid < RB_MAX_CARD_IDS) ? rust_of_c[ucid] : -1;
                        w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                                      "%s%d", u ? "," : "", urid);
                    }
                }
                n++;
            }
        }
    }
    /* TP — Rust GameState.current_turn_phase. */
    if ((mask & TR2_HID_TP) && n < max_out) {
        static const char *const tp_names[3] = {
            "FirstAttackerNormal", "SecondAttackerNormal", "Live"
        };
        int tp = g->current_turn_phase;
        if (tp < 0 || tp > 2) tp = 0;
        snprintf(out[n++], TR2_LINE, "TP %s", tp_names[tp]);
    }
    /* BT — fixture-pushed baton touch facts + recently_moved_from_zone. */
    if ((mask & TR2_HID_BT) && n < max_out &&
        (g->baton_touch_count_p1 || g->baton_touch_count_p2 ||
         g->baton_touch_replaced_member_id >= 0 ||
         g->baton_touch_arriving_card_id >= 0 || g->recently_moved_from_zone[0])) {
        int rep = g->baton_touch_replaced_member_id;
        int arr = g->baton_touch_arriving_card_id;
        int rrep = (rep >= 0 && rep < RB_MAX_CARD_IDS) ? rust_of_c[rep] : -1;
        int rarr = (arr >= 0 && arr < RB_MAX_CARD_IDS) ? rust_of_c[arr] : -1;
        /* 6th field: the arriving-card LIST (rust ids), matching Rust's BT
           emitter so the round-trip carries the plural ledger both ways. */
        char btlist[TR2_LINE];
        size_t btl = 0;
        btlist[0] = '\0';
        for (int bi = 0; bi < g->n_baton_touch_arriving_card_ids; bi++) {
            int bcid = g->baton_touch_arriving_card_ids[bi];
            int brid = (bcid >= 0 && bcid < RB_MAX_CARD_IDS) ? rust_of_c[bcid] : -1;
            btl += (size_t)snprintf(btlist + btl, sizeof btlist - btl,
                                    btl ? ",%d" : "%d", brid);
            if (btl >= sizeof btlist) break;
        }
        snprintf(out[n++], TR2_LINE, "BT %d %d %d %d %s %s",
                 g->baton_touch_count_p1, g->baton_touch_count_p2, rrep, rarr,
                 g->recently_moved_from_zone[0] ? g->recently_moved_from_zone : "-",
                 btl ? btlist : "-");
    }
    /* DT — per-seat deployed_this_turn, emitted as rust_ids to match Rust. */
    if ((mask & TR2_HID_DT) && n < max_out) {
        char dtline[TR2_LINE];
        int w = snprintf(dtline, sizeof dtline, "DT");
        for (int pl = 0; pl < 2 && w < (int)sizeof dtline; pl++) {
            w += snprintf(dtline + w, sizeof dtline - w, " ");
            size_t before = (size_t)w;
            for (int cid = 0; cid < RB_MAX_CARD_IDS && w < (int)sizeof dtline; cid++) {
                if (!rb_deployed_has(g, pl, cid)) continue;
                int rid = rust_of_c[cid];
                if (rid < 0) continue;
                w += snprintf(dtline + w, sizeof dtline - w,
                              (w > 0 && (size_t)w > before && dtline[w - 1] != ' ')
                                  ? ",%d" : "%d", rid);
            }
            if ((size_t)w == before + 1)
                snprintf(dtline + w - 1, sizeof dtline - w + 1, "-");
        }
        snprintf(out[n++], TR2_LINE, "%s", dtline);
    }
    /* GA — gained-ability store, mirroring Rust's canonical GA line
       (numeric rust_id order, insertion-ordered FNV-1a hashes). */
    if ((mask & TR2_HID_GA) && n < max_out) {
        typedef struct { int rid; char ent[512]; } Tr2GaRow;
        static Tr2GaRow rows[128];
        int nr = 0;
        for (int cid = 0; cid < RB_MAX_CARD_IDS && nr < 128; cid++) {
            int rid = rust_of_c[cid];
            if (rid < 0) continue;
            int ng = rb_card_num_gained_abilities(g, cid);
            if (ng <= 0) continue;
            rows[nr].rid = rid;
            int w = snprintf(rows[nr].ent, sizeof rows[nr].ent, "%d:", rid);
            for (int i = 0; i < ng && i < 8 && w < (int)sizeof rows[nr].ent; i++) {
                const Ability *ab = rb_card_gained_ability(g, cid, i);
                uint32_t h = tr2_ga_hash(ab ? ab->full_text : NULL,
                                         ab ? ab->triggers : NULL);
                w += snprintf(rows[nr].ent + w,
                              (w < (int)sizeof rows[nr].ent) ? (int)sizeof rows[nr].ent - w : 0,
                              "%s%u", i ? "," : "", h);
            }
            nr++;
        }
        qsort(rows, (size_t)nr, sizeof rows[0], cmp_ga_row);
        if (nr == 0) {
            snprintf(out[n++], TR2_LINE, "GA -");
        } else {
            int w = snprintf(out[n], TR2_LINE, "GA ");
            for (int i = 0; i < nr && w < TR2_LINE; i++)
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                              "%s%s", i ? ";" : "", rows[i].ent);
            n++;
        }
    }
    return n;
}

static int dump_live_lines(TestGame *tg, char out[][TR2_LINE], int max_out) {
    GameState *g = &tg->state;
    int n = 0;
    static const char *zn[7] = {"hand", "deck", "waitroom", "live", "success", "energy", "energy_deck"};
    for (int pl = 0; pl < 2 && n < max_out; pl++) {
        RbBag *bags[7] = { &g->p[pl].hand, &g->p[pl].deck, &g->p[pl].discard,
                           &g->p[pl].live, &g->p[pl].success, &g->p[pl].energy,
                           &g->p[pl].energy_deck };
        for (int z = 0; z < 7 && n < max_out; z++) {
            int w = snprintf(out[n], TR2_LINE, "Z %d %s ", pl + 1, zn[z]);
            RbBag *b = bags[z];
            if (b->n == 0) { snprintf(out[n] + w, TR2_LINE - w, "-"); n++; continue; }
            for (int i = 0; i < b->n; i++) {
                int cid = b->v[i];
                int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0, "%s%s@%d", i ? "," : "", cid_no(cid), rid);
            }
            if (w >= TR2_LINE) { fprintf(stderr, "FATAL: TR2_LINE overflow on zone dump (%d bytes, n=%d)\n", w, b->n); abort(); }
            n++;
        }
        if (n < max_out) snprintf(out[n++], TR2_LINE, "E %d %d", pl + 1, g->p[pl].energy_active);
        int w = snprintf(out[n], TR2_LINE, "ST %d", pl + 1);
        for (int a = 0; a < RB_STAGE_SIZE; a++) {
            int cid = g->p[pl].stage[a];
            int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
            if (cid < 0) w += snprintf(out[n] + w, TR2_LINE - w, " -");
            else w += snprintf(out[n] + w, TR2_LINE - w, " %s@%d", cid_no(cid), rid);
        }
        n++;
        for (int a = 0; a < RB_STAGE_SIZE && n < max_out; a++) {
            RbBag *u = &g->p[pl].under_cards[a];
            if (u->n > 0) {
                w = snprintf(out[n], TR2_LINE, "U %d %d ", pl + 1, a);
                for (int i = 0; i < u->n; i++) {
                    int cid = u->v[i];
                    int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
                    w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0, "%s%s@%d", i ? "," : "", cid_no(cid), rid);
                }
                if (w >= TR2_LINE) { fprintf(stderr, "FATAL: TR2_LINE overflow on under dump (%d bytes)\n", w); abort(); }
                n++;
            }
        }
        for (int a = 0; a < RB_STAGE_SIZE && n < max_out; a++) {
            int cid = g->p[pl].stage[a];
            if (cid >= 0) {
                const char *o = rb_mods_get_orientation(&g->mods, cid);
                if (o && *o) {
                    int rid = (cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
                    snprintf(out[n], TR2_LINE, "O %d %s", rid, o);
                    n++;
                }
            }
        }
    }
    /* M lines: absolute totals on cards in listed zones, keyed by rust_id,
     * sorted by formatted string on both sides. */
    char mlines[2048][160];
    int nm = 0;
    int seen_cid[RB_MAX_CARD_IDS / 32 + 1];
    memset(seen_cid, 0, sizeof seen_cid);
    int ids[4096], nids = 0;
    for (int pl = 0; pl < 2; pl++) {
        RbBag *bags[7] = { &g->p[pl].hand, &g->p[pl].deck, &g->p[pl].discard,
                           &g->p[pl].live, &g->p[pl].success, &g->p[pl].energy,
                           &g->p[pl].energy_deck };
        for (int z = 0; z < 7; z++) {
            RbBag *b = bags[z];
            for (int i = 0; i < b->n; i++) {
                int cid = b->v[i];
                if (cid >= 0 && cid < RB_MAX_CARD_IDS && !(seen_cid[cid >> 5] & (1 << (cid & 31)))) {
                    seen_cid[cid >> 5] |= (1 << (cid & 31));
                    if (nids < 4096) ids[nids++] = cid;
                }
            }
        }
        for (int a = 0; a < RB_STAGE_SIZE; a++) {
            int stage_cid = g->p[pl].stage[a];
            int cand[RB_MAX_ZONE + 1];
            int nc = 0;
            if (stage_cid >= 0) cand[nc++] = stage_cid;
            for (int i = 0; i < g->p[pl].under_cards[a].n; i++) cand[nc++] = g->p[pl].under_cards[a].v[i];
            for (int k = 0; k < nc; k++) {
                int cid = cand[k];
                if (cid >= 0 && cid < RB_MAX_CARD_IDS && !(seen_cid[cid >> 5] & (1 << (cid & 31)))) {
                    seen_cid[cid >> 5] |= (1 << (cid & 31));
                    if (nids < 4096) ids[nids++] = cid;
                }
            }
        }
    }
    /* The revealed (yell) pool carries its own modifiers too — tests/helpers/
       trace.rs now dumps M lines for those cards (Q192 recolours a revealed
       b_all, which has_all_blade must see). Without their ids here the C dump
       dropped the `M btype` line the trace expects. */
    {
        int rids[64];
        for (int seat = 0; seat < 2; seat++) {
            int nr = rb_revealed_ids_for_seat(g, seat, rids, 64);
            for (int i = 0; i < nr; i++) {
                int cid = rids[i];
                if (cid >= 0 && cid < RB_MAX_CARD_IDS &&
                    !(seen_cid[cid >> 5] & (1 << (cid & 31)))) {
                    seen_cid[cid >> 5] |= (1 << (cid & 31));
                    if (nids < 4096) ids[nids++] = cid;
                }
            }
        }
    }
    for (int i = 0; i < nids && nm < 2048; i++) {
        int cid = ids[i];
        int rid = (cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
        int v;
        if ((v = rb_mods_get_blade(&g->mods, cid)) != 0) { snprintf(mlines[nm], sizeof mlines[0], "M blade %d %d", rid, v); nm++; }
        /* Rust tests/helpers/trace.rs emits M bladeset for a non-zero
           ModifierEntry.set: the additive total alone cannot distinguish a
           set_blade_count override (set 3 + add -3 totals 0). */
        if (cid >= 0 && cid < RB_MAX_CARD_IDS &&
            (v = rb_modmap_val(&g->mods.blade, cid).set) != 0) {
            snprintf(mlines[nm], sizeof mlines[0], "M bladeset %d %d", rid, v); nm++;
        }
        if ((v = rb_mods_get_score(&g->mods, cid)) != 0) { snprintf(mlines[nm], sizeof mlines[0], "M score %d %d", rid, v); nm++; }
        if (cid >= 0 && cid < RB_MAX_CARD_IDS &&
            (v = rb_modmap_val(&g->mods.score, cid).set) != 0) {
            snprintf(mlines[nm], sizeof mlines[0], "M scoreset %d %d", rid, v); nm++;
        }
        if ((v = rb_mods_get_cost(&g->mods, cid)) != 0) { snprintf(mlines[nm], sizeof mlines[0], "M cost %d %d", rid, v); nm++; }
        if (cid >= 0 && cid < RB_MAX_CARD_IDS &&
            (v = rb_modmap_val(&g->mods.cost, cid).set) != 0) {
            snprintf(mlines[nm], sizeof mlines[0], "M costset %d %d", rid, v); nm++;
        }
        if ((v = rb_mods_get_blade_type(&g->mods, cid)) >= 0) { snprintf(mlines[nm], sizeof mlines[0], "M btype %d %d", rid, v); nm++; }
        for (int c = 0; c < 8 && nm < 2040; c++) {
            if ((v = rb_mods_get_heart(&g->mods, cid, c)) != 0) { snprintf(mlines[nm], sizeof mlines[0], "M heart %d %d %d", rid, c, v); nm++; }
            if ((v = rb_mods_get_need_heart(&g->mods, cid, c)) != 0) { snprintf(mlines[nm], sizeof mlines[0], "M need %d %d %d", rid, c, v); nm++; }
        }
    }
    qsort(mlines, nm, sizeof mlines[0], cmp_str);
    for (int i = 0; i < nm && n < max_out; i++) {
        size_t ml = strlen(mlines[i]);
        if (ml >= TR2_LINE) ml = TR2_LINE - 1;
        memcpy(out[n], mlines[i], ml);
        out[n][ml] = 0;
        n++;
    }
    /* DA lines: delayed cannot-active counters (Rust mods.delayed_cannot_active). */
    char dalines[512][64];
    int nda = 0;
    for (int cid = 0; cid < RB_MAX_CARD_IDS && nda < 512; cid++) {
        int turns = rb_mods_delayed_get(&g->mods, cid);
        if (turns <= 0) continue;
        int rid = rust_of_c[cid];
        snprintf(dalines[nda], sizeof dalines[0], "DA %d %d", rid, turns);
        nda++;
    }
    qsort(dalines, nda, sizeof dalines[0], cmp_str);
    for (int i = 0; i < nda && n < max_out; i++) {
        size_t dl = strlen(dalines[i]);
        if (dl >= TR2_LINE) dl = TR2_LINE - 1;
        memcpy(out[n], dalines[i], dl);
        out[n][dl] = 0;
        n++;
    }
    /* TM: turn movement ledger (mirrors canonical_lines_of in trace.rs). */
    if (n < max_out) {
        int mrids[128], nmr = 0;
        for (int cid = 0; cid < RB_MAX_CARD_IDS && nmr < 128; cid++) {
            if (!rb_moved_this_turn_get(g, cid)) continue;
            int rid = rust_of_c[cid];
            if (rid >= 0) mrids[nmr++] = rid;
        }
        if (g->position_change_occurred_this_turn || nmr > 0) {
            qsort(mrids, (size_t)nmr, sizeof mrids[0], cmp_int);
            int w = snprintf(out[n], TR2_LINE, "TM %d ", g->position_change_occurred_this_turn ? 1 : 0);
            if (nmr == 0) {
                snprintf(out[n] + w, TR2_LINE - (size_t)w, "-");
            } else {
                for (int i = 0; i < nmr && w < TR2_LINE; i++)
                    w += snprintf(out[n] + w, (size_t)(TR2_LINE - w), "%s%d", i ? "," : "", mrids[i]);
            }
            n++;
        }
    }
    if (g->revealed.n > 0 && n < max_out) {
        int w = snprintf(out[n], TR2_LINE, "REV ");
        for (int i = 0; i < g->revealed.n; i++) {
            int cid = g->revealed.v[i].card;
            int rid = (cid >= 0 && cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
            w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                          "%s%s@%d", i ? "," : "", cid_no(cid), rid);
        }
        n++;
    }
    if (n < max_out) snprintf(out[n++], TR2_LINE, "PH %s %d", rb_phase_display(g->phase), g->turn);
    if (n < max_out) snprintf(out[n++], TR2_LINE, "FA %d", g->first_attacker);
    if (n < max_out) {
        const char *gr = "ongoing";
        if (g->winner == 2) gr = "draw";
        else if (g->winner >= 0)
            gr = (g->winner == g->first_attacker) ? "first" : "second";
        snprintf(out[n++], TR2_LINE, "GR %s", gr);
    }
    if (n < max_out) {
        char pdb[256];
        tr2_pd_body(tg, pdb, sizeof pdb);
        snprintf(out[n++], TR2_LINE, "PD %s", pdb);
    }
    if (n < max_out && rb_has_pending_choice(g)) {
        const RbChoice *ch = rb_get_pending_choice(g);
        if (ch && rb_choice_variant(ch) == RB_CHOICE_VAR_SELECT_CARD &&
            ch->filtered_indices.n > 0) {
            int w = snprintf(out[n], TR2_LINE, "PF ");
            for (int i = 0; i < ch->filtered_indices.n; i++) {
                w += snprintf(out[n] + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0,
                              "%s%d", i ? "," : "", ch->filtered_indices.v[i]);
            }
            n++;
        }
    }
    n = dump_hidden_lines(tg, out, n, max_out);
    return n;
}

static int find_hand_index(const GameState *g, int pl, int cid) {
    if (pl < 0 || pl > 1) return -1;
    for (int i = 0; i < g->p[pl].hand.n; i++)
        if (g->p[pl].hand.v[i] == cid) return i;
    return -1;
}

static int parse_int_csv(const char *s, int *out, int max) {
    int n = 0;
    if (!s || !strcmp(s, "-") || !*s) return 0;
    char buf[256];
    snprintf(buf, sizeof buf, "%s", s);
    for (char *p = strtok(buf, ","); p && n < max; p = strtok(NULL, ",")) out[n++] = atoi(p);
    return n;
}

/* Rust TestGame::select_indices answers a SelectCard prompt through
   generate_possible_actions (tests/helpers/choices.rs:216-262), so an EMPTY
   answer is only accepted when the generator emitted a skip action
   (allow_skip && count != 0), a "Done" empty ChoiceSelect (allow_skip &&
   count == 0), or the fallback empty ChoiceSelect it emits when the prompt
   offers NO candidate row at all (game_setup.rs:1694-1715). A non-skippable
   prompt that still advertises candidates therefore has no legal empty answer:
   select_via_generated returns "No skip action available" and the prompt stays
   pending (jimo_ai_draw_0_no_discard: count-0 discard prompt, 5 hand cards).
   Row count = the prompt's own candidate list; an unfiltered prompt falls back
   to the zone's card count exactly like select_card_candidates. */
static int tr2_select_card_candidate_count(const GameState *g, const RbChoice *ch) {
    if (ch->filtered_indices.n > 0) return ch->filtered_indices.n;
    if (ch->has_filtered_indices) return 0;
    int pl = (ch->actor == 1) ? 1 : 0;
    if (ch->target_player_id && !strcmp(ch->target_player_id, "opponent")) pl ^= 1;
    if (ch->zone && !strcmp(ch->zone, "under_member")) {
        int tot = 0;
        for (int i = 0; i < RB_STAGE_SIZE; i++) tot += g->p[pl].under_cards[i].n;
        return tot;
    }
    int cards[RB_MAX_ZONE];
    int n = rb_zone_cards(g, pl, ch->zone ? ch->zone : "", cards, RB_MAX_ZONE);
    return n > 0 ? n : 0;
}

static RbTriggerKind trigger_kind_from_trace_key(const char *key) {
    if (!key) return RB_TK_COUNT;
    if (!strcmp(key, "activation")) return RB_TK_ACTIVATION;
    if (!strcmp(key, "auto")) return RB_TK_AUTO;
    if (!strcmp(key, "constant")) return RB_TK_CONSTANT;
    if (!strcmp(key, "debut")) return RB_TK_DEBUT;
    if (!strcmp(key, "live_start")) return RB_TK_LIVE_START;
    if (!strcmp(key, "live_success")) return RB_TK_LIVE_SUCCESS;
    return RB_TK_COUNT;
}

static const char *trigger_token_for_kind(RbTriggerKind tk) {
    switch (tk) {
        case RB_TK_ACTIVATION: return RB_TSTR_ACTIVATION;
        case RB_TK_AUTO: return RB_TSTR_AUTO;
        case RB_TK_CONSTANT: return RB_TSTR_CONSTANT;
        case RB_TK_DEBUT: return RB_TSTR_DEBUT;
        case RB_TK_LIVE_START: return RB_TSTR_LIVE_START;
        case RB_TK_LIVE_SUCCESS: return RB_TSTR_LIVE_SUCCESS;
        default: return NULL;
    }
}

/* Mirror test_game.c:test_fire_trigger_core_seat's string-path enqueue using
   the card id + ability index from the trace op. Uses the string entry point
   that all production scans and the helpers call (rb_trigger_auto_ability),
   avoiding the separate by-index entry point. */
static int trace_enqueue_trigger_auto(GameState *g, int cid, int ab_idx,
                                      int seat, RbTriggerKind tk,
                                      const int *moved, int nm, int member_cid) {
    if (!g || cid < 0 || ab_idx < 0) return 0;
    const char *tt = trigger_token_for_kind(tk);
    if (!tt) return 0;
    Card c;
    memset(&c, 0, sizeof c);
    if (!rb_decode_card_by_index((uint32_t)cid, &c)) return 0;
    char card_no[128];
    card_no[0] = 0;
    const char *cn = rb_card_string(c.card_no_idx);
    if (cn) snprintf(card_no, sizeof card_no, "%s", cn);
    rb_free_card(&c);
    if (!card_no[0]) return 0;
    char *ability_id = NULL;
    if (ab_idx >= RB_GAINED_ABILITY_INDEX_BASE) {
        char tmp[192];
        snprintf(tmp, sizeof tmp, "%s_gained_%d", card_no,
                 ab_idx - RB_GAINED_ABILITY_INDEX_BASE);
        size_t n = strlen(tmp) + 1;
        ability_id = (char *)malloc(n);
        if (ability_id) memcpy(ability_id, tmp, n);
    } else {
        Ability ab;
        memset(&ab, 0, sizeof ab);
        if (!rb_decode_card_ability((uint32_t)cid, ab_idx, &ab)) return 0;
        if (ab.full_text) {
            size_t n_cn = strlen(card_no);
            size_t n_ft = strlen(ab.full_text);
            ability_id = (char *)malloc(n_cn + 1 + n_ft + 1);
            if (ability_id) {
                memcpy(ability_id, card_no, n_cn);
                ability_id[n_cn] = '_';
                memcpy(ability_id + n_cn + 1, ab.full_text, n_ft + 1);
            }
        }
        rb_free_ability(&ab);
    }
    if (!ability_id) return 0;
    rb_trigger_auto_ability(g, ability_id, tt, seat, card_no, cid,
                            moved, nm, member_cid);
    free(ability_id);
    return 1;
}

static void exec_a(TestGame *tg, const char *line, int *handled) {
    char buf[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", line);
    char *tok[16];
    int nt = 0;
    char *p = strtok(buf, " \t");
    while (p && nt < 16) { tok[nt++] = p; p = strtok(NULL, " \t"); }
    *handled = 1;
    last_c_ok = 1;
    if (nt < 2) { *handled = 0; return; }
    GameState *g = &tg->state;
    /* Direct fixture ops may reference card instances that never appeared in
     * a canonical SYNC block (e.g. activating_card set to a standalone
     * TestGame::id that was never placed in a zone). Rust now appends a
     * `maps=rid:card_no,...` token for every referenced direct-op card id so
     * C can resolve and create its own instance before executing the op. */
    for (int mi = 2; mi < nt; mi++) {
        if (strncmp(tok[mi], "maps=", 5) != 0) continue;
        char mbuf[TR2_LINE];
        snprintf(mbuf, sizeof mbuf, "%s", tok[mi] + 5);
        char *entry = mbuf;
        while (entry && *entry) {
            char *comma = strchr(entry, ',');
            if (comma) *comma = 0;
            char *colon = strchr(entry, ':');
            if (colon) {
                *colon = 0;
                int rid = atoi(entry);
                const char *cno = colon + 1;
                if (rid >= 0 && rid < TR2_MAX_RUST_ID && cno[0])
                    ensure_cid(tg, rid, cno);
            }
            entry = comma ? comma + 1 : NULL;
        }
    }

    if (!strcmp(tok[1], "play") || !strcmp(tok[1], "play_nb")) {
        if (nt < 5) { *handled = 0; return; }
        int rid = atoi(tok[2]);
        int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        int area = atoi(tok[3]), seat = atoi(tok[4]);
        if (cid < 0 || seat < 0 || seat > 1) { *handled = 0; return; }
        g->active = seat;
        RbSetupAction a;
        memset(&a, 0, sizeof a);
        a.type = RB_SETUP_ACT_PLAY_MEMBER_TO_STAGE;
        a.has_card_id = 1; a.card_id = cid;
        a.has_stage_area_index = 1; a.stage_area_index = area;
        /* `A play` mirrors Rust use_baton_touch: None (auto-detect occupied);
           `A play_nb` mirrors Some(false) (explicit non-baton, Q336). */
        a.use_baton_touch = !strcmp(tok[1], "play_nb") ? 0 : -1;
        a.n_card_indices = 0;
        last_c_ok = rb_setup_execute_action(g, &a) ? 1 : 0;
    } else if (!strcmp(tok[1], "play_double")) {
        if (nt < 7) { *handled = 0; return; }
        int rid = atoi(tok[2]);
        int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        int a1 = atoi(tok[3]), a2 = atoi(tok[4]), land = atoi(tok[5]), seat = atoi(tok[6]);
        int hi = find_hand_index(g, seat, cid);
        if (cid < 0 || hi < 0 || seat < 0 || seat > 1) { *handled = 0; return; }
        g->active = seat;
        last_c_ok = rb_play_double_baton_ex(g, seat, hi, a1, a2, land) ? 1 : 0;
    } else if (!strcmp(tok[1], "activate")) {
        if (nt < 4) { *handled = 0; return; }
        int rid = atoi(tok[2]), seat = atoi(tok[3]);
        int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        if (cid < 0 || seat < 0 || seat > 1) { *handled = 0; return; }
        g->active = seat;
        RbSetupAction a;
        memset(&a, 0, sizeof a);
        a.type = RB_SETUP_ACT_USE_ABILITY;
        a.has_card_id = 1; a.card_id = cid;
        last_c_ok = rb_setup_execute_action(g, &a) ? 1 : 0;
    } else if (!strcmp(tok[1], "fire_idx")) {
        if (nt < 4) { *handled = 0; return; }
        int cid = -1, ab_idx = atoi(tok[3]);
        if (strrchr(tok[2], '@')) {
            if (parse_card_token(tg, tok[2], &cid) != 1) cid = -1;
        } else {
            int rid = atoi(tok[2]);
            cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        }
        if (cid < 0 || ab_idx < 0) { *handled = 0; return; }
        check_declared_ability_slot(tg, cid, ab_idx, tok[2], "fire_idx");
        last_c_ok = test_fire_trigger_at_index(tg, cid, ab_idx) ? 1 : 0;
    } else if (!strcmp(tok[1], "activate_idx")) {
        /* A activate_idx <card_id> <ability_index> <seat> — Rust
         * try_activate_ability_index -> UseAbility with ability_index=Some(idx).
         * NOTE field order: tok[3] is ability_index, tok[4] is seat. */
        if (nt < 5) { *handled = 0; return; }
        int rid = atoi(tok[2]), ab_idx = atoi(tok[3]), seat = atoi(tok[4]);
        int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        if (cid < 0 || ab_idx < 0 || seat < 0 || seat > 1) { *handled = 0; return; }
        check_declared_ability_slot(tg, cid, ab_idx, tok[2], "activate_idx");
        g->active = seat;
        RbSetupAction a;
        memset(&a, 0, sizeof a);
        a.type = RB_SETUP_ACT_USE_ABILITY;
        a.has_card_id = 1; a.card_id = cid;
        a.has_ability_index = 1; a.ability_index = ab_idx;
        last_c_ok = rb_setup_execute_action(g, &a) ? 1 : 0;
    } else if (!strcmp(tok[1], "setlive")) {
        if (nt < 4) { *handled = 0; return; }
        int rid = atoi(tok[2]), seat = atoi(tok[3]);
        int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        if (cid < 0 || seat < 0 || seat > 1) { *handled = 0; return; }
        g->active = seat;
        RbSetupAction a;
        memset(&a, 0, sizeof a);
        a.has_card_id = 1; a.card_id = cid;
        /* Rust TestGame::set_live_card runs ActionType::SetLiveCard, which
         * dispatches to handle_set_live_card (moves the card hand -> live zone
         * directly). SELECT_LIVE_CARD is a different action: it only toggles
         * selected_cards[] and is confirmed later by CONFIRM_LIVE_CARD_SET. */
        a.type = RB_SETUP_ACT_SET_LIVE_CARD;
        last_c_ok = rb_setup_execute_action(g, &a) ? 1 : 0;
    } else if (!strcmp(tok[1], "pass")) {
        int seat = nt >= 3 ? atoi(tok[2]) : g->active;
        if (seat == 0 || seat == 1) g->active = seat;
        RbSetupAction a;
        memset(&a, 0, sizeof a);
        a.type = RB_SETUP_ACT_PASS;
        last_c_ok = rb_setup_execute_action(g, &a) ? 1 : 0;
    } else if (!strcmp(tok[1], "select")) {
        int idx[64];
        int n = (nt >= 3) ? parse_int_csv(tok[2], idx, 64) : 0;
        const RbChoice *pch = rb_get_pending_choice(g);
        if (pch && rb_choice_variant(pch) == RB_CHOICE_VAR_SELECT_CARD && n <= 1) {
            int cand_n = tr2_select_card_candidate_count(g, pch);
            int reject_empty = (n == 0 && !pch->allow_skip && cand_n > 0);
            int reject_oob = (n == 1 && (pch->has_filtered_indices || pch->filtered_indices.n > 0) &&
                              (idx[0] < 0 || idx[0] >= pch->filtered_indices.n));
            if (reject_empty || reject_oob) {
                /* Mirror Rust TestGame::select_via_generated (choices.rs:217-275):
                   no generated ChoiceSelect/ChoiceSkip action matches this answer. */
                last_c_ok = 0;
            } else {
                RbChoiceResult cr;
                rb_build_choice_result(pch, 0, 0, idx, n, &cr);
                last_c_ok = (rb_provide_choice_result(g, &cr) >= 0) ? 1 : 0;
            }
        } else {
            RbChoiceResult cr;
            rb_build_choice_result(pch, 0, 0, idx, n, &cr);
            last_c_ok = (rb_provide_choice_result(g, &cr) >= 0) ? 1 : 0;
        }
    } else if (!strcmp(tok[1], "resume")) {
        const char *sel = nt >= 3 ? tok[2] : "-";
        const char *csv = nt >= 4 ? tok[3] : "-";
        int idx[64];
        int n = parse_int_csv(csv, idx, 64);
        int has_sel = strcmp(sel, "-") != 0;
        if (g->pending_loop_protocol) {
            /* Rule 12-1 protocol: 0 = Stop (draw), 1 = Continue. */
            rb_resolve_loop_protocol(g, has_sel ? atoi(sel) : 0);
            last_c_ok = 1;
        } else {
            RbChoiceResult cr;
            rb_build_choice_result(rb_get_pending_choice(g), has_sel,
                                   has_sel ? atoi(sel) : 0, idx, n, &cr);
            last_c_ok = (rb_provide_choice_result(g, &cr) >= 0) ? 1 : 0;
        }
    } else if (!strcmp(tok[1], "trigger_auto_idx")) {
        /* Rust: direct GameState::trigger_auto_ability (test fixture calls not
           wrapped in a TestGame action). Tokens:
           rid ab_idx seat trigger_key moved_csv|- member_rid|- activating_rid|- */
        if (nt < 8) { *handled = 0; return; }
        int rid = atoi(tok[2]);
        int ab_idx = atoi(tok[3]);
        int seat = atoi(tok[4]);
        RbTriggerKind tk = trigger_kind_from_trace_key(tok[5]);
        int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        int moved[16];
        int nm = 0;
        if (strcmp(tok[6], "-")) {
            int rids[16];
            int nr = parse_int_csv(tok[6], rids, 16);
            for (int i = 0; i < nr && i < 16; i++) {
                int mcid = (rids[i] >= 0 && rids[i] < TR2_MAX_RUST_ID) ? c_of_rust[rids[i]] : -1;
                if (mcid >= 0) moved[nm++] = mcid;
            }
        }
        int member_rid = atoi(tok[7]);
        int member_cid = (member_rid >= 0 && member_rid < TR2_MAX_RUST_ID)
                             ? c_of_rust[member_rid] : -1;
        if (nt >= 9) {
            int ac_rid = atoi(tok[8]);
            g->activating_card = (ac_rid >= 0 && ac_rid < TR2_MAX_RUST_ID)
                                     ? c_of_rust[ac_rid] : -1;
        }
        /* Rust's AbilityQueueEntry snapshots `recently_appeared_cards` at
           enqueue time (trigger.rs:287 -> trigger_appeared_cards). A direct
           trigger_auto_idx op carries that snapshot as `ap=<rust_id,...>`
           so the C entry gets the same event context without importing
           hidden state from a later action's S block. */
        rb_i16vec_clear(&g->recently_appeared);
        for (int k = 9; k < nt; k++) {
            if (strncmp(tok[k], "ap=", 3)) continue;
            int arids[256];
            int na = parse_int_csv(tok[k] + 3, arids, 256);
            for (int j = 0; j < na; j++) {
                int acid = (arids[j] >= 0 && arids[j] < TR2_MAX_RUST_ID)
                               ? c_of_rust[arids[j]] : -1;
                if (acid >= 0) rb_i16vec_push(&g->recently_appeared, acid);
            }
        }
        if (cid < 0 || ab_idx < 0 || tk == RB_TK_COUNT || seat < 0 || seat > 1) {
            *handled = 0;
            return;
        }
        if (!trace_enqueue_trigger_auto(g, cid, ab_idx, seat, tk,
                                        nm ? moved : NULL, nm, member_cid)) {
            *handled = 0;
            return;
        }
    } else if (!strcmp(tok[1], "process_pending")) {
        /* Rust: direct GameState::process_pending_auto_abilities call. */
        if (nt < 3) { *handled = 0; return; }
        int seat = atoi(tok[2]);
        if (nt >= 4) {
            int ac_rid = atoi(tok[3]);
            g->activating_card = (ac_rid >= 0 && ac_rid < TR2_MAX_RUST_ID)
                                     ? c_of_rust[ac_rid] : -1;
        }
        rb_process_pending_auto_abilities_for_player(g, seat);
    } else if (!strcmp(tok[1], "scan_auto")) {
        if (nt < 3) { *handled = 0; return; }
        int seat = atoi(tok[2]);
        rb_trigger_auto_abilities_for_player(g, seat);
    } else if (!strcmp(tok[1], "scan_autos_both")) {
        /* Rust helpers::scan_autos_both scans and resolves both seats, answers
         * one ordering/target prompt with option 0, then skips any remaining
         * SelectAutoAbility prompts. Previously this helper was untraced and
         * its entire engine transition was imported as a fixture SYNC. */
        for (int seat = 0; seat < 2; seat++) {
            rb_trigger_auto_abilities_for_player(g, seat);
            rb_process_pending_auto_abilities_for_player(g, seat);
        }
        if (rb_has_pending_choice(g)) {
            int variant = rb_choice_variant(rb_get_pending_choice(g));
            if (variant == RB_CHOICE_VAR_SELECT_AUTO_ABILITY ||
                variant == RB_CHOICE_VAR_SELECT_TARGET) {
                int idx = 0;
                RbChoiceResult cr;
                rb_build_choice_result(rb_get_pending_choice(g), 1, 0, &idx, 1, &cr);
                rb_provide_choice_result(g, &cr);
            }
        }
        int guard = 0;
        RbChoiceResult skip_cr;
        memset(&skip_cr, 0, sizeof skip_cr);
        skip_cr.kind = RB_CR_SKIP;
        while (rb_has_pending_choice(g) && guard++ < 1000) {
            if (rb_choice_variant(rb_get_pending_choice(g)) == RB_CHOICE_VAR_SELECT_AUTO_ABILITY) {
                rb_provide_choice_result(g, &skip_cr);
            } else break;
        }
    } else if (!strcmp(tok[1], "scan_live_start")) {
        if (nt < 3) { *handled = 0; return; }
        int seat = atoi(tok[2]);
        rb_trigger_live_start(g, seat);
    } else if (!strcmp(tok[1], "scan_live_success")) {
        if (nt < 3) { *handled = 0; return; }
        int seat = atoi(tok[2]);
        rb_trigger_live_success(g, seat);
    } else if (!strcmp(tok[1], "check_timing")) {
        rb_check_timing(g);
    } else if (!strcmp(tok[1], "move_live_success")) {
        if (nt < 4) { *handled = 0; return; }
        g->p1_live_won = atoi(tok[2]) != 0;
        g->p2_live_won = atoi(tok[3]) != 0;
        rb_move_live_to_success_and_handle_wins(g);
    } else if (!strcmp(tok[1], "record_boundary")) {
        if (nt < 3) { *handled = 0; return; }
        rb_record_action_boundary(g, atoi(tok[2]));
    } else if (!strcmp(tok[1], "advance_phase")) {
        rb_advance_phase(g);
    } else if (!strcmp(tok[1], "drain")) {
        /* Mirror Rust drain_auto_ability_choices: while SelectAutoAbility,
         * answer Skip. */
        int guard = 0;
        last_c_ok = 1;
        RbChoiceResult skip_cr;
        memset(&skip_cr, 0, sizeof skip_cr);
        skip_cr.kind = RB_CR_SKIP;
        while (rb_has_pending_choice(g) && guard++ < 1000) {
            if (rb_choice_variant(rb_get_pending_choice(g)) == RB_CHOICE_VAR_SELECT_AUTO_ABILITY) {
                rb_provide_choice_result(g, &skip_cr);
            } else break;
        }
    } else {
        *handled = 0;
    }
}

static void eval_check(TestGame *tg, const char *check_line, Tr2Stats *st, const char *trace_path) {
    char buf[TR2_LINE], xb[TR2_LINE];
    snprintf(buf, sizeof buf, "%s", check_line);
    snprintf(xb, sizeof xb, "%s", last_xspec);
    char *xt[16], *ct[32];
    int xnt = 0, cnt = 0;
    for (char *p = strtok(xb, " \t"); p && xnt < 16; p = strtok(NULL, " \t")) xt[xnt++] = p;
    for (char *p = strtok(buf, " \t"); p && cnt < 32; p = strtok(NULL, " \t")) ct[cnt++] = p;
    if (cnt < 5 || xnt < 1) return;
    const char *expected = ct[cnt - 1];
    char actual[256] = "?";
    GameState *g = &tg->state;
    if (!strcmp(xt[0], "hand") && xnt >= 2) {
        int pl = atoi(xt[1]) - 1;
        if (pl >= 0 && pl <= 1) snprintf(actual, sizeof actual, "%d", g->p[pl].hand.n);
    } else if (!strcmp(xt[0], "energy") && xnt >= 2) {
        int pl = atoi(xt[1]) - 1;
        if (pl >= 0 && pl <= 1) snprintf(actual, sizeof actual, "%d", g->p[pl].energy_active);
    } else if (!strcmp(xt[0], "blade") && xnt >= 2) {
        int rid = atoi(xt[1]);
        int cid = (rid >= 0 && rid < TR2_MAX_RUST_ID) ? c_of_rust[rid] : -1;
        if (cid >= 0) snprintf(actual, sizeof actual, "%d", test_get_blade_modifier(tg, cid));
        /* A hooked assert may inspect a card instance Rust created but that
           has not appeared in any state block yet (hs_pb1_009 asserts the
           printed-blade precondition BEFORE staging the card, so no S block
           carries `@11709` and the C replay has no instance for it). With no
           C instance there is no modifier-ledger entry, so the effective
           modifier is 0 — an expected non-zero still fails honestly. */
        else if (rid >= 0) snprintf(actual, sizeof actual, "0");
    } else if (!strcmp(xt[0], "stage") && xnt >= 3) {
        int pl = atoi(xt[1]) - 1, a = atoi(xt[2]);
        if (pl >= 0 && pl <= 1 && a >= 0 && a < RB_STAGE_SIZE) {
            int cid = g->p[pl].stage[a];
            if (cid < 0) snprintf(actual, sizeof actual, "null");
            else {
                int rid = (cid < RB_MAX_CARD_IDS) ? rust_of_c[cid] : -1;
                snprintf(actual, sizeof actual, "%d", rid);
            }
        }
    } else if (!strcmp(xt[0], "pending")) {
        const char *t = test_pending_choice_type(tg);
        snprintf(actual, sizeof actual, "%s", (t && *t) ? t : "none");
    }
    if (!strcmp(actual, expected)) st->checks_ok++;
    else {
        st->checks_fail++;
        if (st->diffs_printed < TR2_MAX_DIFF_PER_FILE || verbose_flag) {
            printf("DIFF\t%s\tCHECK %s spec='%s' c_actual=%s expected=%s\n",
                   trace_path, ct[1], last_xspec, actual, expected);
            st->diffs_printed++;
        }
    }
}

static int is_identity_pf_for_choice(GameState *g, const RbChoice *ch, const char *pf_csv) {
    if (!g || !ch || ch->kind != RB_CHOICE_SELECT_CARD || !pf_csv) return 0;
    int zlen = -1;
    int pl = (ch->actor == 0 || ch->actor == 1) ? ch->actor : g->active;
    if (ch->target_player_id && ch->target_player_id[0] && !strcmp(ch->target_player_id, "opponent")) pl ^= 1;
    const char *z = rb_cstr(ch->zone);
    if (!strcmp(z, "revealed_cards")) zlen = g->revealed.n;
    else if (!strcmp(z, "live_card_zone")) zlen = g->p[pl].live.n;
    else if (!strcmp(z, "energy_zone")) zlen = g->p[pl].energy.n;
    else if (!strcmp(z, "stage")) {
        int occ = 0;
        for (int a = 0; a < RB_STAGE_SIZE; a++)
            if (g->p[pl].stage[a] >= 0) occ++;
        zlen = (occ == RB_STAGE_SIZE) ? RB_STAGE_SIZE : -1;
    } else {
        RbBag *b = zone_bag(g, pl, z);
        if (b) zlen = b->n;
    }
    if (zlen <= 0) return 0;
    char idbuf[TR2_LINE];
    int w = 0;
    for (int i = 0; i < zlen; i++)
        w += snprintf(idbuf + w, (w < TR2_LINE) ? (size_t)(TR2_LINE - w) : 0, "%s%d", i ? "," : "", i);
    return strcmp(pf_csv, idbuf) == 0;
}

static int compare_s_block(TestGame *tg, char **exp, int n_exp, int is_sync,
                           int since_action, Tr2Stats *st) {
    static char exp_norm[TR2_MAX_BLOCK][TR2_LINE];
    static char act_raw[TR2_MAX_BLOCK][TR2_LINE];
    static char act_norm[TR2_MAX_BLOCK][TR2_LINE];
    const RbChoice *live_ch = rb_has_pending_choice(&tg->state) ? rb_get_pending_choice(&tg->state) : NULL;
    int ne = 0, na = 0;
    for (int i = 0; i < n_exp && ne < TR2_MAX_BLOCK; i++) {
        normalize_line(exp[i], exp_norm[ne], TR2_LINE, is_sync);
        if (!strncmp(exp_norm[ne], "PF ", 3) && is_identity_pf_for_choice(&tg->state, live_ch, exp_norm[ne] + 3))
            exp_norm[ne][0] = 0;
        if (exp_norm[ne][0]) ne++;
    }
    int n_act_raw = dump_live_lines(tg, act_raw, TR2_MAX_BLOCK);
    for (int i = 0; i < n_act_raw && na < TR2_MAX_BLOCK; i++) {
        normalize_line(act_raw[i], act_norm[na], TR2_LINE, is_sync);
        if (!strncmp(act_norm[na], "PF ", 3) && is_identity_pf_for_choice(&tg->state, live_ch, act_norm[na] + 3))
            act_norm[na][0] = 0;
        if (act_norm[na][0]) na++;
    }
    qsort(exp_norm, ne, TR2_LINE, cmp_str);
    qsort(act_norm, na, TR2_LINE, cmp_str);

    int eq = (ne == na);
    int first_diff = -1;
    int m = (ne < na) ? ne : na;
    for (int i = 0; i < m; i++) {
        if (strcmp(exp_norm[i], act_norm[i])) { eq = 0; if (first_diff < 0) first_diff = i; break; }
    }
    if (eq) {
        if (first_diff < 0 && ne != na) { eq = 0; first_diff = 0; }
    }
    if (eq) {
        if (is_sync) st->sync_ok++;
        else if (since_action) st->actions_ok++;
        return 0;
    }

    if (is_sync) st->sync_bad++;
    else if (since_action) st->actions_fail++;
    else st->idle_bad++;

    int budget = verbose_flag ? 50 : 12;
    if ((st->diffs_printed < TR2_MAX_DIFF_PER_FILE || verbose_flag) && budget > 0) {
        printf("DIFF\t%s\t%s block (exp_lines=%d got_lines=%d) after %s\n",
               st->path, is_sync ? "SYNC round-trip FAIL" : "state MISMATCH", ne, na, last_a);
        /* Print the SET difference of the two sorted line arrays (expected
           only / got only), not positional pairs: one extra line shifts every
           later pair and makes unrelated lines look like they disagree. */
        int shown = 0;
        int i = 0, j = 0;
        while ((i < ne || j < na) && shown < budget) {
            int c = (i < ne && j < na) ? strcmp(exp_norm[i], act_norm[j])
                                       : (i < ne ? -1 : 1);
            if (c == 0) { i++; j++; continue; }
            if (c < 0) {
                printf("DIFF\t%s\t  expected only: %s\n", st->path, exp_norm[i]);
                i++;
            } else {
                printf("DIFF\t%s\t  got only:      %s\n", st->path, act_norm[j]);
                j++;
            }
            shown++;
        }
        st->diffs_printed += shown + 1;
    }
    return 1;
}

/* Returns 1 when every line of the file was produced (used by caller; exit
 * status is always 0 so a crash is distinguishable from a clean report). */
static void run_trace_file(const char *path, int resync) {
    FILE *f = fopen(path, "rb");
    if (!f) {
        printf("RESULT\t%s\tCRASH_OPEN\tactions_ok=0 actions_fail=0 ar_mismatch=0 sync_ok=0 sync_bad=0 checks_ok=0 checks_fail=0 ops=0 ops_skipped=1 blocked_steps=0 resyncs=0\n", path);
        fflush(stdout);
        return;
    }
    /* Growable line table: concatenated traces from unnamed worker threads
       (`unknown.trace`) can exceed any fixed cap; a cap silently truncated the
       tail mid-block and judged a partial state against the live engine. */
    char **lines = NULL;
    size_t lines_cap = 0;
    int nlines = 0;
    char tmp[TR2_LINE];
    while (fgets(tmp, sizeof tmp, f)) {
        tmp[strcspn(tmp, "\r\n")] = 0;
        size_t l = strlen(tmp);
        while (l > 0 && tmp[l - 1] == ' ') tmp[--l] = 0;
        if ((size_t)nlines == lines_cap) {
            lines_cap = lines_cap ? lines_cap * 2 : 4096;
            char **grown = realloc(lines, lines_cap * sizeof *lines);
            if (!grown) {
                fprintf(stderr, "FATAL: out of memory reading trace %s\n", path);
                fclose(f);
                for (int i = 0; i < nlines; i++) free(lines[i]);
                free(lines);
                return;
            }
            lines = grown;
        }
        lines[nlines] = xstrdup(tmp);
        nlines++;
    }
    fclose(f);

    test_card_copy_pool_reset();
    reset_maps();
    static TestGame tg;
    test_game_new(&tg);
    memset(card_no_cache, 0, sizeof card_no_cache);
    last_a[0] = 0; snprintf(last_a, sizeof last_a, "(initial)");
    last_xspec[0] = 0;
    last_c_ok = 1;

    Tr2Stats st;
    memset(&st, 0, sizeof st);
    snprintf(st.path, sizeof st.path, "%s", path);

    int expect_block = 0;      /* an A op was seen since the last S block */
    int sync_next_block = 0;   /* the next S block belongs to a SYNC marker */
    int poison_since_s = 0;    /* an unexecuted op happened since last S */
    int ar_valid = 0;          /* last A op actually executed unpoisoned */
    int prompt_missing = 0;    /* C lacks Rust's open prompt (post-SYNC/resync) */

    for (int i = 0; i < nlines; i++) {
        const char *s = lines[i];
        while (*s == ' ' || *s == '\t') s++;
        if (!*s || *s == '#') continue;
        if (!strcmp(s, "V 2")) {
            /* A trace file is appended per thread and may contain several
             * sequential TestGame lifetimes (# test ... / V 2 headers).
             * Each TestGame owns a fresh i16 ID namespace, so drop all
             * rust_id -> cid mappings and return C copies to the pool. */
            test_card_copy_pool_reset();
            reset_maps();
            memset(card_no_cache, 0, sizeof card_no_cache);
            rb_mods_free(&tg.state.mods);
            rb_si16_free(&tg.state.live_pre_score[0]);
            rb_si16_free(&tg.state.live_pre_score[1]);
            rb_queue_clear(&tg.state.queue);
            rb_resolver_state_free(&tg.state.inline_resolver);
            rb_selected_cards_free(&tg.state);
            rb_gained_store_free(&tg.state);
            rb_i16vec_free(&tg.state.cards_activated_this_turn);
            rb_i16vec_free(&tg.state.cards_paid_cost_this_turn);
            rb_i16vec_free(&tg.state.revealed_cost_cards);
            rb_i16vec_free(&tg.state.performance_resume_yell_cards);
            rb_i16vec_free(&tg.state.resolution_owners);
            rb_reveal_snap_free(&tg.state.initial_yell_reveals);
            rb_reveal_snap_free(&tg.state.re_yell_reveals);
            rb_revealed_free(&tg.state);
            test_game_new(&tg);
            /* helpers/mod.rs:334-341 — TestGame::new seeds Rust's thread-local
               xorshift32 with TRACE_RNG_SEED (0x5EED_2026) when trace mode is
               live. `V 2` opens a fresh TestGame lifetime, so mirror the seed
               here; otherwise every trace in a manifest inherits the drifted
               stream from the previous trace (or rng_state=0 on the first). */
            rb_seed(0x5EED2026u);
            last_a[0] = 0; snprintf(last_a, sizeof last_a, "(initial)");
            last_xspec[0] = 0;
            last_c_ok = 1;
            ar_valid = 0;
            prompt_missing = 0;
            expect_block = 0;
            sync_next_block = 0;
            poison_since_s = 0;
            continue;
        }

        if (!strcmp(s, "SYNC")) {
            sync_next_block = 1;
            continue;
        }
        if (!strncmp(s, "ID ", 3)) {
            /* Explicit rust_id -> card_no binding from TestGame::consume_id. */
            int rid = -1;
            char cno[128] = {0};
            if (sscanf(s + 3, "%d %127s", &rid, cno) == 2)
                ensure_cid(&tg, rid, cno);
            continue;
        }
        if (s[0] == 'S' && (s[1] == 0 || s[1] == ' ' || s[1] == '\t')) {
            int lo = i + 1, hi = lo;
            while (hi < nlines) {
                const char *t = lines[hi];
                while (*t == ' ' || *t == '\t') t++;
                if (!*t || *t == '#') { hi++; continue; }
                if ((t[0] == 'S' && (!t[1] || t[1] == ' ' || t[1] == '\t'))
                    || !strncmp(t, "A ", 2) || !strcmp(t, "A")
                    || !strncmp(t, "R ", 2)
                    || !strcmp(t, "SYNC") || !strcmp(t, "V 2")
                    || !strncmp(t, "AR ", 3)
                    || !strncmp(t, "ID ", 3)
                    || !strncmp(t, "X ", 2) || !strncmp(t, "CHECK ", 6)) break;
                hi++;
            }
            char *blk[TR2_MAX_BLOCK];
            int nb = 0;
            for (int k = lo; k < hi && nb < TR2_MAX_BLOCK; k++) {
                const char *t = lines[k];
                while (*t == ' ' || *t == '\t') t++;
                if (*t && *t != '#') blk[nb++] = (char *)t;
            }
            if (sync_next_block) {
                /* A fixture that pokes state while a prompt is open emits SYNC
                 * before the answer. If C's live prompt already matches Rust's,
                 * import the canonical state as a delta so the paused ability
                 * queue/choice/resolver survive the mutation; the following
                 * action block still verifies C's answer against Rust. */
                if (rb_has_pending_choice(&tg.state) && prompt_matches_live(&tg, blk, nb)) {
                    apply_delta_block(&tg, blk, nb, &st);
                } else {
                    load_block(&tg, blk, nb, &st, 1);
                }
                compare_s_block(&tg, blk, nb, 1, 0, &st);
                prompt_missing = !prompt_matches_live(&tg, blk, nb);
                if (getenv("RB_LIVE_TRACE")) {
                    char lv[256]; tr2_pd_body(&tg, lv, sizeof lv);
                    fprintf(stderr, "[SYNC-PROMPT] line=%d missing=%d live=%s\n", i + 1, prompt_missing, lv);
                }
                sync_next_block = 0;
                expect_block = 0;
                poison_since_s = 0;
            } else {
                if (poison_since_s) {
                    st.blocked_steps++;
                    /* Unexecuted op: never judge or count a pass; resync to Rust's state. */
                    if (resync) { load_block(&tg, blk, nb, &st, 0); st.resyncs++; prompt_missing = !prompt_matches_live(&tg, blk, nb); }
                } else if (expect_block && prompt_missing) {
                    /* Rust's prompt came from an untraced fixture action imported
                     * via SYNC; C has no matching open prompt to answer. Count
                     * honestly as blocked (PARTIAL), never as C pass or C fail. */
                    if (getenv("RB_LIVE_TRACE")) {
                        char lv[256]; tr2_pd_body(&tg, lv, sizeof lv);
                        fprintf(stderr, "[BLOCKED-PROMPT] line=%d after=%s live=%s\n", i + 1, last_a, lv);
                    }
                    st.blocked_steps++;
                    st.prompt_blocked++;
                    if (resync) { load_block(&tg, blk, nb, &st, 0); st.resyncs++; prompt_missing = !prompt_matches_live(&tg, blk, nb); }
                } else {
                    int mismatched = compare_s_block(&tg, blk, nb, 0, expect_block, &st);
                    /* Only resync after action-block failures (an idle checkpoint that
                     * mismatches is resynced too so it cannot cascade). */
                    if (mismatched && resync) {
                        load_block(&tg, blk, nb, &st, 0); st.resyncs++;
                    }
                    if (prompt_missing) prompt_missing = !prompt_matches_live(&tg, blk, nb);
                }
                expect_block = 0;
                poison_since_s = 0;
            }
            i = hi - 1;
            continue;
        }
        if (!strncmp(s, "A ", 2) || !strcmp(s, "A")) {
            int handled = 0;
            int prior_poison = poison_since_s;
            snprintf(last_a, sizeof last_a, "%s", s);
            exec_a(&tg, s, &handled);
            st.ops++;
            expect_block = 1;
            ar_valid = (handled && !prior_poison);
            if (!handled) {
                st.ops_skipped++;
                poison_since_s = 1;
            }
        } else if (!strcmp(s, "R recalc") || !strcmp(s, "R recalc_sz")) {
            /* Trace-v2 direct-recompute ops. Rust calls
             * `recalculate_constants()` or `evaluate_success_zone_constant_abilities()`
             * directly (no `A` op) in ~800 unit tests; the Rust hook emits
             * `SYNC` + `S <pre>` + `R recalc[ _sz]` + `S <post>`. The SYNC
             * already imported Rust's pre-recompute canonical state into C, so
             * run C's matching constant pass and let the following `S` block
             * verify C's live dump against Rust's post state — a genuine engine
             * transition instead of a fixture import (SETUP_ONLY).
             *
             * The two ops are distinct because they clear different maps:
             * `R recalc_sz` clears mods.need_heart[] first (as_long_as
             * semantics on success-zone constant requirements), while
             * `R recalc` withdraws only the constant_* ledgers and keeps
             * live_start/one-shot need-heart grants.
             *
             * load_block() imports Rust's hidden constant-ownership ledgers
             * verbatim from the `CL` lines of the SYNC block, alongside the
             * absolute committed M totals. No heuristic seeding is needed:
             * the recompute withdraws exactly what Rust owns and reapplies
             * the fresh scan, so temporary grants survive and stale constants
             * are withdrawn. */
            if (!strcmp(s, "R recalc_sz"))
                rb_evaluate_success_zone_constant_abilities(&tg.state);
            else
                rb_recalc_constants(&tg.state);
            st.ops++;
            expect_block = 1;
            ar_valid = 0;
            snprintf(last_a, sizeof last_a, "%s", s);
        } else if (!strncmp(s, "AR ", 3)) {
            int exp_ok = !strcmp(s + 3, "ok");
            if (ar_valid) {
                st.ar_checks++;
            }
            if (ar_valid && exp_ok != last_c_ok) {
                st.ar_mismatch++;
                if (st.diffs_printed < TR2_MAX_DIFF_PER_FILE || verbose_flag) {
                    printf("DIFF\t%s\tAR mismatch after %s: rust_ok=%d c_ok=%d\n", path, last_a, exp_ok, last_c_ok);
                    st.diffs_printed++;
                }
            }
            ar_valid = 0;
        } else if (!strncmp(s, "X ", 2)) {
            snprintf(last_xspec, sizeof last_xspec, "%s", s + 2);
        } else if (!strncmp(s, "CHECK ", 6)) {
            eval_check(&tg, s, &st, path);
        }
    }

    for (int i = 0; i < nlines; i++) free(lines[i]);
    free(lines);

    const char *status;
    int bad = st.actions_fail + st.ar_mismatch + st.sync_bad + st.checks_fail + st.idle_bad;
    if (bad > 0) status = "DIVERGED";
    else if (st.ops_skipped > 0 || st.blocked_steps > 0 || st.load_missing > 0) status = "PARTIAL";
    else if (st.actions_ok == 0) status = "SETUP_ONLY";
    else status = "PASS";

    printf("RESULT\t%s\t%s\tactions_ok=%d actions_fail=%d ar_mismatch=%d sync_ok=%d sync_bad=%d "
           "checks_ok=%d checks_fail=%d ops=%d ops_skipped=%d blocked_steps=%d resyncs=%d load_missing=%d prompt_blocked=%d te_unsupported=%d\n",
           path, status, st.actions_ok, st.actions_fail, st.ar_mismatch, st.sync_ok, st.sync_bad,
           st.checks_ok, st.checks_fail, st.ops, st.ops_skipped, st.blocked_steps, st.resyncs, st.load_missing, st.prompt_blocked, st.te_unsupported);
    fflush(stdout);
}

int main(int argc, char **argv) {
    if (getenv("RB_ABILITY_DEBUG")) rb_ability_debug_set(1);
    tr2_compare_mask_init();
    int resync = 1;
    const char *manifest = NULL;
    const char *data_dir = NULL;
    char **paths = NULL;
    int npaths = 0, cap_paths = 0;
    for (int i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "--verbose") || !strcmp(argv[i], "-v")) verbose_flag = 1;
        else if (!strcmp(argv[i], "--no-resync")) resync = 0;
        else if (!strcmp(argv[i], "--data-dir") && i + 1 < argc) data_dir = argv[++i];
        else if (!strcmp(argv[i], "--manifest") && i + 1 < argc) manifest = argv[++i];
        else {
            if (npaths == cap_paths) { cap_paths = cap_paths ? cap_paths * 2 : 64; paths = realloc(paths, cap_paths * sizeof(char *)); }
            paths[npaths++] = argv[i];
        }
    }
    if (manifest) {
        FILE *mf = fopen(manifest, "r");
        if (!mf) { fprintf(stderr, "cannot open manifest %s\n", manifest); return 2; }
        char line[1024];
        while (fgets(line, sizeof line, mf)) {
            line[strcspn(line, "\r\n")] = 0;
            if (!line[0]) continue;
            if (npaths == cap_paths) { cap_paths = cap_paths ? cap_paths * 2 : 64; paths = realloc(paths, cap_paths * sizeof(char *)); }
            paths[npaths++] = xstrdup(line);
        }
        fclose(mf);
    }
    if (npaths == 0) { fprintf(stderr, "usage: trace_replay [--verbose] [--no-resync] [--data-dir DIR] <trace>... | --manifest FILE\n"); return 2; }
    /* Card database must be loaded once before any card lookup (otherwise
     * g_cards_blob is NULL and rb_find_card_by_no returns -1 for everything). */
    int loaded = -1;
    if (data_dir) loaded = rb_load(data_dir);
    if (loaded != 0) loaded = rb_load("src");
    if (loaded != 0) loaded = rb_load("../cards/build");
    if (loaded != 0) loaded = rb_load("engine_c_wip/src");
    if (loaded != 0) loaded = rb_load("cards/build");
    if (loaded != 0) {
        fprintf(stderr, "FATAL: rb_load failed to load card database (run from engine_c_wip or pass --data-dir)\n");
        return 3;
    }
    for (int i = 0; i < npaths; i++) run_trace_file(paths[i], resync);
    if (s_ability_slot_oob)
        fprintf(stderr, "[ABILITY_SLOT_OOB_TOTAL] count=%d traces=%d\n", s_ability_slot_oob, npaths);
    return 0;
}
