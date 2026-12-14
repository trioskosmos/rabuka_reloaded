"""Rule-dump reporting for ability_extraction (P3 extraction from parser.py).

Leaf module: the live registries are passed in explicitly by the caller
(parser.py's _list_rules wrapper). _ACTION_RULES and _CORPUS_FIXES import
at top — parser_rules is a leaf module now, so there is no cycle to dodge.
"""

from parser_finalize import _CORPUS_FIXES
from parser_rules import _ACTION_RULES


def list_rules(cost_handlers, effect_registry, condition_registry) -> None:
    """Dump every registered rule across all four parse layers, plus the
    corpus-repair pass order. Useful for seeing the whole phrase → shape
    mapping and every load-bearing order at once."""

    sep = "=" * 80
    print(sep)
    print("ACTION RULES  (_ACTION_RULES — first match wins, so LIST ORDER is the priority)")
    print(sep)
    for i, entry in enumerate(_ACTION_RULES):
        desc = (
            f"name={entry.name!r} match={entry.match!r} "
            f"match_any={entry.match_any} action={entry.action!r}"
        )
        print(f"  {i:3}  {desc}")
    print(sep)
    print("COST HANDLERS  (_COST_HANDLERS — order = priority)")
    print(sep)
    for i, h in enumerate(cost_handlers):
        print(f"  {i:3}  {getattr(h, '__name__', h)}")
    print(sep)
    print("EFFECT RULES  (_effect_registry — EFFECTIVE dispatch order, first match wins)")
    print(sep)
    for i, (_p, name, _r) in enumerate(effect_registry.sorted_handlers()):
        rule = _r
        detail = (
            f"match={getattr(rule, 'match', None)!r} "
            f"match_any={getattr(rule, 'match_any', None)} "
            f"action={getattr(rule, 'action', None)!r}"
        )
        print(f"  {i:3}  {name:34} {detail}")
    print(sep)
    print("CONDITION RULES  (_condition_registry — EFFECTIVE dispatch order, first match wins)")
    print(sep)
    for i, (_p, name, rule) in enumerate(condition_registry.sorted_handlers()):
        print(
            f"  {i:3}  {name:34} tier={getattr(rule, 'tier', 0)} "
            f"{getattr(getattr(rule, 'handler', None), '__name__', rule)}"
        )
    print(sep)
    print("CORPUS-REPAIR PASSES  (_CORPUS_FIXES in parser_finalize — tuple order IS execution order)")
    print(sep)
    for i, fix in enumerate(_CORPUS_FIXES):
        print(f"  {i:3}  {getattr(fix, '__name__', fix)}")
    print(sep)
    print("NORMALIZATION / FINALIZATION STEP TABLES (order = execution order, read in place):")
    print("  _normalize_parsed_effect's _steps      parser.py")
    print("  _FinalizationPipeline.run's _steps     parser.py")
