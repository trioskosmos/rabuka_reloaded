/* Diagnostic probe: dump the decoded condition tree of one card's abilities.
 * Usage: zzprobe_cond.exe <card_no> [ability_index]
 * Not a suite and not part of the corpus; built by hand against OBJ_LIB. */
#include "rabuka.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void dump_cond(const Condition *c, int depth) {
    if (!c || depth > 8) return;
    printf("%*s[v=%d n_fields=%u]", depth * 2, "", c->variant, c->n_fields);
    for (uint32_t i = 0; i < c->n_fields; i++)
        printf(" %s(t%d)", c->fields[i].key ? c->fields[i].key : "?", (int)c->fields[i].v.tag);
    printf("\n");
    for (uint32_t i = 0; i < c->n_fields; i++) {
        if (c->fields[i].v.cond) dump_cond(c->fields[i].v.cond, depth + 1);
        if (c->fields[i].v.tag == RB_TAG_ARRAY)
            for (uint32_t j = 0; j < c->fields[i].v.arr_n; j++)
                if (c->fields[i].v.arr[j].cond) dump_cond(c->fields[i].v.arr[j].cond, depth + 1);
    }
}

static void dump_effect(const AbilityEffect *e, int depth) {
    if (!e || depth > 5) return;
    printf("%*seffect action=%s n_child=%d cond=%p", depth * 2, "",
           e->action ? e->action : "-", e->n_child, (void *)e->condition);
    for (int i = 0; i < e->n_extra; i++)
        printf(" %s=%s", e->extra_k[i] ? e->extra_k[i] : "?",
               e->extra_v[i] ? e->extra_v[i] : "null");
    printf("\n");
    if (e->condition) dump_cond(e->condition, depth + 1);
    if (e->result_condition) { printf("%*sresult_condition:\n", (depth+1)*2, ""); dump_cond(e->result_condition, depth + 2); }
    if (e->activation_condition) dump_cond(e->activation_condition, depth + 1);
    if (e->primary_effect) { printf("%*sprimary_effect:\n", (depth+1)*2, ""); dump_effect(e->primary_effect, depth + 2); }
    if (e->alternative_effect) { printf("%*salternative_effect:\n", (depth+1)*2, ""); dump_effect(e->alternative_effect, depth + 2); }
    if (e->followup_action) { printf("%*sfollowup_action:\n", (depth+1)*2, ""); dump_effect(e->followup_action, depth + 2); }
    for (int i = 0; i < e->n_child && i < RB_MAX_CHILD; i++)
        dump_effect(e->child[i], depth + 1);
}

int main(int argc, char **argv) {
    if (argc < 2) { fprintf(stderr, "usage: %s <card_no> [ability_index]\n", argv[0]); return 2; }
    if (rb_load("src") != 0) { fprintf(stderr, "rb_load failed\n"); return 2; }
    int cid = rb_find_card_by_no(argv[1]);
    printf("card %s -> cid %d\n", argv[1], cid);
    if (cid < 0) return 1;
    if (argc >= 3) {
        Card cc;
        if (rb_decode_card_by_index((uint32_t)cid, &cc)) {
            printf("group match '%s' -> %d (unit='%s' group='%s' series='%s')\n",
                   argv[2], rb_card_matches_group_str(cid, argv[2]),
                   cc.unit_idx ? rb_card_string(cc.unit_idx) : "-",
                   rb_card_string(cc.group_idx),
                   cc.series_idx ? rb_card_string(cc.series_idx) : "-");
            rb_free_card(&cc);
        }
    }
    int only = argc >= 3 ? atoi(argv[2]) : -1;
    int n = rb_card_num_abilities((uint32_t)cid);
    for (int ai = 0; ai < n; ai++) {
        if (only >= 0 && ai != only) continue;
        Ability ab;
        memset(&ab, 0, sizeof ab);
        if (!rb_decode_card_ability((uint32_t)cid, (uint32_t)ai, &ab)) continue;
        printf("=== ability %d triggers=%s\n", ai, ab.triggers ? ab.triggers : "-");
        if (ab.cost) dump_effect(ab.cost, 1);
        if (ab.effect) dump_effect(ab.effect, 1);
        rb_free_ability(&ab);
    }
    return 0;
}
