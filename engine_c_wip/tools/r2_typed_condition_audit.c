/* R2 typed-Condition projection audit.
 * Decode all 1,143 abilities, project every Condition node into RbCondCommon,
 * and compare EVERY typed slot against its decoded CondField using the
 * generated descriptor table. Compile with:
 *   cc -std=c11 -O2 -Iinclude -Isrc -Isrc/core/generated -DRB_NO_FLAT_ISA \
 *      -o /tmp/r2_cond_audit tools/r2_typed_condition_audit.c $(OBJ_LIB)
 */
#define RB_CONDITION_TYPES_TABLE
#include "rabuka_internal.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int n_cond, n_fields, n_bad;

static const CondValue *find_raw(const Condition *c, const char *key) {
    for (uint32_t i = 0; i < c->n_fields; i++)
        if (c->fields[i].key && !strcmp(c->fields[i].key, key)) return &c->fields[i].v;
    return NULL;
}

static void walk_cond(const Condition *c, int depth) {
    if (!c || depth > 64) return;
    n_cond++;
    rb_cond_project_typed((Condition *)c);
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (!f->key) continue;
        n_fields++;
        const RbCondFieldDesc *d = NULL;
        for (int k = 0; k < RB_COND_FIELD_COUNT; k++)
            if (!strcmp(rb_cond_fields[k].key, f->key)) { d = &rb_cond_fields[k]; break; }
        if (!d) { n_bad++; printf("  BAD no descriptor for key=%s\n", f->key); continue; }
        const char *slot = (const char *)&c->typed + d->offset;
        const CondValue *v = &f->v;
        int ok = 1;
        switch (d->kind) {
        case RB_COND_F_STR: {
            const char *s = *(const char *const *)slot;
            const char *expect = (v->tag == RB_TAG_STR) ? v->s : NULL;
            if (!expect && v->tag == RB_TAG_ARRAY && v->arr_n > 0 && v->arr)
                expect = (v->arr[0].tag == RB_TAG_STR) ? v->arr[0].s : NULL;
            ok = (s == expect) || (s && expect && !strcmp(s, expect));
            break;
        }
        case RB_COND_F_BOOL: {
            int8_t b = *(const int8_t *)slot;
            int8_t expect = -1;
            if (v->tag == RB_TAG_TRUE) expect = 1;
            else if (v->tag == RB_TAG_FALSE) expect = 0;
            else if (v->tag == RB_TAG_I64) expect = v->i ? 1 : 0;
            ok = (b == expect);
            break;
        }
        case RB_COND_F_U8: {
            int16_t x = *(const int16_t *)slot;
            int16_t expect = (v->tag == RB_TAG_I64) ? (int16_t)v->i : -1;
            ok = (x == expect);
            break;
        }
        case RB_COND_F_OP: {
            int8_t x = *(const int8_t *)slot;
            int8_t expect = (v->tag == RB_TAG_STR && v->s)
                            ? (int8_t)rb_operator_from_str(v->s) : (int8_t)-1;
            ok = (x == expect);
            break;
        }
        case RB_COND_F_STRVEC: case RB_COND_F_U8VEC:
        case RB_COND_F_CONDVEC: case RB_COND_F_EFFECTVEC: {
            RbCondVec vec = *(const RbCondVec *)slot;
            int expect_n = (v->tag == RB_TAG_ARRAY && v->arr) ? (int)v->arr_n : 0;
            ok = (vec.n == expect_n) && (expect_n == 0 || vec.v == v->arr);
            break;
        }
        case RB_COND_F_OBJ: case RB_COND_F_COND: case RB_COND_F_EFFECT: {
            const void *p = *(const void *const *)slot;
            const void *expect = (v->tag == RB_TAG_OBJECT || v->tag == RB_TAG_OBJVAR)
                                 ? (const void *)v->cond : NULL;
            ok = (p == expect);
            break;
        }
        default: break;
        }
        if (!ok && n_bad < 30)
            printf("  BAD key=%s kind=%u tag=%u\n", f->key, d->kind, v->tag);
        if (!ok) n_bad++;

        /* Differential check: typed O(1) readers must agree with the old
           tag-based getters on every decoded field. */
        int id = 0;
        while (id < RB_COND_FIELD_COUNT && strcmp(rb_cond_fields[id].key, f->key)) id++;
        if (id < RB_COND_FIELD_COUNT) {
            const char *ts = rb_cond_str(c, id);
            const char *os = (v->tag == RB_TAG_STR) ? v->s : NULL;
            if (ts != os && !(ts && os && !strcmp(ts, os))) {
                if (n_bad < 30) printf("  BAD str key=%s typed='%s' old='%s'\n", f->key, ts ? ts : "(null)", os ? os : "(null)");
                n_bad++;
            }
            int ti = -999, oi = -999, tb = -999, ob = -999;
            int th = rb_cond_int(c, id, &ti), oh = 0;
            if (v->tag == RB_TAG_I64) { oi = (int)v->i; oh = 1; }
            else if (v->tag == RB_TAG_TRUE) { oi = 1; oh = 1; }
            else if (v->tag == RB_TAG_FALSE) { oi = 0; oh = 1; }
            else if (v->tag == RB_TAG_STR && v->s) { oi = atoi(v->s); oh = 1; }
            if (th != oh || (oh && ti != oi)) {
                if (n_bad < 30) printf("  BAD int key=%s typed=%d(h=%d) old=%d(h=%d) tag=%u\n", f->key, ti, th, oi, oh, v->tag);
                n_bad++;
            }
            int bh = rb_cond_bool(c, id, &tb);
            int boh = 0, bo = -999;
            if (v->tag == RB_TAG_TRUE) { bo = 1; boh = 1; }
            else if (v->tag == RB_TAG_FALSE) { bo = 0; boh = 1; }
            else if (v->tag == RB_TAG_STR && v->s) { bo = !strcmp(v->s, "true"); boh = 1; }
            if (bh != boh || (boh && tb != bo)) {
                if (n_bad < 30) printf("  BAD bool key=%s typed=%d(h=%d) old=%d(h=%d) tag=%u\n", f->key, tb, bh, bo, boh, v->tag);
                n_bad++;
            }
            const struct Condition *to = rb_cond_obj(c, id);
            const struct Condition *oo = (v->tag == RB_TAG_OBJVAR) ? v->cond : NULL;
            if (to != oo) {
                if (n_bad < 30) printf("  BAD obj key=%s tag=%u\n", f->key, v->tag);
                n_bad++;
            }
        }

        /* Recurse into nested conditions / effect trees. */
        if (v->tag == RB_TAG_OBJECT || v->tag == RB_TAG_OBJVAR) walk_cond(v->cond, depth + 1);
        else if (v->tag == RB_TAG_ARRAY && v->arr)
            for (uint16_t j = 0; j < v->arr_n; j++)
                if (v->arr[j].tag == RB_TAG_OBJECT || v->arr[j].tag == RB_TAG_OBJVAR)
                    walk_cond(v->arr[j].cond, depth + 1);
        (void)find_raw;
    }
}

static void walk_effect(const AbilityEffect *e, int depth) {
    if (!e || depth > 64) return;
    walk_cond(e->condition, depth + 1);
    walk_cond(e->alternative_condition, depth + 1);
    walk_cond(e->activation_condition, depth + 1);
    walk_cond(e->result_condition, depth + 1);
    for (int i = 0; i < e->n_child; i++) walk_effect(e->child[i], depth + 1);
    for (int i = 0; i < e->n_options; i++) walk_effect(e->options[i], depth + 1);
    walk_effect(e->primary_effect, depth + 1);
    walk_effect(e->alternative_effect, depth + 1);
    walk_effect(e->look_action, depth + 1);
    walk_effect(e->select_action, depth + 1);
    walk_effect(e->followup_action, depth + 1);
    walk_effect(e->optional_action, depth + 1);
    walk_effect(e->conditional_action, depth + 1);
    walk_effect(e->gained_effect, depth + 1);
    walk_effect(e->resource_on_select, depth + 1);
    walk_effect(e->opponent_action, depth + 1);
}

int main(void) {
    if (rb_load("src") != 0) { printf("FATAL load\n"); return 2; }
    for (uint32_t i = 0; i < rb_num_abilities(); i++) {
        Ability a;
        if (!rb_decode_ability(i, &a)) continue;
        walk_effect(a.effect, 0);
        walk_effect(a.cost, 0);
        rb_free_ability(&a);
    }
    printf("conditions=%d fields=%d descriptors=%d bad=%d\n",
           n_cond, n_fields, RB_COND_FIELD_COUNT, n_bad);
    return n_bad != 0;
}
