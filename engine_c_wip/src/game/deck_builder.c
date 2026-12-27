#include "rabuka_internal.h"
#include "deck_builder.h"
#include <stdlib.h>
#include <string.h>

/* RULES THIS FILE TOUCHES (engine/rules/rules_1_09.txt):
 *
 *   Rule 6.1.1    before the game, each player prepares a main deck and an
 *                 energy deck -- the two lists RbBuiltDeck carries.
 *   Rule 6.1.1.1  the main deck is exactly 48 member cards + 12 live cards
 *                 (60 = RB_MAX_DECK).
 *   Rule 6.1.1.2  at most 4 copies of a card number in the main deck.
 *   Rule 6.1.1.3  the energy deck is exactly 12 energy cards
 *                 (RB_MAX_ENERGY_CARDS).
 *   Rule 2.2.2    a card type is exactly one of live / member / energy;
 *                 rb_card_is_energy is the only split used here.
 *   Rule 2.14.2   card numbers are what deck construction refers to, which
 *                 is what the card-number entry points resolve.
 *
 * Rust counterpart: engine/src/game/deck_builder.rs.
 *
 * SCOPE: this builder enforces CAPACITY (RB_MAX_DECK / RB_MAX_ENERGY_CARDS)
 * and fills the energy deck. It does NOT enforce the exact counts of
 * 6.1.1.1 / 6.1.1.3, nor 6.1.1.2's 4-copy limit; Rust checks those
 * separately in validate_deck_construction (deck_builder.rs:31-105), called
 * from the web server's deck path (web_server.rs:2648-2671).
 */

static int rb_valid_template_id(int card_id)
{
    return card_id >= 0 && rb_card_record((uint32_t)card_id) != NULL;
}

/* Rule 6.1.1.3: the energy deck is exactly 12 energy cards, so an absent
 * energy list still needs a template. Rule 2.2.2.3: the energy type is the
 * one that pays for playing members, i.e. the one that belongs here.
 *
 * The template is chosen from card DATA -- a fixed card number first, then a
 * scan in id order -- never from iteration order. deck_builder.rs:213-229
 * records why the Rust side cares: a HashMap-order pick changed the energy
 * card id of every deck from process to process.
 */
static int rb_default_energy_template(void)
{
    int card_id = rb_find_card_by_no("LL-E-001-SD");
    if (card_id >= 0) return card_id;
    for (uint32_t i = 0; i < rb_num_cards(); i++) {
        if (rb_card_is_energy((int)i)) return (int)i;
    }
    return -1;
}

/* Rule 6.1.1: split the supplied cards into the main deck and the energy
 * deck by card type (Rule 2.2.2). The two are capped at RB_MAX_DECK (60) and
 * RB_MAX_ENERGY_CARDS (12), the sizes 6.1.1.1 and 6.1.1.3 describe; the
 * 4-copy limit of 6.1.1.2 is not checked here (see SCOPE at the top).
 *
 * An absent energy deck is filled to 12 (Rule 6.1.1.3), mirroring
 * deck_builder.rs:205-248 add_default_energy_cards_from_database.
 */
int rb_build_deck_from_card_ids(const int *main_ids, size_t main_count,
                                const int *energy_ids, size_t energy_count,
                                RbBuiltDeck *out)
{
    if (!out) return RB_DECK_BUILD_EINVAL;
    memset(out, 0, sizeof(*out));
    if ((main_count && !main_ids) || (energy_count && !energy_ids))
        return RB_DECK_BUILD_EINVAL;
    if (main_count > SIZE_MAX / sizeof(int) || energy_count > SIZE_MAX / sizeof(int))
        return RB_DECK_BUILD_EOVERFLOW;

    int main_templates[RB_MAX_DECK];
    int energy_templates[RB_MAX_ENERGY_CARDS];
    int main_n = 0;
    int energy_n = 0;
    for (size_t i = 0; i < main_count; i++) {
        int card_id = main_ids[i];
        if (!rb_valid_template_id(card_id)) return RB_DECK_BUILD_EUNKNOWN;
        if (rb_card_is_energy(card_id)) {
            if (energy_n >= RB_MAX_ENERGY_CARDS) return RB_DECK_BUILD_EOVERFLOW;
            energy_templates[energy_n++] = card_id;
        } else {
            if (main_n >= RB_MAX_DECK) return RB_DECK_BUILD_EOVERFLOW;
            main_templates[main_n++] = card_id;
        }
    }
    for (size_t i = 0; i < energy_count; i++) {
        int card_id = energy_ids[i];
        if (!rb_valid_template_id(card_id)) return RB_DECK_BUILD_EUNKNOWN;
        if (!rb_card_is_energy(card_id)) return RB_DECK_BUILD_EFORMAT;
        if (energy_n >= RB_MAX_ENERGY_CARDS) return RB_DECK_BUILD_EOVERFLOW;
        energy_templates[energy_n++] = card_id;
    }

    if (energy_n == 0) {
        int default_energy = rb_default_energy_template();
        if (default_energy < 0) return RB_DECK_BUILD_EFORMAT;
        energy_templates[energy_n++] = default_energy;
    }
    while (energy_n < RB_MAX_ENERGY_CARDS)
        energy_templates[energy_n++] = energy_templates[0];

    for (int i = 0; i < main_n; i++) {
        int copy_id = rb_create_card_copy(main_templates[i]);
        if (copy_id < 0) {
            rb_built_deck_clear(out);
            return RB_DECK_BUILD_ENOMEM;
        }
        out->main_cards[out->main_count++] = copy_id;
    }
    for (int i = 0; i < energy_n; i++) {
        int copy_id = rb_create_card_copy(energy_templates[i]);
        if (copy_id < 0) {
            rb_built_deck_clear(out);
            return RB_DECK_BUILD_ENOMEM;
        }
        out->energy_cards[out->energy_count++] = copy_id;
    }
    return RB_DECK_BUILD_OK;
}

/* Card-number form of the builder: Rule 2.14.2 makes card numbers what deck
 * construction names, so each is resolved to a template id first and the id
 * path above does the rest (Rust: DeckBuilder::build_deck_from_database,
 * deck_builder.rs:110-203).
 */
int rb_build_deck_from_card_numbers(const char *const *main_nos, size_t main_count,
                                    const char *const *energy_nos, size_t energy_count,
                                    RbBuiltDeck *out)
{
    if (!out) return RB_DECK_BUILD_EINVAL;
    memset(out, 0, sizeof(*out));
    if ((main_count && !main_nos) || (energy_count && !energy_nos))
        return RB_DECK_BUILD_EINVAL;
    if (main_count > SIZE_MAX / sizeof(int) || energy_count > SIZE_MAX / sizeof(int))
        return RB_DECK_BUILD_EOVERFLOW;
    int *main_ids = main_count ? (int *)malloc(main_count * sizeof(int)) : NULL;
    int *energy_ids = energy_count ? (int *)malloc(energy_count * sizeof(int)) : NULL;
    if ((main_count && !main_ids) || (energy_count && !energy_ids)) {
        free(main_ids);
        free(energy_ids);
        return RB_DECK_BUILD_ENOMEM;
    }
    for (size_t i = 0; i < main_count; i++) {
        main_ids[i] = rb_card_get_card_id(main_nos[i]);
        if (main_ids[i] < 0) {
            free(main_ids);
            free(energy_ids);
            return RB_DECK_BUILD_EUNKNOWN;
        }
    }
    for (size_t i = 0; i < energy_count; i++) {
        energy_ids[i] = rb_card_get_card_id(energy_nos[i]);
        if (energy_ids[i] < 0) {
            free(main_ids);
            free(energy_ids);
            return RB_DECK_BUILD_EUNKNOWN;
        }
    }
    int result = rb_build_deck_from_card_ids(main_ids, main_count,
                                             energy_ids, energy_count, out);
    free(main_ids);
    free(energy_ids);
    return result;
}

/* A parsed deck list is (card number, quantity) entries -- Rule 2.14.2 --
 * expanded to one template id per copy, then built like any other id list.
 * Quantities are not checked against Rule 6.1.1.2 here (see SCOPE above).
 */
int rb_build_deck_from_list(const RbDeckList *deck, RbBuiltDeck *out)
{
    if (!deck || !out) return RB_DECK_BUILD_EINVAL;
    size_t total = 0;
    for (size_t i = 0; i < deck->count; i++) {
        if (deck->entries[i].quantity == 0) return RB_DECK_BUILD_EFORMAT;
        if (total > SIZE_MAX - deck->entries[i].quantity)
            return RB_DECK_BUILD_EOVERFLOW;
        total += deck->entries[i].quantity;
    }
    if (total == 0) return RB_DECK_BUILD_EFORMAT;
    int *ids = (int *)malloc(total * sizeof(int));
    if (!ids) return RB_DECK_BUILD_ENOMEM;
    size_t n = 0;
    for (size_t i = 0; i < deck->count; i++) {
        int template_id = rb_card_get_card_id(deck->entries[i].card_no);
        if (template_id < 0) {
            free(ids);
            return RB_DECK_BUILD_EUNKNOWN;
        }
        for (uint8_t copy = 0; copy < deck->entries[i].quantity; copy++)
            ids[n++] = template_id;
    }
    int result = rb_build_deck_from_card_ids(ids, n, NULL, 0, out);
    free(ids);
    return result;
}

/* Rules 6.2.1.2 / 6.2.1.3: the main deck is shuffled and the energy deck is
 * placed. The main-deck shuffle happens inside rb_game_init
 * (engine.c:2476-2478); here both energy decks are set and shuffled (Rust's
 * callers shuffle them too -- game_setup.rs:795-798), then Rule 6.2.1.7
 * moves the top 3 energy cards into each energy zone
 * (rb_setup_initial_energy; Rust: phases.rs:2764-2791).
 */
int rb_init_game_from_built_decks(GameState *g, const RbBuiltDeck *deck0,
                                  const RbBuiltDeck *deck1)
{
    if (!g || !deck0 || !deck1) return -1;
    if (deck0->main_count < 0 || deck0->main_count > RB_MAX_DECK ||
        deck1->main_count < 0 || deck1->main_count > RB_MAX_DECK ||
        deck0->energy_count <= 0 || deck0->energy_count > RB_MAX_ENERGY_CARDS ||
        deck1->energy_count <= 0 || deck1->energy_count > RB_MAX_ENERGY_CARDS)
        return -1;
    int result = rb_game_init(g,
                              (const uint32_t *)deck0->main_cards, deck0->main_count,
                              (const uint32_t *)deck1->main_cards, deck1->main_count);
    if (result != 0) return result;
    rb_player_set_energy_deck(g, 0, deck0->energy_cards, deck0->energy_count);
    if (!rb_deterministic_deck_order())
        rb_shuffle(g->p[0].energy_deck.cards, g->p[0].energy_deck.n);
    rb_player_set_energy_deck(g, 1, deck1->energy_cards, deck1->energy_count);
    if (!rb_deterministic_deck_order())
        rb_shuffle(g->p[1].energy_deck.cards, g->p[1].energy_deck.n);
    rb_setup_initial_energy(g);
    return 0;
}

void rb_built_deck_clear(RbBuiltDeck *deck)
{
    if (deck) memset(deck, 0, sizeof(*deck));
}
