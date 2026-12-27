/* TEMPORARY PROBE (delete after diagnosis): how does the C decoder see
 * PL!N-pb1-034-N's ability tree in the regenerated corpus? */
#include "rabuka_internal.h"
#include "test_game.h"
#include <stdio.h>
#include <string.h>

static void dump_eff(const char *tag, AbilityEffect *e, int depth)
{
    if (!e) { printf("%s(depth=%d) NULL\n", tag, depth); return; }
    printf("%s(depth=%d) action=%s count=%d n_child=%d n_extra=%d heart_colors=[%s] heart_type=[%s] select_action=%p look_action=%p\n",
           tag, depth,
           rb_effect_action_str(e) ? rb_effect_action_str(e) : "(null)",
           e->count, e->n_child, rb_effect_extra_count(e),
           "", "", (void *)e->select_action, (void *)e->look_action);
    for (int i = 0; i < rb_effect_extra_count(e); i++)printf("    extra[%d] %s=%s\n", i, rb_effect_extra_key_at(e, i) ? rb_effect_extra_key_at(e, i) : "?", rb_effect_extra_value_at(e, i) ? rb_effect_extra_value_at(e, i) : "?");
    for (int i = 0; i < e->n_child; i++) {
        printf("  child[%d]:\n", i);
        dump_eff("  child", e->child[i], depth + 1);
    }
    if (e->select_action) dump_eff("  select_action", e->select_action, depth + 1);
    if (e->look_action) dump_eff("  look_action", e->look_action, depth + 1);
}

int main(void)
{
    test_output_utf8_init();
    if (rb_load("src") != 0 && rb_load("../cards/build") != 0) {
        printf("FATAL load\n");
        return 2;
    }
    printf("cards=%u abilities=%u\n", rb_num_cards(), rb_num_abilities());
    int id = rb_find_card_by_no("PL!N-pb1-034-N");
    printf("find PL!N-pb1-034-N -> %d\n", id);
    if (id < 0) return 1;

    Card card;
    memset(&card, 0, sizeof(card));
    if (rb_decode_card_by_index((uint32_t)id, &card)) {
        printf("decoded ability_idx=%u name=%s\n", card.ability_idx, card.name ? card.name : "?");
        rb_free_card(&card);
    } else {
        printf("decode_card failed\n");
    }

    for (int n = 0; n < 8; n++) {
        uint32_t abidx = 0xFFFFFFFFu;
        int rc = rb_card_get_ability_idx((uint32_t)id, n, &abidx);
        printf("slot %d rc=%d abidx=%u\n", n, rc, abidx);
        if (rc != 0 || abidx == 0xFFFFFFFFu) break;
        Ability ab;
        memset(&ab, 0, sizeof(ab));
        if (!rb_decode_ability(abidx, &ab)) { printf("  decode failed\n"); continue; }
        printf("  triggers=[%s] use_limit=%d\n", ab.triggers ? ab.triggers : "(null)", ab.use_limit);
        dump_eff("  effect", ab.effect, 0);
        /* NOTE: leak `ab` deliberately in probe */
    }

    /* Direct index 959 (current abilities.json position of this ability) */
    {
        Ability ab;
        memset(&ab, 0, sizeof(ab));
        if (rb_decode_ability(959, &ab)) {
            printf("\ndirect ability 959 triggers=[%s]\n", ab.triggers ? ab.triggers : "(null)");
            dump_eff("  effect959", ab.effect, 0);
        } else printf("\ndirect 959 decode failed\n");
    }
    printf("RESULT: probe done\n");
    return 0;
}
