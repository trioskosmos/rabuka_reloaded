#include "rabuka_internal.h"
#include "vm_internal.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

/* generated data access (for rb_count_empty_bytecode_abilities / rb_get_ability) */
extern const uint32_t RBKA_NUM_ABILITIES;
extern uint16_t *g_offset_deltas;

/* forward declarations */
void rb_free_condition(Condition *c);
void rb_free_ability(Ability *a);
int rb_zone_from_source_str(const char *s);
/* Ownership ledger (core/alloc.c): records effect allocations/frees so a
   dangling continuation can be named. See the note there. */

char *rb_vm_strdup(const char *s) {
    if (!s) return NULL;
    size_t n = strlen(s) + 1;
    char *p = malloc(n);
    if (p) memcpy(p, s, n);
    return p;
}

/* ── byte reader ── */

int rb_vm_rd_u8(Rdr *r, uint8_t *out) {
    if (r->p + 1 > r->end) return 0;
    *out = *r->p++; return 1;
}
static int rd_u16(Rdr *r, uint16_t *out) {
    if (r->p + 2 > r->end) return 0;
    *out = (uint16_t)r->p[0] | ((uint16_t)r->p[1] << 8);
    r->p += 2; return 1;
}
static int rd_u32(Rdr *r, uint32_t *out) {
    if (r->p + 4 > r->end) return 0;
    *out = (uint32_t)r->p[0] | ((uint32_t)r->p[1] << 8) |
           ((uint32_t)r->p[2] << 16) | ((uint32_t)r->p[3] << 24);
    r->p += 4; return 1;
}
int rb_vm_rd_len(Rdr *r, uint32_t *out) {
    uint8_t b;
    if (!rb_vm_rd_u8(r, &b)) return 0;
    if (b < 0xFE) { *out = b; return 1; }
    uint16_t v; if (!rd_u16(r, &v)) return 0;
    *out = v; return 1;
}
int rb_vm_rd_idx(Rdr *r, uint32_t *out) {
    uint8_t b;
    if (!rb_vm_rd_u8(r, &b)) return 0;
    if (b == 0xFE) { uint16_t v; if (!rd_u16(r, &v)) return 0; *out = v; return 1; }
    *out = b; return 1;
}
int rb_vm_rd_int(Rdr *r, int64_t *out) {
    uint8_t b;
    if (!rb_vm_rd_u8(r, &b)) return 0;
    if (b <= 0xFD) { *out = b; return 1; }
    if (b == 0xFE) { uint16_t v; if (!rd_u16(r, &v)) return 0; *out = v; return 1; }
    if (b == 0xFF) { uint32_t v; if (!rd_u32(r, &v)) return 0; *out = (int32_t)v; return 1; }
    int64_t v; if (r->p + 8 > r->end) return 0;
    v = (int64_t)r->p[0] | ((int64_t)r->p[1] << 8) | ((int64_t)r->p[2] << 16) |
        ((int64_t)r->p[3] << 24) | ((int64_t)r->p[4] << 32) | ((int64_t)r->p[5] << 40) |
        ((int64_t)r->p[6] << 48) | ((int64_t)r->p[7] << 56);
    r->p += 8; *out = v; return 1;
}

/* read a string value (TAG_NULL -> NULL, TAG_STR -> malloc'd copy).
   `tag` is the value tag ALREADY read by the caller. */
static char *rd_string_val(Rdr *r, uint8_t tag) {
    if (tag == RB_TAG_NULL) return NULL;
    if (tag == RB_TAG_STR) {
        uint32_t idx; if (!rb_vm_rd_idx(r, &idx)) return NULL;
        const char *s = rb_get_string(idx);
        return rb_vm_strdup(s ? s : "");
    }
    /* not a string value: best-effort skip */
    return NULL;
}

int rb_vm_skip_value(Rdr *r, uint8_t tag);

static int skip_one(Rdr *r) {
    uint8_t tag; if (!rb_vm_rd_u8(r, &tag)) return 0;
    return rb_vm_skip_value(r, tag);
}

int rb_vm_skip_value(Rdr *r, uint8_t tag) {
    uint32_t len, i, key;
    int64_t v;
    uint8_t b;
    switch (tag) {
    case RB_TAG_NULL: case RB_TAG_FALSE: case RB_TAG_TRUE: return 1;
    case RB_TAG_I64:
        return rb_vm_rd_int(r, &v) ? 1 : 0;
    case RB_TAG_F64:
        if (r->p + 8 > r->end) return 0;
        r->p += 8; return 1;
    case RB_TAG_STR:
        return rb_vm_rd_idx(r, &i) ? 1 : 0;
    case RB_TAG_ARRAY:
        if (!rb_vm_rd_len(r, &len)) return 0;
        for (i = 0; i < len; i++) if (!skip_one(r)) return 0;
        return 1;
    case RB_TAG_OBJECT: case RB_TAG_OBJVAR:
        if (tag == RB_TAG_OBJVAR) { if (!rb_vm_rd_u8(r, &b)) return 0; }
        if (!rb_vm_rd_len(r, &len)) return 0;
        for (i = 0; i < len; i++) {
            if (!rb_vm_rd_idx(r, &key)) return 0;
            if (!skip_one(r)) return 0;      /* value */
        }
        return 1;
    default: return 0;
    }
}

typedef struct { char *s; size_t n, cap; } DecodeText;

static int decode_text_add(DecodeText *t, const char *s, size_t n) {
    if (n > SIZE_MAX - t->n - 1) return 0;
    size_t need = t->n + n + 1;
    if (need > t->cap) {
        size_t cap = t->cap ? t->cap : 64;
        while (cap < need) {
            if (cap > SIZE_MAX / 2) { cap = need; break; }
            cap *= 2;
        }
        char *p = realloc(t->s, cap);
        if (!p) return 0;
        t->s = p; t->cap = cap;
    }
    memcpy(t->s + t->n, s, n);
    t->n += n; t->s[t->n] = 0;
    return 1;
}

static int decode_text_quote(DecodeText *t, const char *s) {
    if (!s || !decode_text_add(t, "\"", 1)) return 0;
    for (const unsigned char *p = (const unsigned char *)s; *p; p++) {
        char buf[7];
        if (*p == '"' || *p == '\\') {
            buf[0] = '\\'; buf[1] = (char)*p;
            if (!decode_text_add(t, buf, 2)) return 0;
        } else if (*p < 0x20) {
            snprintf(buf, sizeof(buf), "\\u%04x", (unsigned)*p);
            if (!decode_text_add(t, buf, 6)) return 0;
        } else if (!decode_text_add(t, (const char *)p, 1)) return 0;
    }
    return decode_text_add(t, "\"", 1);
}

static int decode_text_value(Rdr *r, uint8_t tag, DecodeText *t) {
    uint32_t n, idx;
    uint8_t st, variant;
    int64_t v;
    char buf[64];
    switch (tag) {
    case RB_TAG_NULL: return decode_text_add(t, "null", 4);
    case RB_TAG_TRUE: return decode_text_add(t, "true", 4);
    case RB_TAG_FALSE: return decode_text_add(t, "false", 5);
    case RB_TAG_I64:
        if (!rb_vm_rd_int(r, &v)) return 0;
        snprintf(buf, sizeof(buf), "%lld", (long long)v);
        return decode_text_add(t, buf, strlen(buf));
    case RB_TAG_F64:
        if ((size_t)(r->end - r->p) < 8) return 0;
        if (!decode_text_add(t, "{\"$f64\":\"", 9)) return 0;
        for (int i = 0; i < 8; i++) {
            snprintf(buf, sizeof(buf), "%02x", (unsigned)r->p[i]);
            if (!decode_text_add(t, buf, 2)) return 0;
        }
        r->p += 8;
        return decode_text_add(t, "\"}", 2);
    case RB_TAG_STR:
        return rb_vm_rd_idx(r, &idx) && decode_text_quote(t, rb_get_string(idx));
    case RB_TAG_ARRAY:
        if (!rb_vm_rd_len(r, &n) || !decode_text_add(t, "[", 1)) return 0;
        for (uint32_t i = 0; i < n; i++) {
            if (i && !decode_text_add(t, ",", 1)) return 0;
            if (!rb_vm_rd_u8(r, &st) || !decode_text_value(r, st, t)) return 0;
        }
        return decode_text_add(t, "]", 1);
    case RB_TAG_OBJECT: case RB_TAG_OBJVAR:
        if (tag == RB_TAG_OBJVAR) {
            if (!rb_vm_rd_u8(r, &variant)) return 0;
            snprintf(buf, sizeof(buf), "{\"$variant\":%u,\"$fields\":", (unsigned)variant);
            if (!decode_text_add(t, buf, strlen(buf))) return 0;
        }
        if (!rb_vm_rd_len(r, &n) || !decode_text_add(t, "{", 1)) return 0;
        for (uint32_t i = 0; i < n; i++) {
            if (i && !decode_text_add(t, ",", 1)) return 0;
            if (!rb_vm_rd_idx(r, &idx) || !decode_text_quote(t, rb_get_string(idx)) ||
                !decode_text_add(t, ":", 1) || !rb_vm_rd_u8(r, &st) ||
                !decode_text_value(r, st, t)) return 0;
        }
        return decode_text_add(t, tag == RB_TAG_OBJVAR ? "}}" : "}", tag == RB_TAG_OBJVAR ? 2 : 1);
    default: return 0;
    }
}

static char *decode_extra_value(Rdr *r, uint8_t tag) {
    DecodeText t = {0};
    Rdr scan = *r;
    if (tag == RB_TAG_STR) {
        uint32_t idx;
        if (!rb_vm_rd_idx(r, &idx)) return NULL;
        return rb_vm_strdup(rb_get_string(idx));
    }
    if (tag == RB_TAG_ARRAY) {
        uint32_t n;
        int csv = 1;
        if (!rb_vm_rd_len(&scan, &n)) return NULL;
        for (uint32_t i = 0; i < n; i++) {
            uint8_t st;
            if (!rb_vm_rd_u8(&scan, &st)) { free(t.s); return NULL; }
            if (st != RB_TAG_STR && st != RB_TAG_I64) { csv = 0; break; }
            char *s = decode_extra_value(&scan, st);
            if (!s) { free(t.s); return NULL; }
            int ok = !i || decode_text_add(&t, ",", 1);
            int quote = !*s || strpbrk(s, ",\"\r\n") != NULL;
            if (ok && quote) ok = decode_text_add(&t, "\"", 1);
            for (const char *p = s; ok && *p; p++) {
                if (*p == '"') ok = decode_text_add(&t, "\"", 1);
                if (ok) ok = decode_text_add(&t, p, 1);
            }
            if (ok && quote) ok = decode_text_add(&t, "\"", 1);
            free(s);
            if (!ok) { free(t.s); return NULL; }
        }
        if (csv) {
            *r = scan;
            return t.s ? t.s : rb_vm_strdup("");
        }
        free(t.s); memset(&t, 0, sizeof(t));
    }
    if (!decode_text_value(r, tag, &t)) { free(t.s); return NULL; }
    return t.s;
}

/* ── condition tree ── */
Condition *rb_vm_read_condition(Rdr *r);          /* fwd */
Condition *rb_vm_read_condition_fields(Rdr *r, uint8_t variant);
static CondValue read_cond_value(Rdr *r, uint8_t tag); /* fwd */
static void cond_value_free(CondValue *v);          /* fwd */
static CondValue cond_value_null(void) {
    CondValue v; memset(&v, 0, sizeof(v));
    v.tag = RB_TAG_NULL; return v;
}
static void cond_value_free(CondValue *v) {
    if (!v) return;
    if (v->tag == RB_TAG_STR || v->tag == RB_TAG_F64) free(v->s);
    else if (v->tag == RB_TAG_OBJVAR || v->tag == RB_TAG_OBJECT) rb_free_condition(v->cond);
    else if (v->tag == RB_TAG_ARRAY) {
        for (uint32_t j = 0; j < v->arr_n; j++) cond_value_free(&v->arr[j]);
        free(v->arr);
    }
}
void rb_free_condition(Condition *c) {
    if (!c) return;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        free(c->fields[i].key);
        cond_value_free(&c->fields[i].v);
    }
    free(c);
}

/* Read a condition value (caller already read `tag`). */
static CondValue read_cond_value(Rdr *r, uint8_t tag) {
    CondValue v = cond_value_null();
    v.tag = tag;
    switch (tag) {
    case RB_TAG_NULL: case RB_TAG_FALSE: case RB_TAG_TRUE:
        v.b = (tag == RB_TAG_TRUE); return v;
    case RB_TAG_I64:
        if (!rb_vm_rd_int(r, &v.i)) goto fail;
        return v;
    case RB_TAG_F64:
        v.s = decode_extra_value(r, tag);
        if (!v.s) goto fail;
        return v;
    case RB_TAG_STR: {
        uint32_t idx;
        if (!rb_vm_rd_idx(r, &idx) || !(v.s = rb_vm_strdup(rb_get_string(idx)))) goto fail;
        return v;
    }
    case RB_TAG_ARRAY: {
        uint32_t n;
        if (!rb_vm_rd_len(r, &n) || n > (size_t)(r->end - r->p)) goto fail;
        if (n && !(v.arr = calloc(n, sizeof(*v.arr)))) goto fail;
        for (uint32_t j = 0; j < n; j++) {
            uint8_t st;
            if (!rb_vm_rd_u8(r, &st)) goto fail;
            v.arr[j] = read_cond_value(r, st);
            v.arr_n++;
            if (v.arr[j].tag == 0xFF) goto fail;
        }
        return v;
    }
    case RB_TAG_OBJECT:
        v.cond = rb_vm_read_condition_fields(r, 0xFF);
        if (!v.cond) goto fail;
        return v;
    case RB_TAG_OBJVAR:
        v.cond = rb_vm_read_condition(r);
        if (!v.cond) goto fail;
        return v;
    default: break;
    }
fail:
    cond_value_free(&v);
    v = cond_value_null();
    v.tag = 0xFF;
    return v;
}

/* ── positions_characters (engine/src/ability/vm.rs:621-661,
      BcReader::read_positions_characters_value) ──
   A LIST of {character, position} pairs, flattened to one string per entry,
   {"position":"<p>","character":"<c>"}.

   This is NOT the generic read_cond_value() shape. That arm decodes each
   element as a nested object into CondValue.cond, while
   stage_satisfies_positioned_characters (condition.c) pulls the two fields
   back out of a FLAT STRING and rejects anything whose tag is not
   RB_TAG_STR. So the generic shape made every entry unreadable and the gate
   rejected PL!HS-bp2-026-L no matter how the board was arranged. Flattening
   happens here, at decode time, exactly as the direct condition decoder's
   "positions_characters" arm does. */
/* `position` values here are the member areas of rules 1.09 §4.5.2.1
   (left side / center / right side), paired with the character placed there. */
static int read_positions_characters_value(Rdr *r, CondValue *out) {
    uint32_t n, i;
    if (!rb_vm_rd_len(r, &n)) return 0;
    out->tag = RB_TAG_ARRAY;
    out->arr_n = n;
    out->arr = calloc(n ? n : 1, sizeof(CondValue));
    if (!out->arr) return 0;
    for (i = 0; i < n; i++) {
        uint8_t etag;
        if (!rb_vm_rd_u8(r, &etag)) return 0;
        if (etag != RB_TAG_OBJECT && etag != RB_TAG_OBJVAR) {
            /* Rust drops the element (vm.rs:633-634). The slot is kept and left
               NULL instead: dropping would shrink the array, and a half-decoded
               list must not satisfy the all-entries conjunction by having
               fewer entries left to fail. The evaluator rejects a NULL entry,
               so this is the fail-closed direction. */
            if (!rb_vm_skip_value(r, etag)) return 0;
            continue;
        }
        if (etag == RB_TAG_OBJVAR) { uint8_t vb; if (!rb_vm_rd_u8(r, &vb)) return 0; }
        uint32_t ocount;
        if (!rb_vm_rd_len(r, &ocount)) return 0;
        char buf[512];
        size_t blen = 0;
        int emitted = 0, overflow = 0;
        buf[0] = 0;
        for (uint32_t j = 0; j < ocount; j++) {
            uint32_t kidx;
            uint8_t vtag;
            if (!rb_vm_rd_idx(r, &kidx) || !rb_vm_rd_u8(r, &vtag)) return 0;
            const char *kstr = rb_get_string(kidx);
            int is_pos = kstr && !strcmp(kstr, "position");
            int is_chr = kstr && !strcmp(kstr, "character");
            if (!is_pos && !is_chr) { if (!rb_vm_skip_value(r, vtag)) return 0; continue; }
            const char *val = NULL;
            if (vtag == RB_TAG_STR) {
                uint32_t sidx;
                if (!rb_vm_rd_idx(r, &sidx)) return 0;
                val = rb_get_string(sidx);
            } else if (vtag == RB_TAG_NULL) {
                val = "";    /* Rust: read_string_value().unwrap_or_default() */
            } else {
                /* Rust's read_string_value (vm.rs:398-408) returns None for any
                   tag other than NULL/STR WITHOUT consuming the payload, which
                   would leave this reader mid-value and corrupt every field after
                   this object. Consume it here so the stream stays aligned. */
                if (!rb_vm_skip_value(r, vtag)) return 0;
            }
            if (!val) val = "";
            if (!overflow) {
                int w = snprintf(buf + blen, sizeof(buf) - blen,
                                 "%s\"%s\":\"%s\"", emitted ? "," : "",
                                 is_pos ? "position" : "character", val);
                if (w < 0 || (size_t)w >= sizeof(buf) - blen) { buf[blen] = 0; overflow = 1; }
                else blen += (size_t)w;
            }
            emitted++;
        }
        /* The separator counts the pairs actually written, not the raw field
           index, so an unknown key ahead of "position" cannot push a leading
           comma into the flattened text. A pair too large to flatten is stored
           NULL rather than truncated: a truncated pair would still parse as a
           real, wrong requirement, and the evaluator rejects NULL instead. */
        if (!overflow) {
            char *s = malloc(strlen(buf) + 3);
            if (!s) return 0;
            s[0] = '{';
            strcpy(s + 1, buf);
            strcat(s, "}");
            out->arr[i].tag = RB_TAG_STR;
            out->arr[i].s = s;
        }
    }
    return 1;
}

Condition *rb_vm_read_condition_fields(Rdr *r, uint8_t variant) {
    uint32_t count;
    if (!rb_vm_rd_len(r, &count) || count > RB_MAX_COND_FIELD) return NULL;
    Condition *c = calloc(1, sizeof(Condition));
    if (!c) return NULL;
    c->variant = variant;
    for (uint32_t i = 0; i < count; i++) {
        uint32_t kidx;
        uint8_t tag;
        if (!rb_vm_rd_idx(r, &kidx) || !rb_vm_rd_u8(r, &tag)) goto fail;
        CondField *f = &c->fields[c->n_fields++];
        f->key = rb_vm_strdup(rb_get_string(kidx));
        if (!f->key) goto fail;
        if (!strcmp(f->key, "positions_characters") && tag == RB_TAG_ARRAY) {
            if (!read_positions_characters_value(r, &f->v)) goto fail;
        } else {
            f->v = read_cond_value(r, tag);
            if (f->v.tag == 0xFF) goto fail;
        }
    }
    return c;
fail:
    rb_free_condition(c);
    return NULL;
}

/* Mirror Condition's recursive values without interpreting nested effect variants. */
Condition *rb_vm_read_condition(Rdr *r) {
    uint8_t variant;
    if (!rb_vm_rd_u8(r, &variant)) return NULL;
    return rb_vm_read_condition_fields(r, variant);
}

/* ── effect tree ── */
static AbilityEffect *effect_new(void) {
    AbilityEffect *e = calloc(1, sizeof(AbilityEffect));
    if (e) { e->count = -1; e->action_type = RB_ACTION_CUSTOM; e->source_zone_id = -1; e->dest_zone_id = -1; rb_ledger_effect_alloc(e); }
    return e;
}
/* Use the single metered owner rb_effect_free (core/alloc.c); a local
   raw-free twin here bypassed the heap meter and diverged in arena builds. */
static int effect_add_child(AbilityEffect *e, AbilityEffect *c) {
    if (!e || !c || e->n_child >= RB_MAX_CHILD) { rb_effect_free(c); return 0; }
    e->child[e->n_child++] = c; return 1;
}
/* ── nested-object field readers (mirror the BcReader::*_value family) ─────
 *
 * WHY THIS EXISTS.  The Rust readers behind the generated effect decoder —
 * BcReader::read_dynamic_count_value (vm.rs:977-1030),
 * read_quoted_text_value (vm.rs:1175-1205),
 * read_or_ability_filters_value (vm.rs:1114-1157),
 * read_position_value (vm.rs:933-975) — all match on
 *
 *     TAG_OBJECT | TAG_OBJECT_VARIANT
 *
 * and only consume a variant byte in the OBJVAR case.  That is not defensive
 * slack: it is the ONLY shape the compiler emits for these values.
 * cards/compile_abilities.py enc_val (L216-259) writes a dict value as
 *
 *     0x09 + variant   when `action` is present and maps to a known opcode
 *     0x08             otherwise — NO variant byte
 *
 * `dynamic_count`, `quoted_text` and `or_ability_filters` are nested objects
 * with no `action` key, so they are written as 0x08 and never as 0x09.  The C
 * branch that required RB_TAG_OBJVAR was therefore DEAD: the key fell through
 * to the scalar tail at the bottom of rb_vm_decode_effect_body, rb_vm_skip_value()'d the
 * whole object, and retained nothing.  47 effect objects in cards/
 * abilities.json carry `dynamic_count` and 11 carry `quoted_text`, so every
 * one of them silently lost its data — and rb_effect_count /
 * rb_resolve_dynamic_count (dynamic_count.c:250) then saw no reference, no
 * base_reference and no calculation at all.
 *
 * The rule this helper encodes: a tag test must be made against the tag of
 * the value ACTUALLY AT THAT POSITION.  Testing the tag captured before the
 * length -- or against the parent's tag -- is the dead-branch class that killed
 * `positions_characters`; do not reintroduce it here.
 *
 * `want[]` is the Rust reader's own key list. Keys outside it are skipped,
 * exactly as the `_ => self.rb_vm_skip_value()?` arm does.
 *
 * Returns 1 when the value was consumed (success or benign skip), 0 on a
 * structural read failure, which must abort the whole effect as elsewhere. */
static int read_named_object(Rdr *r, uint8_t tag,
                             const char *const *want, int nwant,
                             AbilityEffect *e, const char *rename_key)
{
    if (tag == RB_TAG_NULL) return 1;
    if (tag != RB_TAG_OBJECT && tag != RB_TAG_OBJVAR) return rb_vm_skip_value(r, tag);
    if (tag == RB_TAG_OBJVAR) { uint8_t vb; if (!rb_vm_rd_u8(r, &vb)) return 0; }
    uint32_t count;
    if (!rb_vm_rd_len(r, &count)) return 0;
    for (uint32_t i = 0; i < count; i++) {
        uint32_t kidx; uint8_t vtag;
        if (!rb_vm_rd_idx(r, &kidx) || !rb_vm_rd_u8(r, &vtag)) return 0;
        const char *k = rb_get_string(kidx);
        int keep = 0;
        for (int j = 0; j < nwant; j++)
            if (k && !strcmp(k, want[j])) { keep = 1; break; }
        if (!keep) { if (!rb_vm_skip_value(r, vtag)) return 0; continue; }
        /* Stringify the way the scalar tail does, so one reader serves both
         * string and u8 fields. NULL carries no value, so nothing is stored --
         * which is Rust's None for the Option fields. */
        char number[24];
        const char *value = NULL;
        if (vtag == RB_TAG_STR) {
            uint32_t sidx;
            if (!rb_vm_rd_idx(r, &sidx)) return 0;
            value = rb_get_string(sidx);
        } else if (vtag == RB_TAG_I64) {
            int64_t v;
            if (!rb_vm_rd_int(r, &v)) return 0;
            snprintf(number, sizeof(number), "%lld", (long long)v);
            value = number;
        } else if (vtag == RB_TAG_TRUE)  { value = "true";  }
        else if (vtag == RB_TAG_FALSE)   { value = "false"; }
        else { if (!rb_vm_skip_value(r, vtag)) return 0; continue; }
        if (!value) continue;
        rb_effect_set_extra(e, k, value);
        /* `dynamic_count`'s wire key is "type" but the Rust struct member is
         * count_type, and dynamic_count.c:252 reads dc_extra(e, "count_type").
         * Publishing the struct name as well is what makes that lookup live;
         * without it the Option<String> field decoded in Rust is unreachable
         * in C even once the tag matches. */
        if (rename_key && !strcmp(k, rename_key))
            rbe_count_type_set(e, value);
    }
    return 1;
}

/* vm.rs:977-1030 read_dynamic_count_value */
static const char *const DC_KEYS[] = {
    "type", "reference", "mode", "base_reference", "calculation",
    "calculation_value",
};
static int effect_decode_dynamic_count(AbilityEffect *e, Rdr *r, uint8_t tag)
{
    return read_named_object(r, tag, DC_KEYS,
                             (int)(sizeof(DC_KEYS) / sizeof(DC_KEYS[0])),
                             e, "type");
}

/* vm.rs:1175-1205 read_quoted_text_value */
static const char *const QT_KEYS[] = { "text", "quoted_type" };
static int effect_decode_quoted_text(AbilityEffect *e, Rdr *r, uint8_t tag)
{
    return read_named_object(r, tag, QT_KEYS,
                             (int)(sizeof(QT_KEYS) / sizeof(QT_KEYS[0])),
                             e, NULL);
}

/* vm.rs:1161-1173 read_placement_order_value -- a TAG_STR that only ever maps
 * "any_order". Kept as its own reader so the vocabulary stays in one place if
 * the enum grows. */
static int effect_decode_placement_order(AbilityEffect *e, Rdr *r, uint8_t tag)
{
    if (tag == RB_TAG_NULL) return 1;
    if (tag != RB_TAG_STR) return rb_vm_skip_value(r, tag);
    uint32_t idx;
    if (!rb_vm_rd_idx(r, &idx)) return 0;
    rbe_placement_order_set(e, rb_get_string(idx));
    return 1;
}

/* vm.rs:912-942 read_position_value -- `position` is a PositionInfo: TAG_STR
 * keeps the flat spelling ("center"), and the OBJECT shape carries
 * { position, target }. The scalar tail in rb_vm_decode_effect_body only keeps
 * STR/I64/TRUE/FALSE/ARRAY and skips every object, so a nested PositionInfo was
 * dropped entirely: PL!S-bp7-010-N 「それをデッキの上から4番目に置いてもよい」
 * decoded with no `position` at all, cmf_effect_deck_pos returned -1 and the
 * card landed on TOP of the deck instead of index 3 (parity_int_gaps f1; Rust
 * twin bottom_card_accepted_to_fourth_from_top_test.rs:52-121 asserts
 * deck.get(3)). The inner `target` is stored under its own `position_target`
 * name so it cannot shadow the effect's real `target` field. */
static int effect_decode_position_object(AbilityEffect *e, Rdr *r, uint8_t tag)
{
    if (tag == RB_TAG_OBJVAR) { uint8_t vb; if (!rb_vm_rd_u8(r, &vb)) return 0; }
    uint32_t count;
    if (!rb_vm_rd_len(r, &count)) return 0;
    for (uint32_t i = 0; i < count; i++) {
        uint32_t kidx; uint8_t vtag;
        if (!rb_vm_rd_idx(r, &kidx) || !rb_vm_rd_u8(r, &vtag)) return 0;
        const char *k = rb_get_string(kidx);
        if (k && !strcmp(k, "position") && vtag == RB_TAG_STR) {
            uint32_t sidx; if (!rb_vm_rd_idx(r, &sidx)) return 0;
            rbe_position_set(e, rb_get_string(sidx));
        } else if (k && !strcmp(k, "target") && vtag == RB_TAG_STR) {
            uint32_t sidx; if (!rb_vm_rd_idx(r, &sidx)) return 0;
            rbe_position_target_set(e, rb_get_string(sidx));
        } else if (!rb_vm_skip_value(r, vtag)) {
            return 0;
        }
    }
    return 1;
}

/* decode a single effect from current cursor (assumes TAG_OBJVAR already read).
    Rust: TAG_OBJECT_VARIANT (0x09) + variant u8 + len + fields.
    The variant selects EffectKind but C stores only action string; we consume
    the byte and ignore it. Mirrors vm.rs:decode_ability_effect_direct . */
/* Name of a decoded Condition variant (RB_COND_*). Used to label the
   activation-condition marker below; Condition has no wire `type` string of its
   own in the C tree, only the variant byte. */
static const char *cond_variant_name(int v) {
    static const char *names[] = {
        "compound_condition",   "location_condition",   "comparison_condition",
        "movement_condition",   "group_condition",      "appearance_condition",
        "temporal_condition",   "state_condition",      "resource_condition",
        "ability_filter_condition", "score_threshold_condition",
        "choice_condition",     "complex_condition",    "position_condition",
        "opponent_choice_condition", "opponent_live_success",
        "no_excess_heart",      "always_true",          "any_of_condition",
        "all_revealed_match_heart_color"
    };
    int n = (int)(sizeof(names) / sizeof(names[0]));
    return (v >= 0 && v < n) ? names[v] : "unsupported_condition";
}

/* One string field off a decoded Condition tree. condition.c has a static
   get_str() for the same purpose but it is not visible from this file. */
static const char *cond_field_str(const Condition *c, const char *key) {
    if (!c || !key) return NULL;
    for (uint32_t i = 0; i < c->n_fields; i++) {
        const CondField *f = &c->fields[i];
        if (f->key && !strcmp(f->key, key) &&
            (f->v.tag == RB_TAG_STR || f->v.tag == RB_TAG_F64))
            return f->v.s;
    }
    return NULL;
}

/* ── R1c: typed filter-list pre-pass scanners ──
   Read a copied Rdr (never advance the caller's cursor): the legacy
   decode_extra_value CSV/JSON path still consumes the real bytes for
   compatibility, while these fill the typed string-table index slices /
   numeric lists on AbilityEffect. Return 1 only when the whole value parsed
   into the slice; on overflow or non-matching element tags the slice stays
   empty and consumers fall back to the legacy CSV path. */
static int scan_str_idx_list(Rdr scan, uint8_t tag, RbStrIdxList *out) {
    out->n = 0;
    if (tag != RB_TAG_ARRAY) return 0;
    uint32_t n;
    if (!rb_vm_rd_len(&scan, &n) || n > RB_STR_IDX_LIST_MAX) return 0;
    for (uint32_t i = 0; i < n; i++) {
        uint8_t st;
        if (!rb_vm_rd_u8(&scan, &st) || st != RB_TAG_STR) { out->n = 0; return 0; }
        uint32_t idx;
        if (!rb_vm_rd_idx(&scan, &idx)) { out->n = 0; return 0; }
        out->idx[out->n++] = (uint16_t)idx;
    }
    return 1;
}

static int scan_int_list(Rdr scan, uint8_t tag, int16_t *out, uint8_t *n_out) {
    *n_out = 0;
    if (tag != RB_TAG_ARRAY) return 0;
    uint32_t n;
    if (!rb_vm_rd_len(&scan, &n) || n > 8) return 0;
    for (uint32_t i = 0; i < n; i++) {
        uint8_t st;
        if (!rb_vm_rd_u8(&scan, &st) || st != RB_TAG_I64) { *n_out = 0; return 0; }
        int64_t v;
        if (!rb_vm_rd_int(&scan, &v) || v < 0 || v > 255) { *n_out = 0; return 0; }
        out[(*n_out)++] = (int16_t)v;
    }
    return 1;
}

static int scan_or_ability_filters(Rdr scan, uint8_t tag, RbAbBranch *out, uint8_t *n_out) {
    *n_out = 0;
    if (tag != RB_TAG_ARRAY) return 0;
    uint32_t n;
    if (!rb_vm_rd_len(&scan, &n) || n > 4) return 0;
    for (uint32_t i = 0; i < n; i++) {
        uint8_t st, variant;
        uint32_t cnt;
        if (!rb_vm_rd_u8(&scan, &st) || st != RB_TAG_OBJVAR ||
            !rb_vm_rd_u8(&scan, &variant) || !rb_vm_rd_len(&scan, &cnt)) { *n_out = 0; return 0; }
        RbAbBranch br;
        memset(&br, 0, sizeof br);
        br.ability_filter_idx = -1;
        for (uint32_t k = 0; k < cnt; k++) {
            uint32_t kidx;
            uint8_t vtag;
            if (!rb_vm_rd_idx(&scan, &kidx) || !rb_vm_rd_u8(&scan, &vtag)) { *n_out = 0; return 0; }
            const char *key = rb_get_string(kidx);
            if (key && !strcmp(key, "ability_filter") && vtag == RB_TAG_STR) {
                uint32_t sidx;
                if (!rb_vm_rd_idx(&scan, &sidx)) { *n_out = 0; return 0; }
                br.ability_filter_idx = (int16_t)sidx;
            } else if (key && !strcmp(key, "ability_filter_triggers")) {
                if (!scan_str_idx_list(scan, vtag, &br.triggers) &&
                    !rb_vm_skip_value(&scan, vtag)) { *n_out = 0; return 0; }
            } else {
                if (!rb_vm_skip_value(&scan, vtag)) { *n_out = 0; return 0; }
            }
        }
        out[(*n_out)++] = br;
    }
    return 1;
}

static AbilityEffect *decode_effect_value(Rdr *r, uint8_t tag);
AbilityEffect *rb_vm_decode_effect_body(Rdr *r) {
    uint8_t variant;
    if (!rb_vm_rd_u8(r, &variant)) return NULL;
    uint32_t count, i;
    if (!rb_vm_rd_len(r, &count)) return NULL;
    AbilityEffect *e = effect_new();
    if (!e) return NULL;
    for (i = 0; i < count; i++) {
        uint32_t kidx; if (!rb_vm_rd_idx(r, &kidx)) goto fail;
        const char *key = rb_get_string(kidx);
        uint8_t tag; if (!rb_vm_rd_u8(r, &tag)) goto fail;
        if (key) {
            Rdr tscan = *r;
            if (!strcmp(key, "group_names"))
                scan_str_idx_list(tscan, tag, &e->filter_group_names);
            else if (!strcmp(key, "exclude_group_names"))
                scan_str_idx_list(tscan, tag, &e->filter_exclude_group_names);
            else if (!strcmp(key, "characters"))
                scan_str_idx_list(tscan, tag, &e->filter_characters);
            else if (!strcmp(key, "exclude_characters"))
                scan_str_idx_list(tscan, tag, &e->filter_exclude_characters);
            else if (!strcmp(key, "card_names"))
                scan_str_idx_list(tscan, tag, &e->filter_card_names);
            else if (!strcmp(key, "ability_filter_triggers"))
                scan_str_idx_list(tscan, tag, &e->filter_ability_filter_triggers);
            else if (!strcmp(key, "heart_colors"))
                scan_str_idx_list(tscan, tag, &e->filter_heart_colors);
            else if (!strcmp(key, "cost_values"))
                scan_int_list(tscan, tag, e->filter_cost_values, &e->n_filter_cost_values);
            else if (!strcmp(key, "or_ability_filters"))
                scan_or_ability_filters(tscan, tag, e->filter_or_branches, &e->n_filter_or_branches);
        }

        if (key && strcmp(key, "text") == 0) {
            free(e->text); e->text = rd_string_val(r, tag);  continue;
        }
        if (key && (!strcmp(key, "action") || !strcmp(key, "type") ||
                    !strcmp(key, "cost_type"))) {
            char *s = rd_string_val(r, tag);
            /* effect_decoder_gen.rs:12-24: empty/missing -> ActionType::default()
               (Custom); unknown non-empty wire string leaves action at Custom
               (Rust log::error!, not note_decode_fallback). */
            int at = (s && s[0]) ? rb_action_type_from_str(s) : -1;
            e->action_type = at >= 0 ? (int16_t)at : (int16_t)RB_ACTION_CUSTOM;
            e->action_type_valid = (uint8_t)(at >= 0);
            free(s);
             continue;
        }
        if (key && (!strcmp(key, "source") || !strcmp(key, "destination") ||
                    !strcmp(key, "target") || !strcmp(key, "zone"))) {
            char *s = rd_string_val(r, tag);
            if (s && (strcmp(key, "target") != 0) &&
                s && rb_zone_from_source_str(s) == RB_CORE_ZONE_UNKNOWN) {
                rb_note_decode_fallback(r->ability, key, s);
            }
            if (!strcmp(key, "source") || !strcmp(key, "zone")) {
                rb_effect_set_source_str(e, s);
                free(s);
            } else if (!strcmp(key, "destination")) {
                rb_effect_set_dest_str(e, s);
                free(s);
            } else { free(e->target); e->target = s; }
            
            continue;
        }
        if (key && strcmp(key, "count") == 0) {
            if (tag == RB_TAG_I64) { int64_t v; if (rb_vm_rd_int(r, &v)) { e->count = (int)v;  } }
            else { rb_vm_skip_value(r, tag);  }
            continue;
        }
        if (key && (strcmp(key, "condition") == 0)) {
            e->has_condition = 1;
            if (tag == RB_TAG_OBJVAR) { e->condition = rb_vm_read_condition(r);  }
            else { rb_vm_skip_value(r, tag);  }
            continue;
        }
        /* activation_condition_parsed — effect_decoder_gen.rs:159,
           "activation_condition_parsed" => ek.activation_condition_parsed =
           bc.read_condition_value(), i.e. Option<Box<Condition>>: TAG_NULL ->
           None, TAG_OBJECT_VARIANT -> the tree, anything else -> None
           (vm.rs:555-565). It is a *separate* gate from `condition`, checked on
           its own in resolver.rs:456-494 and required in ADDITION to `condition`.

           13 abilities in cards/abilities.json carry it, and it is the only
           gate on all of them: a location_condition pinning the host to
           left_side/right_side/center, an appearance_condition with
           activation_position "left_side,right_side", 「このカードが控え室にある場合」
           (discard), 「このカードが手札にある場合」 (hand), and two
           success_live_card_zone score >= 6 conditions. Before this branch the
           key fell through to the scalar tail at the bottom of the loop, which
           rb_vm_skip_value()d the whole nested object and retained nothing — so
           rb_can_activate_effect's activation-condition branch (resolver.c:596)
           and rb_resolver_needs_gate's activation term (resolver.c:891) were
           dead: `needs_gate` was always `condition != NULL`, and an ability
           with only an activation condition was never gated at all.

           The tree is decoded for real (rb_vm_read_condition, so a malformed
           activation condition is caught here exactly as a malformed `condition`
           is) and RETAINED in AbilityEffect::activation_condition (rabuka.h,
           beside result_condition), so rb_can_activate_effect can evaluate the
           actual gate instead of a presence marker. The "true:<variant>:..."
           extra is still recorded under the SAME wire key: it is the accessor
           needs_gate in rb_resolve_ability looks up, and it folds
           location/position into the value so a debug dump identifies the gate.

           effect_free (above) releases the retained tree, so it is not leaked. */
        if (key && strcmp(key, "activation_condition_parsed") == 0) {
            if (tag == RB_TAG_OBJVAR) {
                Condition *c = rb_vm_read_condition(r);
                if (c) {
                    /* Extras in this decoder are "true"/"false" strings, so the
                       marker follows that convention; the variant is folded in
                       so the gate is identifiable in a debug dump. */
                    char marker[80];
                    const char *loc = cond_field_str(c, "location");
                    const char *pos = cond_field_str(c, "position");
                    if (loc || pos)
                        snprintf(marker, sizeof(marker), "true:%s:%s%s",
                                 cond_variant_name(c->variant),
                                 loc ? loc : "-", pos ? pos : "");
                    else
                        snprintf(marker, sizeof(marker), "true:%s",
                                 cond_variant_name(c->variant));
                    rb_effect_set_extra(e, key, marker);
                    /* Retain the decoded tree itself; the marker above is a
                       convenience, not the gate. Guard the (theoretically
                       impossible) duplicate key so nothing leaks. */
                    if (e->activation_condition) rb_free_condition(e->activation_condition);
                    e->activation_condition = c;
                }
            } else { rb_vm_skip_value(r, tag); }
            continue;
        }
        /* Nested-object filter fields the generated decoder reads with a
         * dedicated BcReader method. The tag test is against `tag` -- the tag
         * of THIS value -- and both TAG_OBJECT and TAG_OBJECT_VARIANT are
         * accepted, because those are the two the compiler can emit for a
         * dict with no `action` key (see read_named_object). Requiring
         * RB_TAG_OBJVAR made all three branches unreachable; 47 effect
         * objects carry dynamic_count and 11 carry quoted_text. */
        if (key && !strcmp(key, "dynamic_count")) {
            if (!effect_decode_dynamic_count(e, r, tag)) goto fail;
            
            continue;
        }
        if (key && !strcmp(key, "quoted_text")) {
            if (!effect_decode_quoted_text(e, r, tag)) goto fail;
            
            continue;
        }
        if (key && !strcmp(key, "placement_order")) {
            if (!effect_decode_placement_order(e, r, tag)) goto fail;
            
            continue;
        }
        /* Boolean wire fields. The wire encodes all six as BOOL
           (engine/src/ability/effect_decoder_gen.rs:55-59,63,73 read_bool_value:
           TAG_NULL -> None, TAG_TRUE -> Some(true), TAG_FALSE -> Some(false)).
           Previously this branch only ever *set* a struct flag and called
           rb_vm_skip_value(), so the key/value pair was thrown away: `non_stackable` was
           lost outright (core/card.c:626 rb_effect_non_stackable_any reads the extra
           and therefore always returned "no"), `optional` was lost outright
           (core/modifiers.c:463 cost_extra_flag(e,"optional") was always 0), and
           `max`/`conditional`/`conditional_negation`/`is_further` were lost whenever
           the value was false. The pair is now retained as an extra as well as
           driving the struct flag, so both the struct-field readers and the
           extras-table readers see the same truth. */
        if (key && (!strcmp(key, "optional") || !strcmp(key, "non_stackable") ||
                    !strcmp(key, "conditional") || !strcmp(key, "conditional_negation") ||
                    !strcmp(key, "is_further") || !strcmp(key, "max") ||
                    /* effect_decoder_gen.rs:89 -- the per-unit activation
                       history marker on a gain_resource effect
                       (PL!-pb2-010-P＋). Without the pair retained, the
                       per-unit tally cannot tell the history arm apart from a
                       plain stage count (per_unit.rs:468-493). */
                    !strcmp(key, "activated_this_turn"))) {
            const char *sv = NULL;
            char nbuf[24];
            int b = 0;
            if (tag == RB_TAG_TRUE) { b = 1; sv = "true"; }
            else if (tag == RB_TAG_FALSE) { b = 0; sv = "false"; }
            else if (tag == RB_TAG_I64) {
                int64_t v;
                if (!rb_vm_rd_int(r, &v)) goto fail;
                b = (v != 0);
                snprintf(nbuf, sizeof(nbuf), "%lld", (long long)v);
                sv = nbuf;
            } else { rb_vm_skip_value(r, tag);  continue; }
            if (!strcmp(key, "optional") && b) e->is_optional = 1;
            if (!strcmp(key, "conditional") && b) e->conditional_flag = 1;
            if (!strcmp(key, "conditional_negation") && b) e->conditional_negation = 1;
            if (!strcmp(key, "is_further") && b) e->is_further = 1;
            rb_effect_set_extra(e, key, sv);
            
            continue;
        }
        /* compound sub-conditions (mirror AbilityEffect::compound.result_condition /
            alternative_condition — Conditions decoded into dedicated fields so the
            generic pre-order walk in rb_execute_effect_ex never double-evaluates them). */
        if (key && (strcmp(key, "result_condition") == 0 ||
                    strcmp(key, "alternative_condition") == 0)) {
            if (tag == RB_TAG_OBJVAR) {
                Condition *c = rb_vm_read_condition(r);
                if (strcmp(key, "result_condition") == 0) e->result_condition = c;
                else e->alternative_condition = c;
                
            } else { rb_vm_skip_value(r, tag);  }
            continue;
        }
        /* nested effect(s) */
        if (key && (!strcmp(key, "actions") || !strcmp(key, "effect_steps") ||
                    !strcmp(key, "costs"))) {
            if (tag == RB_TAG_ARRAY) {
                uint32_t n; if (rb_vm_rd_len(r, &n)) {
                    for (uint32_t j = 0; j < n; j++) {
                        uint8_t st; if (!rb_vm_rd_u8(r, &st)) goto fail;
                        if (st == RB_TAG_OBJVAR) {
                            AbilityEffect *c = rb_vm_decode_effect_body(r);
                            if (!c || !effect_add_child(e, c)) goto fail;
                        } else rb_vm_skip_value(r, st);
                    }
                    
                }
            } else { rb_vm_skip_value(r, tag);  }
            continue;
        }
        /* `options` are the alternatives a choice effect offers; which one is
           taken is decided at resolution, per rules 1.09 §9.6.3 (text that
           says ～選び / ～選ぶ). */
        if (key && strcmp(key, "options") == 0) {
            if (tag == RB_TAG_ARRAY) {
                uint32_t n; if (rb_vm_rd_len(r, &n)) {
                    for (uint32_t j = 0; j < n && e->n_options < RB_MAX_CHILD; j++) {
                        uint8_t st; if (!rb_vm_rd_u8(r, &st)) break;
                        if (st == RB_TAG_OBJVAR) {
                            AbilityEffect *c = rb_vm_decode_effect_body(r);
                            if (c) e->options[e->n_options++] = c;
                        } else rb_vm_skip_value(r, st);
                    }
                    
                }
            } else { rb_vm_skip_value(r, tag);  }
            continue;
        }
        if (key && (strcmp(key, "look_action") == 0 || strcmp(key, "select_action") == 0)) {
            if (tag == RB_TAG_OBJVAR) {
                AbilityEffect *c = rb_vm_decode_effect_body(r);
                if (c) {
                    if (!strcmp(key, "look_action")) {
                        rb_effect_free(e->look_action);
                        e->look_action = c;
                    } else {
                        rb_effect_free(e->select_action);
                        e->select_action = c;
                    }
                }
                
            } else { rb_vm_skip_value(r, tag);  }
            continue;
        }
        /* compound sub-effects (mirror AbilityEffect::compound primary/alternative/
            followup/optional/conditional). Decoded into dedicated fields (NOT child[])
            so branch ordering is unambiguous and the pre-order walk in rb_execute_effect_ex
            does not double-execute them. */
        if (key && (!strcmp(key, "primary_effect") ||
                    !strcmp(key, "alternative_effect") ||
                    !strcmp(key, "followup_action") ||
                    !strcmp(key, "optional_action") ||
                    !strcmp(key, "conditional_action") ||
                    !strcmp(key, "resource_on_select") ||
                    !strcmp(key, "opponent_action"))) {
            if (tag == RB_TAG_OBJVAR) {
                AbilityEffect *c = rb_vm_decode_effect_body(r);
                if (c) {
                    if (!strcmp(key, "primary_effect")) { rb_effect_free(e->primary_effect); e->primary_effect = c; }
                    else if (!strcmp(key, "alternative_effect")) { rb_effect_free(e->alternative_effect); e->alternative_effect = c; }
                    else if (!strcmp(key, "followup_action")) { rb_effect_free(e->followup_action); e->followup_action = c; }
                    else if (!strcmp(key, "optional_action")) { rb_effect_free(e->optional_action); e->optional_action = c; }
                    else if (!strcmp(key, "conditional_action")) { rb_effect_free(e->conditional_action); e->conditional_action = c; }
                    else if (!strcmp(key, "resource_on_select")) { rb_effect_free(e->resource_on_select); e->resource_on_select = c; }
                    else { rb_effect_free(e->opponent_action); e->opponent_action = c; }
                }
                
            } else { rb_vm_skip_value(r, tag);  }
            continue;
        }
        if (key && strcmp(key, "gained_effect") == 0) {
            e->gained_effect = decode_effect_value(r, tag);
            
            continue;
        }
        /* compound scalar fields mirrored from AbilityEffect::compound / root. These
           are also retained as extras (below) for callers that read them as strings.

           `max_repeats` is the wire ALIAS for `repeat_limit`:
           effect_decoder_gen.rs:241 `"max_repeats" => { ek.repeat_limit =
           bc.read_u8_value(); Some(true) }`. Only the literal `repeat_limit` was
           handled here, and `repeat_limit` does not occur ANYWHERE in the current
           cards/abilities.json (0 occurrences) while `max_repeats` occurs 6 times.
           So the branch was dead for every real ability: max_repeats fell to the
           scalar tail below and was stored under the key "max_repeats", which
           rb_effect_repeat_limit_any (core/card.c) never reads -- it looks at the
           struct field and at the extra "repeat_limit". Result:
             - repeat_procedure rendered "Repeat up to 1 times" where the card
               says 4 (its own count is absent, so describe.rs's
               `unwrap_or(c.unwrap_or(1))` fell back to 1);
             - perform_yell rendered "Perform 1 yell" instead of "Perform up to 4
               yells", collapsing to the amt==mx branch.
           Both are the effect losing its repeat limit at DECODE time, which is the
           defect class this decoder exists to prevent. `repeat_limit` is retained
           under BOTH names so either accessor resolves it. */
        if (key && (!strcmp(key, "repeat_limit") || !strcmp(key, "max_repeats"))) {
            char buf[24];
            if (tag == RB_TAG_I64) {
                int64_t v;
                if (!rb_vm_rd_int(r, &v)) goto fail;
                e->repeat_limit = (int)v;
                snprintf(buf, sizeof(buf), "%lld", (long long)v);
            } else {
                /* Rust's read_u8_value maps TAG_NULL and every non-I64 tag to
                   None, so the struct field must stay untouched. */
                if (!rb_vm_skip_value(r, tag)) goto fail;
                
                buf[0] = '\0';
            }
            /* Retain under BOTH names. A wire object never carries the same key
               twice, so `key` is one of the two; mirroring the value onto the
               other guarantees rb_effect_repeat_limit_any -- which reads the
               struct field first and only then the extra "repeat_limit" -- sees
               the limit whichever name the card used. */
            if (buf[0]) {
                if (!rbe_repeat_limit_set(e, buf)) goto fail;
                if (strcmp(key, "repeat_limit") &&
                    !rb_effect_set_extra(e, key, buf)) goto fail;
                
            }
            continue;
        }
        /* `energy` is the wire ALIAS for `energy_count`:
           effect_decoder_gen.rs:240 `"energy" => { ek.energy_count =
           bc.read_u8_value(); Some(true) }` -- the SAME `ek` slot as the
           `"energy_count"` arm at :176. Rust has no second name for it: both
           spellings land on the single `energy_count: Option<u8>` field of
           AbilityEffect (ability/types.rs:315, carried into the struct literal
           at :536).

           Measured on cards/abilities.json (MD5 f459f727c852784095d33cb980034211,
           working tree): `"energy"` occurs 85 times as a key and `"energy_count"`
           only 12, i.e. the ALIAS is the dominant spelling by 7x. Every value is
           in 1..=6, so no card is lost to the u8 gate. The same shape as the
           `max_repeats` arm above: before this branch `energy` fell through to
           the scalar tail below and was retained under its own raw key only, so
           every reader that asks for the canonical `energy_count` came back None
           -- describe.c:1320 (place_energy_under_member) and :1537 (the pay_energy
           COST) both go through d_u8_extra(e, "energy_count") with no alias
           fallback, and misc.c:777 extra_int(e, "energy_count", -1) likewise.
           That is why 「{{icon_energy.png|E}}を2枚 paying 2 energy」 still described
           and executed as a single energy: the amount was dropped at DECODE time.
           cost.c / core/card.c / game_setup.c already consult both spellings via
           rb_cost_energy_count_any, and compound.c's Q92 path calls exactly that,
           so those stay correct either way -- this change is what makes the
           canonical name readable for everyone.

           read_u8_value (vm.rs:457-468 -> read_u32_value) maps TAG_NULL to None
           and every non-I64 tag to None as well, and for I64 only accepts
           `u8::try_from(int).ok()` -- 0..=255. A negative or >255 integer is
           therefore None in Rust and is retained under NEITHER name here, so the
           C never invents a value Rust dropped. */
        if (key && (!strcmp(key, "energy") || !strcmp(key, "energy_count"))) {
            char buf[24];
            buf[0] = '\0';
            if (tag == RB_TAG_I64) {
                int64_t v;
                if (!rb_vm_rd_int(r, &v)) goto fail;
                if (v >= 0 && v <= 255) snprintf(buf, sizeof(buf), "%lld", (long long)v);
            } else {
                /* Not TAG_I64: read_u8_value returns None without touching the
                   field. The value still has to be consumed to keep the reader
                   in sync, exactly as the max_repeats arm above does. */
                if (!rb_vm_skip_value(r, tag)) goto fail;
            }
            if (buf[0]) {
                /* Canonical name first: it is what every reader asks for. */
                int ok = rbe_energy_count_set(e, buf);
                /* Mirror onto the wire spelling when it is a different name. The
                   mirror is best-effort: if the key has no typed descriptor in
                   rb_effect_extras.h, rb_effect_set_extra returns 0 and MUST NOT
                   fail the whole ability here — Rust stores this value in a
                   struct field — so a miss degrades to the canonical field. */
                if (ok && strcmp(key, "energy_count")) rb_effect_set_extra(e, key, buf);
            }
            continue;
        }
        if (key && !strcmp(key, "per_unit_count") && tag == RB_TAG_I64) {
            int64_t v; if (rb_vm_rd_int(r, &v)) { e->per_unit_count = (int)v;  }
            continue;
        }
        if (key && !strcmp(key, "cost_reduction_per_group") && tag == RB_TAG_I64) {
            int64_t v; if (rb_vm_rd_int(r, &v)) { e->cost_reduction_per_group = (int)v;  }
            continue;
        }
        if (key && !strcmp(key, "id") && tag == RB_TAG_STR) {
            uint32_t idx; if (rb_vm_rd_idx(r, &idx)) { const char *s = rb_get_string(idx); if (s) { strncpy(e->id_field, s, 31); e->id_field[31]=0;  } }
            continue;
        }
        /* `card_type` is a TYPED field, not a raw string, and this is the only
         * writer of AbilityEffect::card_type_field in the tree.
         *
         * Rust: effect_decoder_gen.rs:81 `"card_type" => { ek.card_type =
         * bc.read_card_type_value(); Some(true) }`, and read_card_type_value
         * (vm.rs:479-489) is `CardType::from_card_str(get_string(idx)?)`.
         * CardType::from_card_str (core/card.rs) has EXACTLY three arms and its
         * miss arm is `_ => None`, so `AbilityEffect::card_type` is
         * `Option<CardType>` -- the raw spelling cannot survive the decode in
         * Rust, by construction.
         *
         * Measured over the corpus (985 abilities, 2230 decoded effects, via
         * rb_decode_card_ability + the real decoder): 817 effects spell
         * `card_type` inside the vocabulary (member_card 442, live_card 121,
         * energy_card 86) and **168 spell it OUTSIDE it** -- `card` 167 and
         * `member` 1 -- spread over **149 of the 985 abilities**
         * (actions: move_cards 146, gain_resource 21, modify_cost 1).
         * Storing the raw string made the C disagree with Rust at five
         * independent consumers, because every one of them tests the field for
         * mere NON-EMPTINESS rather than for a vocabulary:
         *   core/card.c:959  card_filter_from_effect copies it into
         *     RbCardFilter.card_type, which core/card.c:1107 counts in
         *     `has_filter` -> an all-else-empty effect becomes "filtered",
         *     and util.c:1547 then rejects EVERY card (`card_type == "card"`
         *     matches none) -> empty candidate set, silent no-op.
         *   ability/choice/choice_emit.c puts it straight into RbChoice.card_type;
         *     Rust can only ever place one of the three names there
         *     (`card_type_any().map(CardType::as_card_str)`).
         *   ability/compound.c:467-469 has a `!strcmp(ct,"member")` arm that
         *     exists precisely because this field held the raw spelling; Rust
         *     sees None there and keeps self_target inheritable.
         *   ability/dynamic_count.c:654-655 passes it to dc_per_unit_units.
         *   ability/describe.c:357-367 re-derives it correctly through
         *     rb_effect_card_type_from_str, i.e. it was the only one of the
         *     five that did NOT inherit the bug -- which is what made the
         *     other four look covered.
         *
         * On a miss BOTH the struct field and the `card_type` extra stay unset.
         * The extra matters: core/card.c:959 and dynamic_count.c:655 both read
         * `card_type_field[0] ? field : fx_extra(e, "card_type")`, so leaving
         * the raw spelling in the extras table would re-introduce exactly the
         * divergence the empty field removes. (Measured: today the extras
         * table never holds a `card_type` at all -- 0 of 2230 effects -- because
         * this branch `continue`s before the scalar tail, so that fallback is
         * already dead and stays dead.) Rust drops the string too, so nothing
         * that Rust can observe is lost. */
        /* member_card / live_card / energy_card are exactly the three card
           types of rules 1.09 §2.2.2 (カードタイプ), so any other spelling is
           Rust's `_ => None` and sets neither the struct field nor the extra. */
        if (key && !strcmp(key, "card_type") && tag == RB_TAG_STR) {
            uint32_t idx;
            if (!rb_vm_rd_idx(r, &idx)) goto fail;
            const char *s = rb_get_string(idx);
            if (rb_effect_card_type_from_str(s) != RB_ECT_OTHER) {
                strncpy(e->card_type_field, s, 23);
                e->card_type_field[23] = 0;
                
            } else {
                e->card_type_field[0] = 0;   /* Rust's `_ => None` */
                
            }
            continue;
        }
        if (key && !strcmp(key, "self_target") && tag == RB_TAG_STR) {
            uint32_t idx;
            if (!rb_vm_rd_idx(r, &idx)) goto fail;
            const char *s = rb_get_string(idx);
            if (s) { strncpy(e->self_target_field, s, 7); e->self_target_field[7]=0; }
            
            continue;
        }
        if (key && !strcmp(key, "self_target") &&
            (tag == RB_TAG_TRUE || tag == RB_TAG_FALSE)) {
            /* effect_decoder_gen.rs:79 reads self_target with read_bool_value(), so
               the wire carries TRUE/FALSE, not a string. The struct field used to be
               filled only for TAG_STR and was therefore dead for all card data. */
            const char *sv = tag == RB_TAG_TRUE ? "true" : "false";
            strncpy(e->self_target_field, sv, 7); e->self_target_field[7] = 0;
            rb_effect_set_extra(e, key, sv);
            
            continue;
        }
        /* `per_unit` is BOOL (effect_decoder_gen.rs:89 read_bool_value) and `distinct`
           is BOOL-or-STR (vm.rs:1051 read_distinct_value: NULL -> None,
           FALSE -> DistinctType::CardName, TRUE -> DistinctType::True,
           STR -> "card_name" | "true" | "distinct" enable the filter).
           The old code required RB_TAG_I64, so AbilityEffect.per_unit and
           AbilityEffect.distinct_flag were 0 for every effect in the corpus. The raw
           value is still retained as an extra so the extras-table readers
           (cost.c:cr_per_unit, compound.c:eff_distinct_any, dynamic_count.c,
           resolver.c, core/modifiers.c) keep seeing it unchanged. */
        if (key && (!strcmp(key, "per_unit") || !strcmp(key, "distinct"))) {
            int is_per_unit = !strcmp(key, "per_unit");
            const char *sv = NULL;
            char nbuf[24];
            int flag = 0, have = 1;
            if (tag == RB_TAG_TRUE) { flag = 1; sv = "true"; }
            else if (tag == RB_TAG_FALSE) { flag = 0; sv = "false"; }
            else if (tag == RB_TAG_NULL) { have = 0; }
            else if (tag == RB_TAG_I64) {
                int64_t v;
                if (!rb_vm_rd_int(r, &v)) goto fail;
                flag = (int)v;
                snprintf(nbuf, sizeof(nbuf), "%lld", (long long)v);
                sv = nbuf;
            } else if (tag == RB_TAG_STR) {
                uint32_t idx;
                if (!rb_vm_rd_idx(r, &idx)) goto fail;
                const char *s = rb_get_string(idx);
                sv = s ? s : "";
                flag = (!strcmp(sv, "card_name") || !strcmp(sv, "true") ||
                        !strcmp(sv, "distinct"));
            } else { rb_vm_skip_value(r, tag);  continue; }
            if (have) { if (is_per_unit) e->per_unit = flag; else e->distinct_flag = flag; }
            if (sv) rb_effect_set_extra(e, key, sv);
            
            continue;
        }
        /* scalar extras (stringify) — also handle heart_colors array */
        if (key && !strcmp(key, "position") &&
            (tag == RB_TAG_OBJECT || tag == RB_TAG_OBJVAR)) {
            if (!effect_decode_position_object(e, r, tag)) goto fail;
            
            continue;
        }
        if (tag == RB_TAG_STR) {
            uint32_t idx; if (rb_vm_rd_idx(r, &idx)) { rb_effect_set_extra(e, key, rb_get_string(idx)); }
        } else if (tag == RB_TAG_I64) {
            int64_t v; if (rb_vm_rd_int(r, &v)) { char buf[24]; snprintf(buf,sizeof(buf),"%lld",(long long)v); rb_effect_set_extra(e, key, buf); }
        } else if (tag == RB_TAG_TRUE) {
            rb_effect_set_extra(e, key, "true"); 
        } else if (tag == RB_TAG_FALSE) {
            rb_effect_set_extra(e, key, "false"); 
        } else if (tag == RB_TAG_ARRAY) {
            char *value = decode_extra_value(r, tag);
            if (!value) return NULL;
            /* heart_colors are the heart-icon colours of rules 1.09 §2.1.1
               (2.1.1.1 coloured icons, 2.1.1.2 colourless, 2.1.1.3 all-colour).
               The mirror below stores a single-colour list under the singular
               key as well, because some readers ask for `heart_color`. */
            int ok = rb_effect_set_extra(e, key, value);
            if (ok && key && !strcmp(key, "heart_colors") && !strchr(value, ',')) {
                ok = rbe_heart_color_set(e, value);
            }
            free(value);
            
            if (!ok) goto fail;
        } else {
            rb_vm_skip_value(r, tag);
            
        }
    }
    return e;

fail:
    rb_effect_free(e);
    return NULL;
}

/* decode an optional effect value (TAG_NULL -> NULL) */
static AbilityEffect *decode_effect_value(Rdr *r, uint8_t tag) {
    if (tag == RB_TAG_NULL) return NULL;
    if (tag == RB_TAG_OBJVAR) return rb_vm_decode_effect_body(r);
    rb_vm_skip_value(r, tag);
    return NULL;
}

/* ── Keyword decode (mirrors vm.rs keyword_from_str / decode_keywords) ── */

/* The names are the game keywords of rules 1.09 §11, and the Rust enum's
   comments pin each one's number: Turn1 11.2 (once per turn), Turn2 11.3
   (twice per turn), Debut 11.5 (appearance), LiveStart 11.6, LiveSuccess
   11.7, Center 11.8, LeftSide 11.9, RightSide 11.10, PositionChange 11.11,
   FormationChange 11.12 (engine/src/core/card/data.rs, `enum Keyword`). */
static const struct { const char *s; RbKeyword kw; } g_kw_map[] = {
    { "Turn1",          RB_KW_TURN1 },
    { "Turn2",          RB_KW_TURN2 },
    { "Debut",          RB_KW_DEBUT },
    { "LiveStart",      RB_KW_LIVE_START },
    { "LiveSuccess",    RB_KW_LIVE_SUCCESS },
    { "Center",         RB_KW_CENTER },
    { "LeftSide",       RB_KW_LEFT_SIDE },
    { "RightSide",      RB_KW_RIGHT_SIDE },
    { "PositionChange", RB_KW_POSITION_CHANGE },
    { "FormationChange",RB_KW_FORMATION_CHANGE },
    { NULL, RB_KW_COUNT }
};

RbKeyword rb_keyword_from_str(const char *s) {
    if (!s) return RB_KW_COUNT;
    for (int i = 0; g_kw_map[i].s; i++)
        if (!strcmp(g_kw_map[i].s, s)) return g_kw_map[i].kw;
    return RB_KW_COUNT;
}

static int decode_keywords_value(Rdr *r, uint8_t tag, unsigned char *out,
                                 int cap, uint8_t *count, uint8_t *present) {
    if (!count) return 0;
    *count = 0;
    if (present) *present = 0;
    if (tag == RB_TAG_NULL) return 1;
    if (tag != RB_TAG_ARRAY || !out || cap <= 0) return 0;
    uint32_t n;
    if (!rb_vm_rd_len(r, &n)) return 0;
    if (present) *present = 1;
    for (uint32_t i = 0; i < n; i++) {
        uint8_t st;
        if (!rb_vm_rd_u8(r, &st) || st != RB_TAG_STR) return 0;
        uint32_t idx;
        if (!rb_vm_rd_idx(r, &idx)) return 0;
        const char *s = rb_get_string(idx);
        if (!s) return 0;
        RbKeyword kw = rb_keyword_from_str(s);
        if (kw == RB_KW_COUNT) {
            rb_note_decode_fallback(r->ability, "keyword", s);
        } else if (*count < cap) {
            out[(*count)++] = (unsigned char)kw;
        }
    }
    return 1;
}

int rb_decode_keywords(const unsigned char *arr, uint32_t arr_len, RbKeyword *out, int max) {
    if (!arr || arr_len == 0 || !out || max <= 0) return 0;
    Rdr r = { arr, arr + arr_len, -1 };
    uint8_t tag;
    uint8_t count, present;
    if (!rb_vm_rd_u8(&r, &tag) ||
        !decode_keywords_value(&r, tag, (unsigned char *)out, max, &count, &present)) {
        return 0;
    }
    return present ? count : 0;
}

/* ── Empty-bytecode audit (mirrors vm.rs count_empty_bytecode_abilities) ──
   Counts abilities whose compiled slice is empty (offset delta == 0). These
   decode to Ability::default() in Rust; the C engine returns success with a
   default Ability for them. */
int rb_count_empty_bytecode_abilities(void) {
    int n = 0;
    for (uint32_t i = 0; i < RBKA_NUM_ABILITIES; i++)
        if (g_offset_deltas[i] == 0) n++;
    return n;
}

/* ── Ability decode (mirrors vm.rs get_ability + decode_ability) ──
   Returns 1 on success (including empty slices -> default Ability), 0 on
   decode failure. Empty slices produce a default Ability (use_limit=-1, all
   NULL/0) exactly like Rust's Ability::default(). */
int rb_decode_ability(uint32_t idx, Ability *out) {
    uint32_t len;
    const unsigned char *slice = rb_bc_slice(idx, &len);
    memset(out, 0, sizeof(*out));
    out->use_limit = -1;
    if (!slice || len == 0) return 1; /* empty slice -> default Ability (mirrors Rust) */
    Rdr r = { slice, slice + len, (int)idx };
    uint8_t tag;
    if (!rb_vm_rd_u8(&r, &tag) || tag != RB_TAG_OBJECT) return 0;
    uint32_t count;
    if (!rb_vm_rd_len(&r, &count)) return 0;
    for (uint32_t i = 0; i < count; i++) {
        uint32_t kidx; if (!rb_vm_rd_idx(&r, &kidx)) return 0;
        const char *key = rb_get_string(kidx);
        if (!rb_vm_rd_u8(&r, &tag)) return 0;
        if (key && strcmp(key, "full_text") == 0) { out->full_text = rd_string_val(&r, tag); }
        else if (key && strcmp(key, "triggerless_text") == 0) { out->triggerless_text = rd_string_val(&r, tag); }
        else if (key && strcmp(key, "triggers") == 0) { out->triggers = rd_string_val(&r, tag); }
        else if (key && strcmp(key, "use_limit") == 0) {
            if (tag == RB_TAG_I64) { int64_t v; if (rb_vm_rd_int(&r, &v)) out->use_limit = (int)v; } else rb_vm_skip_value(&r, tag);
        }
        else if (key && strcmp(key, "is_null") == 0) {
            if (tag == RB_TAG_TRUE) out->is_null = 1; else if (tag == RB_TAG_FALSE) out->is_null = 0; else rb_vm_skip_value(&r, tag);
        }
        /* `cost` is the ability's cost; paying it, and the rule that an
           unpayable cost forbids the play entirely, is rules 1.09 §9.4
           (コストと支払い, 9.4.2.3). */
        else if (key && strcmp(key, "cost") == 0) { out->cost = decode_effect_value(&r, tag); }
        else if (key && strcmp(key, "effect") == 0) { out->effect = decode_effect_value(&r, tag); }
        else if (key && strcmp(key, "keywords") == 0) {
            if (!decode_keywords_value(&r, tag, out->keywords, RB_MAX_ABILITY_KEYWORDS,
                                       &out->n_keywords, &out->has_keywords)) {
                rb_free_ability(out);
                memset(out, 0, sizeof(*out));
                out->use_limit = -1;
                return 0;
            }
        }
        else if (key && strcmp(key, "watch_mask") == 0) {
            if (tag == RB_TAG_I64) { int64_t v; if (rb_vm_rd_int(&r, &v)) out->watch_mask = (uint16_t)v; }
            else rb_vm_skip_value(&r, tag);
        }
        else if (key && strcmp(key, "watch_event") == 0) { rb_vm_skip_value(&r, tag); }
        else if (key && strcmp(key, "watch_from") == 0) { rb_vm_skip_value(&r, tag); }
        else if (key && strcmp(key, "watch_to") == 0) { rb_vm_skip_value(&r, tag); }
        else if (key && strcmp(key, "watch_self_only") == 0) { rb_vm_skip_value(&r, tag); }
        else { rb_vm_skip_value(&r, tag); }
    }
    return 1;
}

/* ── get_ability wrapper (mirrors vm.rs get_ability) ──
   Returns 1 on success, 0 on decode failure. For out-of-range idx or empty
   slice, returns 1 with a default Ability (matching Rust's Ok(Ability::default())).
   Only returns 0 when the bytecode is present but structurally invalid. */
int rb_get_ability(uint32_t idx, Ability *out) {
    if (!out) return 0;
    if (idx >= RBKA_NUM_ABILITIES) {
        memset(out, 0, sizeof(*out));
        out->use_limit = -1;
        return 0;
    }
    return rb_decode_ability(idx, out);
}

void rb_free_ability(Ability *a) {
    extern const void *rb_ledger_site_override;
    extern const void *rb_ledger_owner_override;
    const void *saved_site = rb_ledger_site_override;
    const void *saved_owner = rb_ledger_owner_override;
    rb_ledger_site_override = __builtin_return_address(0);
    rb_ledger_owner_override = a;
    if (!a) { rb_ledger_site_override = saved_site; rb_ledger_owner_override = saved_owner; return; }
    free(a->full_text); free(a->triggerless_text); free(a->triggers);
    rb_effect_free(a->cost); rb_effect_free(a->effect);
    memset(a, 0, sizeof(*a));
    rb_ledger_site_override = saved_site;
    rb_ledger_owner_override = saved_owner;
}


/* ── offset_of (stub) ──
   Computes the byte offset of ability `idx` within the bytecode blob.
   In Rust this sums OFFSET_DELTAS[..idx]; the C engine uses rb_bc_slice
   which does the same via g_offset_deltas. This stub exists for ABI
   parity with the Rust decoder. */
uint32_t offset_of(uint32_t idx) {
    if (idx >= RBKA_NUM_ABILITIES) return 0;
    uint32_t off = 0;
    for (uint32_t i = 0; i < idx; i++)
        off += g_offset_deltas[i];
    return off;
}

/* ── populate_from_json (stub) ──
    JSON-path decode; used only by the deep-compare oracle (feature
    json_path_test). The C engine has no JSON path, so this is a no-op.
    Mirrors AbilityEffect::populate_from_json in vm.rs. */
void populate_from_json(void *effect, const void *json_val) {
    (void)effect;
    (void)json_val;
}

/* ── Enum wire-string helpers (ported from engine/src/ability/enums.rs) ── */

/* ── Zone wire strings (rules 1.09 §4, 領域) ──
   The vocabulary is the game's areas: stage 4.4, member areas 4.5, live card
   zone 4.6, energy zone 4.7, main deck 4.8, energy deck 4.9, success live
   zone 4.10, hand 4.11, waitroom 4.12, exclusion zone 4.13, resolution 4.14.
   A name mapping to RB_CORE_ZONE_UNKNOWN is Rust's ZoneId::Unknown fallback, not
   a rule. */
/* Zone::to_str — convert RbCoreZone to its wire string. */
const char *rb_zone_to_str(int z) {
    return rb_core_zone_to_str((RbCoreZone)z);
}

/* Zone::from_source_str — always-succeed conversion. Unknown → RB_CORE_ZONE_UNKNOWN. */
int rb_zone_from_source_str(const char *s) {
    return rb_core_zone_from_source_str(s);
}

/* Type enums moved to enums.c. */
/* -- Decode-fallback audit (mirrors vm.rs DECODE_FALLBACKS) -- */
#define RB_DECODE_AUDIT_MAX 4096
static uint32_t g_decode_fallback_count = 0;
/* One BIT per ability: the only reader asks "did ability i ever fall back?"
   (rb_decode_fallback_abilities below), so a per-ability counter was 16 384 B
   of .bss for one bit of information each. 512 B instead.
   On 64 KB TIGHT consoles this is diagnostic-only .bss and is omitted. */
#ifndef RB_PROFILE_TIGHT
static uint8_t g_decode_fallback_abilities[(RB_DECODE_AUDIT_MAX + 7) / 8] = {0};
#endif

void rb_note_decode_fallback(int ability, const char *field, const char *value) {
    /* vm.rs:100-111 — the counter bump is only half of the contract. Rust also
       log::warn!'s every site ("[decode_audit] fallback #n (ability Some(i)):
       field = value"), because a silent default-substitution is exactly the
       defect this audit exists to surface; the C previously dropped `field` and
       `value` on the floor with (void) casts, leaving no way to find the gap.
       ability < 0 is Rust's None (bc.idx is Option<usize>). */
    uint32_t n = ++g_decode_fallback_count;
#ifndef RB_PROFILE_TIGHT
    if (ability >= 0 && ability < RB_DECODE_AUDIT_MAX) {
        g_decode_fallback_abilities[ability >> 3] |= (uint8_t)(1u << (ability & 7));
    }
#else
    (void)ability;
#endif
    if (rb_debug_enabled("RB_DECODE_AUDIT"))
        fprintf(stderr, "[decode_audit] fallback #%u (ability %s%d): %s = \"%s\"\n",
                n, ability < 0 ? "None, " : "", ability,
                field ? field : "<null>", value ? value : "");
}

uint32_t rb_decode_fallback_count(void) {
    return g_decode_fallback_count;
}

/* vm.rs:119-125 collects (0..NUM_ABILITIES.min(DECODE_AUDIT_MAX)), so indices at
   or past NUM_ABILITIES are never reported even if a stale counter survived. */
int rb_decode_fallback_abilities(uint32_t *out, int max) {
#ifdef RB_PROFILE_TIGHT
    (void)out; (void)max;
    return 0;
#else
    uint32_t limit = RBKA_NUM_ABILITIES;
    if (limit > RB_DECODE_AUDIT_MAX) limit = RB_DECODE_AUDIT_MAX;
    int n = 0;
    for (uint32_t i = 0; i < limit && n < max; i++) {
        if (g_decode_fallback_abilities[i >> 3] & (1u << (i & 7))) {
            out[n++] = i;
        }
    }
    return n;
#endif
}

/* ══════════════════════════════════════════════════════════════════════════
   Generated-table integrity self-check.

   WHY THIS EXISTS. The ability string pool (`abilities_strings.bin`) is a
   GITIGNORED build artifact, but the offsets that index it
   (RBKA_STRINGS_OFFSETS, in the COMMITTED src/core/generated/gen_data.c) are
   not. The two were allowed to drift, and on 2026-09-30 they did: a peer
   rebuilt the .bin from cards/abilities.json and the committed offsets were
   left 227 slots stale, up to 311 bytes wrong. The interned pool is
   UNSEPARATED, so a small drift does not fail — it splices. `cost_limit`
   decoded as `cost_limitc`, `left_side` as `eft_side`, `invalidate_ability`
   as `stiming_conditioni`, and 156 of 6032 strings carried a U+FFFD.

   Critically, the pool's TOTAL LENGTH was unchanged (726731 bytes before and
   after), so a length check alone would have stayed silent. The check that
   does catch it is the per-string FNV-1a digest emitted alongside the offsets
   by tools/gen_from_rs.py: it is read from the same commit as the offsets, so
   regenerating the .bin without regenerating gen_data.c is now detectable.

   Three layers, cheapest first:
     1. offsets monotonic, and the sentinel equals the generator-recorded table
        length  -> catches a truncated or grown table;
     2. every interned string's FNV-1a matches  -> catches ANY content drift,
        including drift too small to change the length;
     3. semantic plausibility: no U+FFFD, no C0 control, valid UTF-8, and every
        key operand reachable from the bytecode non-empty  -> catches a table
        that is internally consistent but simply not this game's data.

   Layer 3 alone would NOT have caught the 2026-09-30 incident: `cost_limitc`
   and `eft_side` are perfectly well-formed identifiers. Layer 1 alone would
   not either. Layer 2 is the load-bearing one.

   Must be called after rb_load(); tests/test_decode_skew.c is the caller.
   ══════════════════════════════════════════════════════════════════════════ */

#include "gen_data.h"
extern const uint32_t RBKA_STRINGS_OFFSETS[];
extern const uint32_t RBKA_STRINGS_FNV[];
extern const uint32_t RBKA_STRINGS_TABLE_LEN;
extern uint32_t *g_strings_offsets;

/* FNV-1a 32. MUST stay bit-identical to fnv1a() in tools/gen_from_rs.py. */
static uint32_t rb_fnv1a32(const unsigned char *p, size_t n) {
    uint32_t h = 0x811C9DC5u;
    for (size_t i = 0; i < n; i++) {
        h ^= (uint32_t)p[i];
        h *= 0x01000193u;
    }
    return h;
}

/* Same function, resumable. Lets rb_verify_generated_tables() hash the whole
 * table in one pass without allocating a copy: the pool is unseparated, so the
 * bytes are exactly the concatenation of string 0, string 1, ... */
static uint32_t rb_fnv1a32_resume(uint32_t h, const unsigned char *p, size_t n) {
    for (size_t i = 0; i < n; i++) {
        h ^= (uint32_t)p[i];
        h *= 0x01000193u;
    }
    return h;
}

/* Why a decoded string cannot be trusted. 0 = plausible.
 *
 * `allow_empty` matters: the pool legitimately contains empty strings (an
 * absent optional value interns to ""), and several AbilityEffect fields are
 * fixed char[] that stay "" when the wire key was absent. rb_get_string also
 * returns a shared "" literal for an out-of-range index, so "" is only a
 * defect when the caller is asking about a value that must be present. */
static int rb_string_defect(const char *s, size_t *bad_off, int allow_empty) {
    const unsigned char *p = (const unsigned char *)s;
    size_t n = 0;
    if (!s || !*s) return allow_empty ? 0 : 1;
    while (p[n]) {
        unsigned char c = p[n];
        if (c == 0xEF && p[n+1] == 0xBF && p[n+2] == 0xBD) { *bad_off = n; return 2; } /* U+FFFD */
        if (c < 0x20 && c != '\t' && c != '\n' && c != '\r') { *bad_off = n; return 3; }
        if (c == 0x7F) { *bad_off = n; return 3; }
        n++;
    }
    /* strict UTF-8 walk: a truncated tail is what a mid-character offset
       splice produces, and it is the mechanism behind every U+FFFD above */
    size_t i = 0;
    while (i < n) {
        unsigned char c = p[i];
        int extra;
        unsigned int cp;
        if (c < 0x80) { i++; continue; }
        else if ((c & 0xE0) == 0xC0) { extra = 1; cp = c & 0x1F; }
        else if ((c & 0xF0) == 0xE0) { extra = 2; cp = c & 0x0F; }
        else if ((c & 0xF8) == 0xF0) { extra = 3; cp = c & 0x07; }
        else { *bad_off = i; return 4; }        /* BAD_UTF8: stray continuation */
        if (i + (size_t)extra >= n) { *bad_off = i; return 4; }
        for (int k = 1; k <= extra; k++) {
            unsigned char cc = p[i + (size_t)k];
            if ((cc & 0xC0) != 0x80) { *bad_off = i; return 4; }
            cp = (cp << 6) | (cc & 0x3F);
        }
        if ((extra == 1 && cp < 0x80) || (extra == 2 && cp < 0x800) ||
            (extra == 3 && cp < 0x10000) || cp > 0x10FFFF ||
            (cp >= 0xD800 && cp <= 0xDFFF)) { *bad_off = i; return 4; }
        i += (size_t)extra + 1;
    }
    return 0;
}

/* Walk one value, reporting every string reference whose decoded text is
 * defective. `ks->n_bad` counts them; `ks->n_keys` counts the key-position
   ones. Returns 0 if the bytecode itself failed to walk. */
typedef struct { int n_bad, n_keys; } KeyScan;
static int scan_refs(Rdr *r, KeyScan *ks, int depth) {
    uint32_t len, i;
    int64_t v;
    uint8_t b, tag;
    if (depth > 24) return 0;
    if (!rb_vm_rd_u8(r, &tag)) return 0;
    switch (tag) {
    case RB_TAG_NULL: case RB_TAG_FALSE: case RB_TAG_TRUE: return 1;
    case RB_TAG_I64: return rb_vm_rd_int(r, &v);
    case RB_TAG_F64:
        if (r->p + 8 > r->end) return 0;
        r->p += 8; return 1;
    case RB_TAG_STR: {
        uint32_t idx;
        if (!rb_vm_rd_idx(r, &idx)) return 0;
        size_t off = 0;
        if (rb_string_defect(rb_get_string(idx), &off, 1)) ks->n_bad++;
        return 1;
    }
    case RB_TAG_ARRAY:
        if (!rb_vm_rd_len(r, &len)) return 0;
        for (i = 0; i < len; i++) if (!scan_refs(r, ks, depth + 1)) return 0;
        return 1;
    case RB_TAG_OBJECT: case RB_TAG_OBJVAR:
        if (tag == RB_TAG_OBJVAR) { if (!rb_vm_rd_u8(r, &b)) return 0; }
        if (!rb_vm_rd_len(r, &len)) return 0;
        for (i = 0; i < len; i++) {
            uint32_t key;
            size_t off = 0;
            if (!rb_vm_rd_idx(r, &key)) return 0;
            if (rb_string_defect(rb_get_string(key), &off, 0)) { ks->n_bad++; ks->n_keys++; }
            if (!scan_refs(r, ks, depth + 1)) return 0;   /* the value */
        }
        return 1;
    default: return 0;
    }
}

int rb_verify_generated_tables(int *out_bad_strings, int *out_bad_keys,
                               char *msg, unsigned long msg_sz) {
    uint32_t n = RBKA_NUM_STRING_OFFSETS ? (RBKA_NUM_STRING_OFFSETS - 1) : 0;
    int bad_len = 0, bad_order = 0, bad_digest = 0, bad_text = 0, bad_table = 0;
    size_t msz = msg ? (size_t)msg_sz : 0, mn = 0;
    if (msg && msz) msg[0] = 0;
#define VMSG(...) do { if (msg && mn < msz) { \
        int _w = snprintf(msg + mn, msz - mn, __VA_ARGS__); \
        if (_w > 0) mn += (size_t)_w; } } while (0)

    if (RBKA_NUM_STRING_OFFSETS == 0) {
        VMSG("FATAL: RBKA_NUM_STRING_OFFSETS == 0 (gen_data.h is stale)\n");
        if (out_bad_strings) *out_bad_strings = 0;
        if (out_bad_keys) *out_bad_keys = 0;
        return -1;
    }

    /* ── layer 1: offsets must be monotonic and end at the recorded length ── */
    if (g_strings_offsets[0] != 0) bad_order = 1;
    for (uint32_t i = 0; i < n; i++)
        if (g_strings_offsets[i] > g_strings_offsets[i + 1]) bad_order = 1;
    if (g_strings_offsets[n] != RBKA_STRINGS_TABLE_LEN) {
        bad_len = 1;
        VMSG("FATAL: string table length skew: offsets end at %u but the "
             "generator recorded %u.\n"
             "       cards/build/abilities_strings.bin was regenerated without "
             "regenerating src/core/generated/gen_data.c.\n"
             "       FIX: bash tools/regen_all.sh\n",
             g_strings_offsets[n], RBKA_STRINGS_TABLE_LEN);
    }
    if (bad_order)
        VMSG("FATAL: RBKA_STRINGS_OFFSETS is not monotonic / does not start at 0.\n");

    /* ── layer 1b: WHOLE-TABLE digest. One comparison that catches any
       byte-level drift, including drift that preserves every individual
       string length. A mid-pool splice (the mechanism behind every U+FFFD
       this check exists to prevent) rewrites bytes without changing any
       offset, so the length and per-string checks alone can both pass while
       the text is still wrong. Emitted by tools/gen_from_rs.py as
       RBKA_STRINGS_TABLE_FNV; 0 means "not recorded", i.e. a gen_data.c from
       before this check existed, which is not itself a defect. ── */
#ifdef RBKA_STRINGS_TABLE_FNV
    if (RBKA_STRINGS_TABLE_FNV != 0u) {
        uint32_t h = 0x811C9DC5u;
        int truncated = 0;
        for (uint32_t i = 0; i < n; i++) {
            uint32_t a = g_strings_offsets[i], b = g_strings_offsets[i + 1];
            if (b > RBKA_STRINGS_TABLE_LEN || a > b) { truncated = 1; break; }
            const char *s = rb_get_string(i);
            size_t want = (size_t)(b - a);
            if (!s || strlen(s) != want) { truncated = 1; break; }
            h = rb_fnv1a32_resume(h, (const unsigned char *)s, want);
        }
        if (truncated) {
            /* An offset points outside the table; the per-string pass below
             * reports the specifics. Do not double-report here. */
        } else if (h != RBKA_STRINGS_TABLE_FNV) {
            bad_table = 1;
            VMSG("FATAL: whole string table digest mismatch: the generator "
                 "recorded %08x, the table loaded at runtime hashes to %08x.\n"
                 "       The table has been modified in place without "
                 "regenerating gen_data.c, so some number of strings now "
                 "carry bytes the offsets never described.\n"
                 "       FIX: bash tools/regen_all.sh\n",
                 (unsigned)RBKA_STRINGS_TABLE_FNV, (unsigned)h);
        }
    }
#else
    (void)rb_fnv1a32_resume;
#endif

    /* ── layer 2: per-string FNV-1a. The load-bearing check. ──
       Counted for reporting, but the first six offenders are named so the
       failure names a card-relevant string rather than an index. */
    int named = 0;
    for (uint32_t i = 0; i < n; i++) {
        uint32_t a = g_strings_offsets[i], b = g_strings_offsets[i + 1];
        if (b > RBKA_STRINGS_TABLE_LEN || a > b) { bad_digest++; continue; }
        const char *s = rb_get_string(i);
        size_t slen = strlen(s ? s : "");
        if (slen != (size_t)(b - a) ||
            rb_fnv1a32((const unsigned char *)(s ? s : ""), slen) != RBKA_STRINGS_FNV[i]) {
            bad_digest++;
            if (named < 6) {
                named++;
                VMSG("FATAL: string #%u digest mismatch (offsets %u..%u). "
                     "Decodes to \"%s\".\n", i, a, b, s ? s : "");
            }
        }
    }
    if (bad_digest)
        VMSG("       %d of %u interned strings do not match the digest recorded "
             "in gen_data.c (showing %d).\n"
             "       cards/build/abilities_strings.bin and "
             "src/core/generated/gen_data.c are from different generator runs.\n"
             "       FIX: bash tools/regen_all.sh\n", bad_digest, n, named);

    /* ── layer 3: semantic plausibility of every string, and of every string
       reference the bytecode actually makes. ── */
    for (uint32_t i = 0; i < n; i++) {
        size_t off = 0;
        if (rb_string_defect(rb_get_string(i), &off, 1)) {
            bad_text++;
            if (bad_text <= 6) {
                const char *s = rb_get_string(i);
                VMSG("FATAL: string #%u is not decodable text (byte %zu): \"%s\"\n",
                     i, off, s ? s : "");
            }
        }
    }

    int bad_refs = 0, bad_ref_keys = 0, abil_bad = 0;
    for (uint32_t a = 0; a < RBKA_NUM_ABILITIES; a++) {
        uint32_t len;
        const unsigned char *slice = rb_bc_slice(a, &len);
        if (!slice || len == 0) continue;
        Rdr r = { slice, slice + len, (int)a };
        KeyScan ks = { 0, 0 };
        if (!scan_refs(&r, &ks, 0)) continue;
        if (ks.n_bad) { abil_bad++; bad_refs += ks.n_bad; bad_ref_keys += ks.n_keys; }
    }
    if (bad_refs)
        VMSG("       %d defective string reference(s) (%d in key position) across "
             "%d of %u abilities.\n", bad_refs, bad_ref_keys, abil_bad, RBKA_NUM_ABILITIES);
    if (bad_text)
        VMSG("       %d of %u interned strings are not decodable text.\n", bad_text, n);

    if (out_bad_strings) *out_bad_strings = bad_text > bad_digest ? bad_text : bad_digest;
    if (out_bad_keys) *out_bad_keys = bad_ref_keys;

    int rc = (bad_len || bad_order || bad_digest || bad_text || bad_refs ||
              bad_table) ? -1 : 0;
    if (rc == 0)
        VMSG("gen_data self-check OK: %u abilities, %u interned strings, table "
             "%u bytes, offsets and digests consistent.\n",
             RBKA_NUM_ABILITIES, n, RBKA_STRINGS_TABLE_LEN);
#undef VMSG
    return rc;
}