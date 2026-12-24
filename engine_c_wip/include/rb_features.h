/* ============================================================================
 * rb_features.h -- Compile-time feature gates & profiles for the C engine
 *                  (C equivalent of engine/Cargo.toml [features]).
 *
 * Host builds define nothing and get RB_PROFILE_HOST: every RB_FEAT_* defaults
 * to 1, producing the exact byte-identical host engine and test suite.
 *
 * Low-RAM console builds select a profile with one -D flag:
 *   -DRB_PROFILE_TIGHT     : compact state, no probes/UAF ledger/mods trace text
 *   -DRB_PROFILE_HEADLESS  : TIGHT + no debug getenv/rule log/stdio/JA describe
 *   -DRB_PROFILE_EMBEDDED  : HEADLESS + no describe.c text + compact choice desc
 *
 * Individual RB_FEAT_* macros can always be overridden on the command line
 * before this header is included (e.g. -DRB_PROFILE_EMBEDDED -DRB_FEAT_DESC_TEXT=1).
 *
 * Rule: feature gates ONLY remove debug, trace, audit, stdio, and unused
 * language/display-text machinery. Gameplay state (movement, appearance,
 * baton-touch, modifiers, rules, choices) is NEVER gated out.
 *
 * Playable console rule ("reduce RAM, keep the game present"): human-playable
 * embedded builds (such as CD-i) MUST keep RB_FEAT_DESC_TEXT=1 (ability/cost
 * prompt text) and RB_FEAT_RULE_LOG=1 (in-match event log) enabled, using
 * RB_FEAT_DESC_JA=0 on ASCII-only targets to strip Japanese strings (~3 KB
 * total overhead for English descriptions + compact rule log). Reserve
 * RB_FEAT_DESC_TEXT=0 / RB_FEAT_RULE_LOG=0 for pure headless soak/AI builds.
 * ==========================================================================*/
#ifndef RABUKA_FEATURES_H
#define RABUKA_FEATURES_H

/* ── Profile expansion (most restrictive -> least restrictive) ─────────────── */

#ifdef RB_PROFILE_EMBEDDED
#  ifndef RB_PROFILE_HEADLESS
#    define RB_PROFILE_HEADLESS 1
#  endif
#  ifndef RB_FEAT_DESC_TEXT
#    define RB_FEAT_DESC_TEXT 0
#  endif
#  ifndef RB_FEAT_MEM_STATS
#    define RB_FEAT_MEM_STATS 0
#  endif
#  ifndef RB_CHOICE_DESC_MAX
#    define RB_CHOICE_DESC_MAX 128
#  endif
#endif

#ifdef RB_PROFILE_HEADLESS
#  ifndef RB_PROFILE_TIGHT
#    define RB_PROFILE_TIGHT 1
#  endif
#  ifndef RB_FEAT_DEBUG_TRACE
#    define RB_FEAT_DEBUG_TRACE 0
#  endif
#  ifndef RB_FEAT_RULE_LOG
#    define RB_FEAT_RULE_LOG 0
#  endif
#  ifndef RB_FEAT_STDIO
#    define RB_FEAT_STDIO 0
#  endif
#  ifndef RB_FEAT_DESC_JA
#    define RB_FEAT_DESC_JA 0
#  endif
#endif

#ifdef RB_PROFILE_TIGHT
#  ifndef RB_COMPACT_STATE
#    define RB_COMPACT_STATE 1
#  endif
#  ifndef RB_FEAT_PROBES
#    define RB_FEAT_PROBES 0
#  endif
#  ifndef RB_RULES_STATE_POOL
#    define RB_RULES_STATE_POOL 1
#  endif
#  ifndef RB_FEAT_MODS_TRACE_TEXT
#    define RB_FEAT_MODS_TRACE_TEXT 0
#  endif
#  ifndef RB_FEAT_UAF_LEDGER
#    define RB_FEAT_UAF_LEDGER 0
#  endif
#  ifndef RB_SMALL_STACK
#    define RB_SMALL_STACK 1
#  endif
#  ifndef S_ABT_CAP
#    define S_ABT_CAP 8
#  endif
#  ifndef RB_RULES_PROHIB_CAP
#    define RB_RULES_PROHIB_CAP 8
#  endif
#  ifndef RB_RULES_PROHIB_WIDTH
#    define RB_RULES_PROHIB_WIDTH 64
#  endif
/* Single-GameState console caps: measured peaks across the full gate+soak are
   11 heart colors, 14 temp effects, and 3 distinct prohibition strings. */
#  ifndef RB_MAX_HEARTS
#    define RB_MAX_HEARTS 16
#  endif
#  ifndef RB_MAX_TEMP_EFFECTS
#    define RB_MAX_TEMP_EFFECTS 16
#  endif
#  ifndef RB_MAX_PROHIBITIONS
#    define RB_MAX_PROHIBITIONS 8
#  endif
/* Single-GameState / queue / stack-array capacity diet for 64 KB WRAM targets.
   Every value below is >= the measured peak over the full gate+soak corpus
   (documented at each definition in rabuka.h) with headroom retained; the host
   profile keeps the original defaults and stays byte-identical. */
#  ifndef RB_MAX_ZONE
#    define RB_MAX_ZONE 80          /* measured largest bag 55, deck 60 */
#  endif
#  ifndef RB_QUEUE_DEPTH
#    define RB_QUEUE_DEPTH 10       /* measured max 8 live entries */
#  endif
#  ifndef RB_ENTRY_PENDING_CAP
#    define RB_ENTRY_PENDING_CAP 4  /* measured peak 2 owned clones */
#  endif
#  ifndef RB_ENTRY_SEL_CAP
#    define RB_ENTRY_SEL_CAP 4      /* measured n_sel_cards peak 2 */
#  endif
#  ifndef RB_USE_TRACK
#    define RB_USE_TRACK 12         /* measured n_uses peak 9 */
#  endif
#  ifndef RB_MAX_DEFERRED_COSTS
#    define RB_MAX_DEFERRED_COSTS 4 /* measured peak 1 */
#  endif
#  ifndef RB_MODS_TRACE_CAP
#    define RB_MODS_TRACE_CAP 16    /* measured n_trace peak 14 */
#  endif
#  ifndef RB_MAX_REPLACEMENT_EFFECTS
#    define RB_MAX_REPLACEMENT_EFFECTS 4 /* measured peak 0 */
#  endif
#endif

/* ── Host defaults (everything ON) ───────────────────────────────────────── */

#ifndef RB_FEAT_DEBUG_TRACE
#  define RB_FEAT_DEBUG_TRACE 1
#endif
#ifndef RB_FEAT_RULE_LOG
#  define RB_FEAT_RULE_LOG 1
#endif
#ifndef RB_FEAT_STDIO
#  define RB_FEAT_STDIO 1
#endif
#ifndef RB_FEAT_PROBES
#  define RB_FEAT_PROBES 1
#endif
#ifndef RB_FEAT_MODS_TRACE_TEXT
#  define RB_FEAT_MODS_TRACE_TEXT 1
#endif
#ifndef RB_FEAT_UAF_LEDGER
#  define RB_FEAT_UAF_LEDGER 1
#endif
#ifndef RB_FEAT_DESC_JA
#  define RB_FEAT_DESC_JA 1
#endif
#ifndef RB_FEAT_DESC_TEXT
#  define RB_FEAT_DESC_TEXT 1
#endif
#ifndef RB_FEAT_MEM_STATS
#  define RB_FEAT_MEM_STATS 1
#endif

/* ── Map feature switches onto existing engine capacity knobs ────────────── */

#if !RB_FEAT_PROBES
#  ifndef RB_PROBE_DROPPED_CAP
#    define RB_PROBE_DROPPED_CAP 0
#  endif
#  ifndef RB_PROBE_KEYS_CAP
#    define RB_PROBE_KEYS_CAP 0
#  endif
#endif

#if !RB_FEAT_MODS_TRACE_TEXT
#  ifndef RB_MODS_TRACE_TEXT
#    define RB_MODS_TRACE_TEXT 0
#  endif
#endif

#if !RB_FEAT_UAF_LEDGER
#  ifndef RB_FREED_EFFECT_RING
#    define RB_FREED_EFFECT_RING 0
#  endif
#endif

#if !RB_FEAT_RULE_LOG
#  ifndef RB_TINY_STATE
#    define RB_TINY_STATE 1
#  endif
#endif

#ifndef RB_CHOICE_DESC_MAX
#  define RB_CHOICE_DESC_MAX 512
#endif

#ifndef RB_CHOICE_DESC_JA_MAX
#  if RB_FEAT_DESC_JA
#    define RB_CHOICE_DESC_JA_MAX RB_CHOICE_DESC_MAX
#  else
#    define RB_CHOICE_DESC_JA_MAX 1
#  endif
#endif

/* ── Compile-time dead-code folding for debug getenv() and diagnostic stdio ─
 * Include <stdlib.h> / <stdio.h> BEFORE redefining so standard prototypes are
 * parsed cleanly; any engine code after rabuka.h gets constant-folded to 0 at
 * -Os/-O2, stripping format strings, branch bodies, and libc fprintf/getenv. */

#if !RB_FEAT_DEBUG_TRACE
#  include <stdlib.h>
#  ifndef RB_KEEP_REAL_GETENV
#    define getenv(name) ((const char *)0)
#  endif
#  define RB_DBG_GETENV(name) ((const char *)0)
#else
#  define RB_DBG_GETENV(name) getenv(name)
#endif

#if !RB_FEAT_STDIO
#  include <stdio.h>
#  ifndef RB_KEEP_REAL_STDIO
#    define fprintf(stream, ...)  ((void)0, 0)
#    define vfprintf(stream, ...) ((void)0, 0)
#    define printf(...)           ((void)0, 0)
#    define fflush(stream)        ((void)0, 0)
#    ifdef __NEWLIB__
#      define snprintf            sniprintf
#      define vsnprintf           vsniprintf
#    endif
#  endif
#  define RB_DIAGF(...) ((void)0)
#else
#  define RB_DIAGF(...) fprintf(__VA_ARGS__)
#endif

#endif /* RABUKA_FEATURES_H */
