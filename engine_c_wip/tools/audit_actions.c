/* audit_actions.c — enumerate the real effect vocabulary present in the
 * compiled bytecode: action verbs, condition usage, and structural/compound
 * nesting keys. Drives which handlers engine.c must implement (PROGRESS.md B).
 *
 * Build: make audit   (or cc -std=c11 -O2 -Iinclude -o audit src/OBJ tools/audit_actions.c)
 */
#include "rabuka_internal.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char *xstrdup(const char *s) {
    if (!s) return NULL;
    size_t n = strlen(s) + 1; char *p = malloc(n);
    if (p) memcpy(p, s, n); return p;
}

/* simple linear tally — no hashing, faithful and obviously correct */
typedef struct { char *k; int c; } Ent;
static Ent g_act[512]; static size_t g_act_n = 0;
static Ent g_extra[512]; static size_t g_extra_n = 0;
static long g_effects = 0, g_has_condition = 0;

static void bump(Ent *m, size_t *n, size_t cap, const char *k) {
    if (!k) return;
    for (size_t i = 0; i < *n; i++)
        if (!strcmp(m[i].k, k)) { m[i].c++; return; }
    if (*n >= cap) return;
    m[*n].k = xstrdup(k); m[*n].c = 1; (*n)++;
}

/* recurse the decoded effect tree */
static void walk(AbilityEffect *e) {
    if (!e) return;
    g_effects++;
    if (rb_effect_action_str(e)) bump(g_act, &g_act_n, 512, rb_effect_action_str(e));
    if (e->has_condition) g_has_condition++;
    for (int i = 0; i < rb_effect_extra_count(e); i++)bump(g_extra, &g_extra_n, 512, rb_effect_extra_key_at(e, i));
    for (int i = 0; i < e->n_child; i++) walk(e->child[i]);
}

static int cmp_ent(const void *a, const void *b) {
    return ((const Ent*)b)->c - ((const Ent*)a)->c;
}

int main(void) {
    if (rb_load("src") != 0) { fprintf(stderr, "rb_load failed\n"); return 1; }
    uint32_t na = rb_num_abilities();
    for (uint32_t i = 0; i < na; i++) {
        Ability a;
        if (!rb_decode_ability(i, &a)) continue;
        if (a.cost) walk(a.cost);
        if (a.effect) walk(a.effect);
        rb_free_ability(&a);
    }

    printf("=== ACTION VERBS (%zu distinct, %ld effect nodes) ===\n", g_act_n, g_effects);
    qsort(g_act, g_act_n, sizeof(Ent), cmp_ent);
    for (size_t i = 0; i < g_act_n; i++)
        if (g_act[i].k) printf("%6d  %s\n", g_act[i].c, g_act[i].k);

    printf("\n=== EXTRA FIELDS (%zu distinct) ===\n", g_extra_n);
    qsort(g_extra, g_extra_n, sizeof(Ent), cmp_ent);
    for (size_t i = 0; i < g_extra_n; i++)
        if (g_extra[i].k) printf("%6d  %s\n", g_extra[i].c, g_extra[i].k);

    printf("\ncondition-flagged effect nodes: %ld\n", g_has_condition);
    printf("abilities with use_limit>=0: ");
    int ul = 0;
    for (uint32_t i = 0; i < na; i++) {
        Ability a; if (!rb_decode_ability(i, &a)) continue;
        if (a.use_limit > 0) ul++;
        rb_free_ability(&a);
    }
    printf("%d\n", ul);

    rb_unload();
    return 0;
}
