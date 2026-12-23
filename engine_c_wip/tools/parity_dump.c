/* parity_dump.c -- C side of the Rust/C differential oracle.
 *
 * Usage:
 *   rb_engine_parity_dump --deck1 FILE --deck2 FILE [--seed N]
 *                         [--script FILE] [--out FILE]
 *
 * Deck files are one card per line, "QTY CARD_NO" (a leading "QTYx" and
 * # / // comments are accepted) -- the same grammar the Rust twin
 * (engine/src/bin/parity_dump.rs) reads.
 *
 * Setup is the PRODUCTION path (rb_init_game_from_built_decks), not the test
 * shim: see docs/PARITY_HARNESS_DESIGN.md section 6. Neither engine shuffles in
 * dump mode (rb_set_deterministic_deck_order), because they do not share an
 * RNG (section 7). Output is the normalized JSONL contract in that document.
 *
 * Script actions (one per line, # comments):
 *   rps <p1> <p2>          rock|paper|scissors
 *   attacker first|second
 *   mulligan skip
 *   play <card_no> <area>  0=left 1=center 2=right
 *   pass
 *   end_turn
 */
#include "rabuka.h"
#include "deck_builder.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAX_DECK 256
#define MAX_TOKENS 8

static void jstr(FILE *f, const char *s) {
    fputc('"', f);
    for (; s && *s; s++) {
        unsigned char c = (unsigned char)*s;
        if (c == '"' || c == '\\') { fputc('\\', f); fputc(c, f); }
        else if (c < 0x20) fprintf(f, "\\u%04x", c);
        else fputc(c, f);
    }
    fputc('"', f);
}

static const char *cid_no(int cid, char *buf, size_t cap) {
    Card c;
    if (cid < 0 || !rb_decode_card_by_index((uint32_t)cid, &c)) {
        snprintf(buf, cap, "#%d", cid);
        return buf;
    }
    snprintf(buf, cap, "%s", rb_card_string(c.card_no_idx));
    rb_free_card(&c);
    return buf;
}

static void jbag(FILE *f, const RbBag *b) {
    fputc('[', f);
    for (int i = 0; i < b->n; i++) {
        char buf[64];
        if (i) fputc(',', f);
        jstr(f, cid_no(b->cards[i], buf, sizeof buf));
    }
    fputc(']', f);
}

/* Phase names match the Rust enum's Debug names, which is what the Rust twin
   emits -- not rb_phase_name's UI strings. */
static const char *phase_name(int phase) {
    switch (phase) {
        case RB_PHASE_RPS:              return "RockPaperScissors";
        case RB_PHASE_OPENING:          return "ChooseFirstAttacker";
        case RB_PHASE_MULLIGAN_FIRST:   return "MulliganFirstAttacker";
        case RB_PHASE_MULLIGAN_SECOND:  return "MulliganSecondAttacker";
        case RB_PHASE_ACTIVE:           return "Active";
        case RB_PHASE_ENERGY:           return "Energy";
        case RB_PHASE_DRAW:             return "Draw";
        case RB_PHASE_MAIN:             return "Main";
        case RB_PHASE_LIVE_SET:         return "LiveCardSetFirstAttacker";
        case RB_PHASE_LIVE_SET_SECOND:  return "LiveCardSetSecondAttacker";
        case RB_PHASE_PERFORMANCE:      return "FirstAttackerPerformance";
        case RB_PHASE_PERFORMANCE_SECOND: return "SecondAttackerPerformance";
        case RB_PHASE_VICTORY:          return "LiveVictoryDetermination";
        default:                       return "Done";
    }
}

static void dump_player(FILE *f, const GameState *g, int pl) {
    const RbPlayer *P = &g->p[pl];
    fputs("{\"stage\":[", f);
    for (int a = 0; a < RB_STAGE_SIZE; a++) {
        char buf[64];
        if (a) fputc(',', f);
        fputs("{\"card\":", f);
        if (P->stage[a] < 0) fputs("null", f);
        else jstr(f, cid_no(P->stage[a], buf, sizeof buf));
        fputs(",\"under\":", f);
        jbag(f, &P->under_cards[a]);
        fputc('}', f);
    }
    fputs("],\"hand\":", f);       jbag(f, &P->hand);
    fputs(",\"deck\":", f);        jbag(f, &P->deck);
    fputs(",\"discard\":", f);     jbag(f, &P->discard);
    fputs(",\"energy\":", f);      jbag(f, &P->energy);
    fputs(",\"energy_deck\":", f); jbag(f, &P->energy_deck);
    fputs(",\"live\":", f);        jbag(f, &P->live);
    fputs(",\"success\":", f);     jbag(f, &P->success);
    fputc('}', f);
}

/* Rust derives active_player() from the phase (game_state/mod.rs:967); C also
   stores g->active, which is not resynced during the mulligan windows. The
   dump compares the DERIVED seat so both sides mean the same thing. */
static int active_seat(const GameState *g) {
    switch (g->phase) {
        case RB_PHASE_MULLIGAN_FIRST:
        case RB_PHASE_LIVE_SET:
        case RB_PHASE_PERFORMANCE:
        case RB_PHASE_VICTORY:
            return g->first_attacker;
        case RB_PHASE_MULLIGAN_SECOND:
        case RB_PHASE_LIVE_SET_SECOND:
        case RB_PHASE_PERFORMANCE_SECOND:
            return g->second_attacker;
        default:
            return g->active;
    }
}

static void dump_state(FILE *f, const GameState *g) {
    fprintf(f,
            "{\"turn\":%d,\"phase\":", g->turn);
    jstr(f, phase_name(g->phase));
    fprintf(f,
            ",\"active\":%d,\"first\":%d,\"second\":%d,\"winner\":%d,\"p\":[",
            active_seat(g), g->first_attacker, g->second_attacker, g->winner);
    dump_player(f, g, 0);
    fputc(',', f);
    dump_player(f, g, 1);
    fprintf(f, "],\"queue\":{\"pending\":%s}}",
            rb_has_pending_choice(g) ? "true" : "false");
}

static int g_seq;
static FILE *g_out;

static void dump_record(const char *kind, const char *action, const GameState *g) {
    fprintf(g_out, "{\"seq\":%d,\"kind\":", g_seq++);
    jstr(g_out, kind);
    fputs(",\"action\":", g_out);
    jstr(g_out, action);
    fputs(",\"state\":", g_out);
    dump_state(g_out, g);
    fputs("}\n", g_out);
    fflush(g_out);
}

/* Same deck grammar as the Rust twin: QTY CARD_NO, optional 'x', # and //
   comments. Returns the number of card numbers, filling out[]. */
static int load_deck(const char *path, char out[][128], int max) {
    FILE *f = fopen(path, "r");
    if (!f) { fprintf(stderr, "parity_dump: cannot open deck %s\n", path); return -1; }
    char line[512];
    int n = 0;
    while (fgets(line, sizeof line, f)) {
        char *hash = strchr(line, '#');
        if (hash) *hash = 0;
        char *slash = strstr(line, "//");
        if (slash) *slash = 0;
        char *p = line;
        while (*p == ' ' || *p == '\t') p++;
        if (!*p || *p == '\r' || *p == '\n') continue;
        int qty = 1;
        char *end = NULL;
        long v = strtol(p, &end, 10);
        if (end && end != p) {
            qty = (int)v;
            p = end;
            if (*p == 'x') p++;
        }
        while (*p == ' ' || *p == '\t') p++;
        char *tok = p;
        char *sp = tok;
        while (*sp && *sp != ' ' && *sp != '\t' && *sp != '\r' && *sp != '\n') sp++;
        *sp = 0;
        if (!*tok) continue;
        for (int i = 0; i < qty && n < max; i++)
            snprintf(out[n++], 128, "%s", tok);
    }
    fclose(f);
    return n;
}

static int rps_type(const char *name) {
    if (!strcmp(name, "rock")) return RB_SETUP_ACT_ROCK_CHOICE;
    if (!strcmp(name, "paper")) return RB_SETUP_ACT_PAPER_CHOICE;
    if (!strcmp(name, "scissors")) return RB_SETUP_ACT_SCISSORS_CHOICE;
    return -1;
}

static int is_auto_phase(int phase) {
    switch (phase) {
        case RB_PHASE_ACTIVE:
        case RB_PHASE_ENERGY:
        case RB_PHASE_DRAW:
        case RB_PHASE_PERFORMANCE:
        case RB_PHASE_PERFORMANCE_SECOND:
        case RB_PHASE_VICTORY:
            return 1;
        default:
            return 0;
    }
}

/* Advance every automatic phase until the engine needs a decision -- the C
   twin of Rust's settle_single_player_state. */
static void settle(GameState *g) {
    for (int i = 0; i < 500; i++) {
        if (rb_has_pending_choice(g)) return;
        if (!is_auto_phase(g->phase)) return;
        rb_advance_phase(g);
    }
}

static int find_hand_index(const GameState *g, int pl, const char *card_no) {
    const RbBag *h = &g->p[pl].hand;
    for (int i = 0; i < h->n; i++) {
        char buf[64];
        if (!strcmp(cid_no(h->cards[i], buf, sizeof buf), card_no)) return i;
    }
    return -1;
}

/* Apply one script line. Returns 1 when fully applied. */
static int run_line(GameState *g, char *line) {
    char *tok[MAX_TOKENS];
    int ntok = 0;
    for (char *p = strtok(line, " \t"); p && ntok < MAX_TOKENS; p = strtok(NULL, " \t"))
        tok[ntok++] = p;
    if (ntok == 0) return 1;
    RbSetupAction a;
    memset(&a, 0, sizeof a);

    if (!strcmp(tok[0], "rps") && ntok == 3) {
        for (int i = 1; i <= 2; i++) {
            int t = rps_type(tok[i]);
            if (t < 0) return 0;
            memset(&a, 0, sizeof a);
            a.type = (RbSetupActionType)t;
            /* The first pick legitimately reports 0 (rb_resolve_rps_if_both_
               chosen has nothing to resolve yet); Rust's execute_action is
               Ok(()) there. Judge the line by the resolved phase instead. */
            (void)rb_setup_execute_action(g, &a);
        }
        return g->phase == RB_PHASE_OPENING;
    }
    if (!strcmp(tok[0], "attacker") && ntok == 2) {
        if (!strcmp(tok[1], "first")) a.type = RB_SETUP_ACT_CHOOSE_FIRST_ATTACKER;
        else if (!strcmp(tok[1], "second")) a.type = RB_SETUP_ACT_CHOOSE_SECOND_ATTACKER;
        else return 0;
        return rb_setup_execute_action(g, &a);
    }
    if (!strcmp(tok[0], "mulligan") && ntok == 2 && !strcmp(tok[1], "skip")) {
        /* Confirm with an empty selection is the skip (the Rust twin's
           generate_mulligan_actions offers Confirm, not Skip). */
        a.type = RB_SETUP_ACT_CONFIRM_MULLIGAN;
        return rb_setup_execute_action(g, &a);
    }
    if (!strcmp(tok[0], "play") && ntok == 3) {
        int pl = g->active;
        int hi = find_hand_index(g, pl, tok[1]);
        int area = atoi(tok[2]);
        if (hi < 0) return 0;
        a.type = RB_SETUP_ACT_PLAY_MEMBER_TO_STAGE;
        a.has_card_id = 1;
        a.card_id = g->p[pl].hand.cards[hi];
        a.card_indices[0] = hi;
        a.n_card_indices = 1;
        a.has_stage_area_index = 1;
        a.stage_area_index = area;
        return rb_setup_execute_action(g, &a);
    }
    if (!strcmp(tok[0], "pass") && ntok == 1) {
        a.type = RB_SETUP_ACT_PASS;
        return rb_setup_execute_action(g, &a);
    }
    if (!strcmp(tok[0], "end_turn") && ntok == 1) {
        int start = g->turn;
        for (int i = 0; i < 64; i++) {
            memset(&a, 0, sizeof a);
            a.type = RB_SETUP_ACT_PASS;
            if (!rb_setup_execute_action(g, &a)) return 0;
            settle(g);
            if (g->turn != start) return 1;
        }
        return 0;
    }
    return 0;
}

int main(int argc, char **argv) {
    const char *deck1 = NULL, *deck2 = NULL, *script = NULL, *outpath = NULL;
    for (int i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "--deck1") && i + 1 < argc) deck1 = argv[++i];
        else if (!strcmp(argv[i], "--deck2") && i + 1 < argc) deck2 = argv[++i];
        else if (!strcmp(argv[i], "--script") && i + 1 < argc) script = argv[++i];
        else if (!strcmp(argv[i], "--out") && i + 1 < argc) outpath = argv[++i];
        /* Accepted for CLI symmetry; nothing in dump mode consumes randomness
           (no shuffle, forced ceremony). */
        else if (!strcmp(argv[i], "--seed") && i + 1 < argc) (void)argv[++i];
        else { fprintf(stderr, "parity_dump: unknown argument %s\n", argv[i]); return 2; }
    }
    if (!deck1 || !deck2) {
        fprintf(stderr, "usage: parity_dump --deck1 FILE --deck2 FILE [--seed N] [--script FILE] [--out FILE]\n");
        return 2;
    }
    if (rb_load("src") != 0) { fprintf(stderr, "parity_dump: rb_load failed\n"); return 2; }

    static char nos0[MAX_DECK][128], nos1[MAX_DECK][128];
    const char *ptr0[MAX_DECK], *ptr1[MAX_DECK];
    int n0 = load_deck(deck1, nos0, MAX_DECK);
    int n1 = load_deck(deck2, nos1, MAX_DECK);
    if (n0 <= 0 || n1 <= 0) { rb_unload(); return 2; }
    for (int i = 0; i < n0; i++) ptr0[i] = nos0[i];
    for (int i = 0; i < n1; i++) ptr1[i] = nos1[i];

    RbBuiltDeck built0, built1;
    if (rb_build_deck_from_card_numbers(ptr0, (size_t)n0, NULL, 0, &built0) != RB_DECK_BUILD_OK ||
        rb_build_deck_from_card_numbers(ptr1, (size_t)n1, NULL, 0, &built1) != RB_DECK_BUILD_OK) {
        fprintf(stderr, "parity_dump: deck build failed\n");
        rb_unload();
        return 2;
    }

    static GameState g;
    rb_set_deterministic_deck_order(1);
    if (rb_init_game_from_built_decks(&g, &built0, &built1) != 0) {
        fprintf(stderr, "parity_dump: game init failed\n");
        rb_unload();
        return 2;
    }

    g_out = outpath ? fopen(outpath, "w") : stdout;
    if (!g_out) { fprintf(stderr, "parity_dump: cannot write %s\n", outpath); rb_unload(); return 2; }
    g_seq = 0;
    dump_record("setup", "setup", &g);

    if (script) {
        FILE *sf = fopen(script, "r");
        if (!sf) { fprintf(stderr, "parity_dump: cannot open script %s\n", script); rb_unload(); return 2; }
        char line[512];
        while (fgets(line, sizeof line, sf)) {
            char *p = line;
            while (*p == ' ' || *p == '\t') p++;
            if (!*p || *p == '#' || *p == '\r' || *p == '\n') continue;
            char *nl = strpbrk(p, "\r\n");
            if (nl) *nl = 0;
            char action[512];
            snprintf(action, sizeof action, "%s", p);
            int ok = run_line(&g, p);
            /* Settled states only: the dump records the state after the
               engine has advanced every automatic phase. */
            settle(&g);
            dump_record(ok ? "state" : "error", action, &g);
        }
        fclose(sf);
    }
    if (outpath) fclose(g_out);
    rb_unload();
    return 0;
}
