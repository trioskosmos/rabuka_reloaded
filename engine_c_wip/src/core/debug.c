/* Cached debug/log environment flags.
 *
 * Every debug gate in the engine funnels through rb_debug_enabled() so a hot
 * path pays one cached lookup instead of a getenv() scan per call. The
 * environment is read once per tag; call rb_debug_reset_cache() in a test that
 * changes a tag after the first check. */
#include "rabuka_internal.h"
#include <stdlib.h>
#include <string.h>

#define RB_DEBUG_TAG_MAX 32
#define RB_DEBUG_TAG_LEN 48

typedef struct {
    char name[RB_DEBUG_TAG_LEN];
    int value;
} RbDebugTag;

static RbDebugTag s_debug_tags[RB_DEBUG_TAG_MAX];
static int s_debug_tag_count;
static int s_trace_card_id = -2; /* -2 = uncached, -1 = unset */

int rb_debug_enabled(const char *name)
{
    if (!name || !*name) return 0;
    for (int i = 0; i < s_debug_tag_count; i++) {
        if (strcmp(s_debug_tags[i].name, name) == 0)
            return s_debug_tags[i].value;
    }
    int on = getenv(name) != NULL;
    if (s_debug_tag_count < RB_DEBUG_TAG_MAX &&
        strlen(name) < RB_DEBUG_TAG_LEN) {
        RbDebugTag *tag = &s_debug_tags[s_debug_tag_count++];
        memcpy(tag->name, name, strlen(name) + 1);
        tag->value = on;
    }
    return on;
}

int rb_trace_card_id(void)
{
    if (s_trace_card_id == -2) {
        const char *v = getenv("RB_TRACE_CARD");
        s_trace_card_id = v ? atoi(v) : -1;
    }
    return s_trace_card_id;
}

void rb_debug_reset_cache(void)
{
    s_debug_tag_count = 0;
    s_trace_card_id = -2;
}
