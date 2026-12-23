/* parity_dump.c -- C side of the Rust/C differential oracle.
 *
 * Usage:
 *   rb_engine_parity_dump --deck1 FILE --deck2 FILE [--seed N]
 *                         [--script FILE] [--out FILE]
 *
 * Deck files are one card per line, "QTY CARD_NO" (a leading "QTYx" and
 * # / // comments are accepted). The script is one action per line:
 *   play <hand_card_no> <stage_area>   answer <i>[,<i>...]
 *   skip                               pass
 *   end_turn
 *
 * Setup is the PRODUCTION path (rb_game_init), not the test shim: see
 * docs/PARITY_HARNESS_DESIGN.md section 6. Output is the normalized JSONL
 * contract in that document. Map keys carry "#<card id>" because card copies
 * share a card_no and a JSON object cannot hold duplicate keys.
 */
#include "rabuka.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAX_DECK 256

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

typedef struct { int key; RbModifierEntry e; } KV;
static int kv_cmp(const void *a, const void *b) {
    return ((const KV *)a)->key - ((const KV *)b)->key;
}

/* key_kind: 0 = card id, 1 = card id * 8 + colour. */
static void jmap(FILE *f, const RbModMap *m, int key_kind) {
    KV kv[RB_MODMAP_CAP];
    int n = 0;
    for (int i = 0; i < RB_MODMAP_CAP; i++)
        if (m->s[i].k1) { kv[n].key = m->s[i].k1 - 1; kv[n].e = m->s[i].e; n++; }
    qsort(kv, (size_t)n, sizeof kv[0], kv_cmp);
    fputc('{', f);
    for (int i = 0; i < n; i++) {
        char no[64], label[96];
        int cid = key_kind ? kv[i].key / 8 : kv[i].key;
        int col = key_kind ? kv[i].key % 8 : -1;
        cid_no(cid, no, sizeof no);
        if (col >= 0) snprintf(label, sizeof label, "%s:heart%02d#%d", no, col, cid);
        else          snprintf(label, sizeof label, "%s#%d", no, cid);
        if (i) fputc(',', f);
        jstr(f, label);
        fprintf(f, ":{\"set\":%d,\"add\":%d}", kv[i].e.set, kv[i].e.add);
    }
    fputc('}', f);
}

static void dump_state(FILE *f, const GameState *g) {
    fputc('{', f);
    fprintf(f, "\"turn\":%d,\"phase\":", g->turn);
    jstr(f, rb_phase_name(g->phase));
    fprintf(f, ",\"active\":%d,\"first_attacker\":%d,\"second_attacker\":%d,\"winner\":%d",
            g->active, g->first_attacker, g->second_attacker, g->winner);

    fputs(",\"p\":[", f);
    for (int pl = 0; pl < 2; pl++) {
        const RbPlayer *P = &g->p[pl];
        if (pl) fputc(',', f);
        fputs("{\"stage\":[", f);
        for (int a = 0; a < RB_STAGE_SIZE; a++) {
            char buf[64];
            if (a) fputc(',', f);
            fputs("{\"card\":", f);
            if (P->stage[a] < 0) fputs("null", f);
            else jstr(f, cid_no(P->stage[a], buf, sizeof buf));
            fprintf(f, ",\"wait\":%s,\"under\":", P->stage_wait[a] ? "true" : "false");
            jbag(f, &P->under_cards[a]);
            fputc('}', f);
        }
        fputs("],\"hand\":", f);     jbag(f, &P->hand);
        fputs(",\"deck\":", f);      jbag(f, &P->deck);
        fputs(",\"discard\":", f);   jbag(f, &P->discard);
        fputs(",\"energy\":", f);    jbag(f, &P->energy);
        fputs(",\"energy_deck\":", f); jbag(f, &P->energy_deck);
        fputs(",\"live\":", f);      jbag(f, &P->live);
        fputs(",\"success\":", f);   jbag(f, &P->success);
        fputs(",\"hearts\":{", f);
        {
            int first = 1;
            for (int c = 0; c < RB_MAX_HEARTS; c++) {
                if (!P->hearts[c]) continue;
                fprintf(f, "%s\"heart%02d\":%d", first ? "" : ",", c, P->hearts[c]);
                first = 0;
            }
        }
        fprintf(f, "},\"score\":%d,\"life\":%d}", P->score, P->life);
    }
    fputs("],\"mods\":{\"orientation\":{", f);
    {
        int first = 1;
        for (int cid = 0; cid < RB_MAX_CARD_IDS; cid++) {
            int o = rb_mods_orientation_get(&g->mods, cid);
            if (!o) continue;
            char buf[64];
            if (!first) fputc(',', f);
            first = 0;
            jstr(f, cid_no(cid, buf, sizeof buf));
            fputc(':', f);
            jstr(f, o == 1 ? "active" : (o == 2 ? "wait" : "none"));
        }
    }
    fputs("},\"blade\":", f);          jmap(f, &g->mods.blade, 0);
    fputs(",\"heart\":", f);          jmap(f, &g->mods.heart, 1);
    fputs(",\"need_heart\":", f);     jmap(f, &g->mods.need_heart, 1);
    fputs(",\"score\":", f);          jmap(f, &g->mods.score, 0);
    fputs(",\"cost\":", f);           jmap(f, &g->mods.cost, 0);
    fprintf(f, ",\"total_score_bonus\":[%d,%d]}",
            g->mods.p1_constant_total_score_bonus,
            g->mods.p2_constant_total_score_bonus);

    fprintf(f, ",\"queue\":{\"n_entries\":%d,\"state\":%d,\"pending\":",
            g->queue.n_entries, (int)g->queue.state);
    if (!g->queue.has_pending) {
        fputs("null", f);
    } else {
        const RbChoice *ch = &g->queue.pending;
        fprintf(f, "{\"kind\":%d,\"zone\":", (int)ch->kind);
        jstr(f, ch->zone);
        fprintf(f, ",\"count\":%d,\"allow_skip\":%s,\"options\":[",
                ch->count, ch->allow_skip ? "true" : "false");
        for (int i = 0; i < ch->n_filtered_indices; i++)
            fprintf(f, "%s\"%d\"", i ? "," : "", ch->filtered_indices[i]);
        fputs("]}", f);
    }
    fputc('}', f);

    fputs(",\"snapshots\":[", f);
    for (int i = 0; i < g->n_snapshots; i++) {
        const RbLiveSnapshot *s = &g->snapshots[i];
        if (i) fputc(',', f);
        fprintf(f, "{\"player\":%d,\"turn\":%d,\"success\":%s,\"total_score\":%d,"
                "\"surplus_hearts\":%d,\"note_icons\":%d}",
                s->player, s->turn, s->success ? "true" : "false",
                s->total_score, s->surplus_hearts, s->note_icons);
    }
    fputs("]}", f);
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

static int load_deck(const char *path, uint32_t *out, int max) {
    FILE *f = fopen(path, "r");
    if (!f) { fprintf(stderr, "parity_dump: cannot open deck %s\n", path); return -1; }
    char line[512];
    int n = 0;
    while (fgets(line, sizeof line, f) && n < max) {
        char *p = line;
        char *hash = strchr(p, '#');
        if (hash) *hash = 0;
        char *slash = strstr(p, "//");
        if (slash) *slash = 0;
        while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') p++;
        if (!*p) continue;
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
        int id = rb_find_card_by_no(tok);
        if (id < 0) {
            fprintf(stderr, "parity_dump: unknown card '%s' in %s\n", tok, path);
            fclose(f);
            return -1;
        }
        for (int i = 0; i < qty && n < max; i++) out[n++] = (uint32_t)id;
    }
    fclose(f);
    return n;
}

static int find_hand_index(const GameState *g, int pl, const char *card_no) {
    const RbBag *h = &g->p[pl].hand;
    for (int i = 0; i < h->n; i++) {
        char buf[64];
        if (!strcmp(cid_no(h->cards[i], buf, sizeof buf), card_no)) return i;
    }
    return -1;
}

int main(int argc, char **argv) {
    const char *deck1 = NULL, *deck2 = NULL, *script = NULL, *outpath = NULL;
    unsigned seed = 11;
    for (int i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "--deck1") && i + 1 < argc) deck1 = argv[++i];
        else if (!strcmp(argv[i], "--deck2") && i + 1 < argc) deck2 = argv[++i];
        else if (!strcmp(argv[i], "--script") && i + 1 < argc) script = argv[++i];
        else if (!strcmp(argv[i], "--out") && i + 1 < argc) outpath = argv[++i];
        else if (!strcmp(argv[i], "--seed") && i + 1 < argc) seed = (unsigned)strtoul(argv[++i], NULL, 10);
        else { fprintf(stderr, "parity_dump: unknown argument %s\n", argv[i]); return 2; }
    }
    if (!deck1 || !deck2) {
        fprintf(stderr, "usage: parity_dump --deck1 FILE --deck2 FILE [--seed N] [--script FILE] [--out FILE]\n");
        return 2;
    }
    if (rb_load("src") != 0) { fprintf(stderr, "parity_dump: rb_load failed\n"); return 2; }

    static GameState g;
    uint32_t d0[MAX_DECK], d1[MAX_DECK];
    int n0 = load_deck(deck1, d0, MAX_DECK);
    int n1 = load_deck(deck2, d1, MAX_DECK);
    if (n0 <= 0 || n1 <= 0) { rb_unload(); return 2; }

    rb_seed(seed);
    if (rb_game_init(&g, d0, n0, d1, n1) != 0) { fprintf(stderr, "parity_dump: game init failed\n"); rb_unload(); return 2; }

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

            if (!strncmp(p, "play ", 5)) {
                char no[128]; int area = 0;
                if (sscanf(p + 5, "%127s %d", no, &area) != 2) { dump_record("error", action, &g); continue; }
                int pl = g.active;
                int hi = find_hand_index(&g, pl, no);
                if (hi < 0 || !rb_play_member(&g, pl, hi, area)) dump_record("error", action, &g);
                else dump_record("state", action, &g);
            } else if (!strncmp(p, "answer ", 7)) {
                int idx[RB_MAX_ZONE]; int n = 0;
                char *tok = strtok(p + 7, ",");
                while (tok && n < RB_MAX_ZONE) { idx[n++] = atoi(tok); tok = strtok(NULL, ","); }
                rb_resume_with_choice_indices(&g, idx, n);
                dump_record("state", action, &g);
            } else if (!strcmp(p, "skip")) {
                rb_resume_with_choice_indices(&g, NULL, 0);
                dump_record("state", action, &g);
            } else if (!strcmp(p, "pass")) {
                rb_advance_phase(&g);
                dump_record("state", action, &g);
            } else if (!strcmp(p, "end_turn")) {
                int start = g.turn;
                for (int i = 0; i < 64 && g.turn == start; i++) rb_advance_phase(&g);
                dump_record("state", action, &g);
            } else {
                dump_record("error", action, &g);
            }
        }
        fclose(sf);
    }
    if (outpath) fclose(g_out);
    rb_unload();
    return 0;
}
