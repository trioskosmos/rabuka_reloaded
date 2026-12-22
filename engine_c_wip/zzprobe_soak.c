/* Temporary soak probe: same N-matches-in-one-process loop as
 * tests/test_multi_match_soak.c, plus a crash handler that prints the faulting
 * address and module base so addr2line/nm can name the site. Not part of the
 * build. */
#include "match_runner.h"
#include "test_game.h"

#include <stdio.h>
#include <string.h>
#include <windows.h>

static int failures;
#define CHECK(condition, message) do { \
    if (!(condition)) { fprintf(stderr, "FAIL: %s\n", message); failures++; } \
    else { printf("ok: %s\n", message); } \
} while (0)

static const char *const k_deck_members[] = {
    "PL!S-PR-025-PR", "PL!S-PR-026-PR", "PL!S-PR-027-PR", "PL!S-bp2-009-P",
    "PL!S-bp2-016-N", "PL!S-bp5-004-AR", "PL!S-bp5-012-N", "PL!S-bp5-018-N",
    "PL!S-bp6-005-P", "PL!S-bp6-012-N", "PL!S-bp6-014-N", "PL!S-bp7-006-P",
    "PL!S-bp7-009-P", "PL!S-bp7-014-N", "PL!S-cl1-001-CL", "PL!S-cl1-009-CL",
    "PL!S-pb1-004-R", "PL!S-pb2-001-PP", "PL!S-pb2-020-N", "PL!S-pb2-022-N",
    "PL!S-pb2-028-N", "PL!S-pb2-029-N", "PL!S-pb2-034-N", "PL!S-pb2-035-N",
    "PL!S-pb2-036-N", "PL!S-sd1-008-SD", "PL!S-sd1-014-SD", "PL!S-sd1-015-SD",
    "PL!S-PR-015-PR", "PL!S-PR-017-PR",
};
static const char *const k_deck_lives[] = {
    "PL!S-PR-022-PR", "PL!S-PR-023-PR", "PL!S-PR-024-PR", "PL!S-bp2-019-L",
    "PL!S-bp2-020-L", "PL!S-bp2-021-L", "PL!S-bp2-022-L", "PL!S-bp2-023-L",
    "PL!S-bp2-024-L", "PL!S-bp2-025-L", "PL!S-bp2-026-L", "PL!S-bp3-019-L",
    "PL!S-bp3-020-L", "PL!S-bp3-021-L", "PL!S-bp3-022-L", "PL!S-bp3-023-L",
    "PL!S-bp3-024-L", "PL!S-bp3-025-L",
};

#define DECK_CAP 64
#define SOAK_MATCHES 20
#define MATCH_STEP_CAP 6000

static int build_pinned_deck(uint32_t *out, int max) {
    int n = 0;
    for (size_t i = 0; i < sizeof(k_deck_members) / sizeof(k_deck_members[0]); i++) {
        if (n >= max) return -1;
        int id = rb_find_card_by_no(k_deck_members[i]);
        if (id < 0) return -1;
        out[n++] = (uint32_t)id;
    }
    for (size_t i = 0; i < sizeof(k_deck_lives) / sizeof(k_deck_lives[0]); i++) {
        if (n >= max) return -1;
        int id = rb_find_card_by_no(k_deck_lives[i]);
        if (id < 0) return -1;
        out[n++] = (uint32_t)id;
    }
    return n;
}

static LONG WINAPI crash_veh(EXCEPTION_POINTERS *ep) {
    static int in_handler;
    if (in_handler) return EXCEPTION_CONTINUE_SEARCH;
    in_handler = 1;
    HMODULE base = GetModuleHandle(NULL);
    CONTEXT *c = ep->ContextRecord;
    fprintf(stderr, "\n[CRASH] code=0x%08lx addr=%p exe_base=%p off=%lld\n",
            (unsigned long)ep->ExceptionRecord->ExceptionCode,
            (void *)ep->ExceptionRecord->ExceptionAddress,
            (void *)base,
            (long long)((char *)ep->ExceptionRecord->ExceptionAddress - (char *)base));
    if (ep->ExceptionRecord->ExceptionCode == EXCEPTION_ACCESS_VIOLATION &&
        ep->ExceptionRecord->NumberParameters >= 2)
        fprintf(stderr, "[CRASH] access=%llu fault_addr=%p\n",
                (unsigned long long)ep->ExceptionRecord->ExceptionInformation[0],
                (void *)ep->ExceptionRecord->ExceptionInformation[1]);
    fprintf(stderr, "[CRASH] rip=%p rsp=%p rbp=%p rax=%p rbx=%p rcx=%p rdx=%p rsi=%p rdi=%p\n",
            (void *)c->Rip, (void *)c->Rsp, (void *)c->Rbp, (void *)c->Rax,
            (void *)c->Rbx, (void *)c->Rcx, (void *)c->Rdx, (void *)c->Rsi,
            (void *)c->Rdi);
    /* rbx held `cont` at the sibling-walk crash: dump the child POINTER VALUES
       only (no dereference), so this can never fault. */
    {
        const AbilityEffect *cont = (const AbilityEffect *)c->Rbx;
        MEMORY_BASIC_INFORMATION mbi;
        if (cont && VirtualQuery(cont, &mbi, sizeof(mbi)) &&
            mbi.State == MEM_COMMIT && (mbi.Protect & 0xff) != PAGE_NOACCESS) {
            fprintf(stderr, "[CRASH] cont=%p n_child=%d condflag=%d\n",
                    (void *)cont, cont->n_child, cont->conditional_flag);
            for (int i = 0; i < cont->n_child && i < RB_MAX_CHILD; i++)
                fprintf(stderr, "[CRASH] child[%d]=%p\n", i, (void *)cont->child[i]);
        }
    }
    fflush(stderr);
    in_handler = 0;
    return EXCEPTION_CONTINUE_SEARCH;
}

int main(void) {
    AddVectoredExceptionHandler(1, crash_veh);
    if (rb_load("src") != 0) { fprintf(stderr, "FAIL: database load\n"); return 1; }
    rb_card_copy_pool_reset();

    uint32_t deck[DECK_CAP];
    int n = build_pinned_deck(deck, DECK_CAP);
    CHECK(n > 0, "pinned deck resolves");
    if (n <= 0) return 1;

    static TestGame tg;
    test_game_new(&tg);
    GameState *g = &tg.state;

    for (int m = 0; m < SOAK_MATCHES; m++) {
        rb_seed(0x5000u + (uint32_t)m);
        rb_card_copy_pool_reset();
        int rc = rb_match_start(g, deck, n, deck, n);
        fprintf(stderr, "[SOAK] match %d start rc=%d\n", m, rc);
        if (rc != 0) { failures++; break; }
        int finished = 0;
        int steps = rb_match_run_ai(g, MATCH_STEP_CAP, &finished);
        fprintf(stderr, "[SOAK] match %d steps=%d finished=%d winner=%d phase=%d turn=%d\n",
                m, steps, finished, g->winner, g->phase, g->turn);
    }
    rb_unload();
    fprintf(stderr, "[SOAK] done failures=%d\n", failures);
    return failures ? 1 : 0;
}
