#!/usr/bin/env python3
"""Semantic trace-parity analysis (Trace-v2).

Turns a `summary.json` produced by `run_rust_trace_parity.py` into an
actionable report that maps divergences to C handlers and ability patterns:

1. **Keyed semantic diffs** instead of positional line-index diffs.
   `trace_replay.c` qsorts canonical lines and compares them by index; a single
   missing/extra line shifts every subsequent line and produces a cascade of
   bogus `expected: A / got: B` pairs. Here we diff by semantic key
   (`Z:<seat>:<zone>`, `M:<kind>:<id>[:variant]`, `PD`, `PH`, ...) using the
   multiset of printed lines, so shift pairs cancel out and only true key/value
   deltas remain. Zone deltas are classified by card-count transfers
   (`skipped_mill`, `missing_draw`, `missing_discard`, `zone_order_diff`, ...)
   instead of printing repeated card lists.

2. **Ability-AST feature fail rates** computed by joining BOTH passing and
   diverged traces against `cards/abilities.json` (plus `cards/cards.json` for
   card text). Features (`action`, `condition`, `cost`, `dynamic_count`,
   `per_unit_source`, extra keys) are ranked by fail rate with lift over the
   corpus baseline.

3. **Grouping by triggering op + semantic diff class**, not by line counts.

4. **Card + ability-index cluster ranking** for diverged traces, with card
   text and parsed ability JSON for each cluster.

Works with or without the `# ABIL card=... id=... ab=... action=...` breadcrumb
emitted by `engine/tests/helpers/trace.rs::emit_action`; without it, attribution
falls back to explicit `A fire_idx` / `A activate_idx` ops, `@<rust_id>` tokens
in the trace, and the test name.

Usage:
    py -3 engine_c_wip/tools/trace_parity_analysis.py \
        --summary C:/.../v73i4/summary.json --out C:/.../v73i4

Also imported by `run_rust_trace_parity.py` to generate `semantic_report.md`
and `semantic_analysis.json` on every full run.
"""
from __future__ import annotations

import argparse
import collections
import json
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ABILITIES_JSON = REPO / "cards" / "abilities.json"
CARDS_JSON = REPO / "cards" / "cards.json"

CARD_TOKEN_RE = re.compile(r"(PL![^\s,@]+)@(\d+)")
ABIL_CRUMB_RE = re.compile(r"^#\s*ABIL\s+card=(\S+)\s+id=(\S+)\s+ab=(\S+)\s+action=(.*)$")
RESOLVE_CRUMB_RE = re.compile(r"^#\s*RESOLVE\s+card=(\S+)\s+id=(\S+)\s+ab=(\S+)")
AFTER_OP_RE = re.compile(r"after\s+(A\s+[^\n:]+|R\s+[A-Za-z0-9_]+|\(initial\))")
AFTER_OP_RE_TAIL = re.compile(r"\s+after\s+(A\s+[A-Za-z0-9_]+|R\s+[A-Za-z0-9_]+|\(initial\))")
DIRECT_CARD_RE = re.compile(r"after\s+A\s+(?:fire_idx|activate_idx)\s+(PL![^\s@]+)@(-?\d+)\s+(\d+)")
CARD_IN_TEST_RE = re.compile(r"(PL![A-Za-z0-9!＋+\-\._]+)")

# Priority order for choosing the primary semantic diff class of a block.
# Root-cause prompt / phase / transfer failures outrank downstream modifiers.
CLASS_PRIORITY = [
    "ar_mismatch", "check_fail", "sync_roundtrip_fail",
    "prompt_mismatch", "prompt_options_mismatch", "phase_mismatch",
    "zone_transfer", "zone_order_diff", "zone_card_swap",
    "energy_mismatch", "stage_mismatch", "under_cards_mismatch",
    "mod_blade_mismatch", "mod_score_mismatch", "mod_cost_mismatch",
    "mod_heart_mismatch", "mod_need_mismatch", "mod_btype_mismatch",
    "orientation_mismatch", "reveal_mismatch", "other_delta",
]

ZONE_TRANSFER_LABELS = {
    ("deck", "waitroom"): "skipped_mill",
    ("deck", "hand"): "missing_draw",
    ("deck", "live"): "missing_live_place",
    ("deck", "energy_deck"): "missing_energy_charge",
    ("waitroom", "hand"): "missing_retrieve",
    ("waitroom", "deck"): "missing_deck_return",
    ("hand", "waitroom"): "missing_discard",
    ("hand", "deck"): "missing_deck_return",
    ("hand", "live"): "missing_live_place",
    ("live", "waitroom"): "missing_live_discard",
    ("energy", "hand"): "missing_energy_pay",
    ("energy_deck", "energy"): "missing_energy_supply",
}

# Heuristic pointers from semantic class / op / AST feature to the C files
# that own the suspected missing or wrong arm (paths relative to engine_c_wip/).
# These are triage pointers, not proof of the exact defective function.
HANDLER_RULES = [
    (lambda cls, op, feats: cls in ("prompt_mismatch", "prompt_options_mismatch")
     or op in ("A select", "A resume"),
     ["src/ability/choice.c", "src/ability/ability_queue.c"]),
    (lambda cls, op, feats: cls.startswith("zone_transfer") or cls == "zone_order_diff",
     ["src/ability/effects/move.c", "src/ability/effects/draw.c", "src/core/zones.c"]),
    (lambda cls, op, feats: cls == "reveal_mismatch",
     ["src/ability/effects/look.c", "src/ability/util.c"]),
    (lambda cls, op, feats: cls.startswith("mod_") or op.startswith("R "),
     ["src/core/modifiers.c"]),
    (lambda cls, op, feats: cls == "energy_mismatch",
     ["src/ability/cost.c", "src/ability/effects/ability_effects.c"]),
    (lambda cls, op, feats: cls in ("stage_mismatch", "phase_mismatch", "orientation_mismatch"),
     ["src/ability/effects/state.c", "src/turn/phase.c"]),
    (lambda cls, op, feats: cls in ("ar_mismatch", "check_fail"),
     ["src/ability/choice.c", "src/core/game_state_abilities.c"]),
    (lambda cls, op, feats: any(f.startswith("dynamic_count=") or f.startswith("per_unit")
                                or f.startswith("per_unit_source=") for f in feats),
     ["src/ability/dynamic_count.c", "src/ability/util.c"]),
    (lambda cls, op, feats: any(f.startswith("condition=") or f.startswith("condition:")
                                for f in feats),
     ["src/ability/condition.c"]),
    (lambda cls, op, feats: any(f.startswith("action=sequential") for f in feats),
     ["src/ability/compound.c"]),
]


def suggest_handlers(op: str, cls: str, feats: set[str]) -> list[str]:
    out: list[str] = []
    for pred, files in HANDLER_RULES:
        if pred(cls, op, feats):
            for f in files:
                if f not in out:
                    out.append(f)
    return out[:4]


KNOWN_AST_KEYS = {
    "text", "action", "actions", "count", "card_type", "target", "source",
    "destination", "full_text", "triggerless_text", "card_count", "cards",
    "triggers", "use_limit", "is_null", "cost", "effect", "type", "operator",
    "optional", "duration", "heart_colors", "resource", "self_target",
    "operation", "state_change", "value", "trigger_event", "cost_limit_operator",
    "cost_limit", "all", "exclude_self", "conditional", "position",
    "energy_count", "per_unit", "per_unit_count", "per_unit_type",
    "select_action", "look_action", "discard_remaining", "activation_position",
    "group_names", "location", "condition", "conditions", "dynamic_count",
    "per_unit_source", "followup_action", "reference", "mode", "target_player",
    "seat", "limit", "repeat", "cost_action", "energy", "color", "colors",
}


def semantic_key(line: str) -> tuple[str, str]:
    """Return (tag, key) for a canonical state line."""
    s = line.strip()
    parts = s.split(" ", 3)
    tag = parts[0]
    if tag == "Z" and len(parts) >= 3:
        return ("Z", f"Z:{parts[1]}:{parts[2]}")
    if tag == "E" and len(parts) >= 2:
        return ("E", f"E:{parts[1]}")
    if tag == "ST" and len(parts) >= 2:
        return ("ST", f"ST:{parts[1]}")
    if tag == "U" and len(parts) >= 3:
        return ("U", f"U:{parts[1]}:{parts[2]}")
    if tag == "O" and len(parts) >= 2:
        return ("O", f"O:{parts[1]}")
    if tag == "M" and len(parts) >= 3:
        kind, cid = parts[1], parts[2]
        if kind in ("heart", "need") and len(parts) >= 4:
            return ("M", f"M:{kind}:{cid}:{parts[3]}")
        return ("M", f"M:{kind}:{cid}")
    if tag in ("PD", "PF", "PH", "FA", "REV", "CL", "DA", "AH", "AP", "PC", "TM"):
        return (tag, tag)
    return (tag or "?", s[:40])


def zone_cards(line: str) -> list[str]:
    """Card tokens of a `Z <seat> <zone> ...` canonical line, base card_no only."""
    parts = line.strip().split(" ", 3)
    if len(parts) < 4:
        return []
    body = parts[3].strip()
    if body in ("", "-"):
        return []
    return [c.split("@")[0] for c in body.split(",")]


def op_kind(op_full: str) -> str:
    """Coarse op label for grouping (`A select 0` -> `A select`)."""
    p = op_full.split()
    return " ".join(p[:2]) if len(p) >= 2 and p[0] == "A" else op_full


def parse_diff_blocks(diffs: list[str]) -> list[dict]:
    """Split flat DIFF lines into structured blocks with exp/got line sets."""
    blocks: list[dict] = []
    cur: dict | None = None
    for raw in diffs:
        s = raw.strip()
        if s.startswith("state MISMATCH") or s.startswith("SYNC round-trip FAIL"):
            m = AFTER_OP_RE.search(s)
            full = m.group(1).strip() if m else "(unknown)"
            cur = {
                "kind": "sync_roundtrip_fail" if s.startswith("SYNC") else "state_mismatch",
                "op": op_kind(full), "op_full": full,
                "header": s,
                "pairs": [], "exp_only": [], "got_only": [],
            }
            blocks.append(cur)
        elif s.startswith("AR mismatch"):
            m = AFTER_OP_RE.search(s)
            full = m.group(1).strip() if m else "(unknown)"
            blocks.append({
                "kind": "ar_mismatch", "op": op_kind(full), "op_full": full,
                "header": s, "pairs": [], "exp_only": [], "got_only": [],
            })
            cur = None
        elif s.startswith("CHECK "):
            blocks.append({
                "kind": "check_fail", "op": "(check)", "header": s,
                "pairs": [], "exp_only": [], "got_only": [],
            })
            cur = None
        elif cur is None:
            continue
        elif s.startswith("expected only:"):
            cur["exp_only"].append(s.split(":", 1)[1].strip())
        elif s.startswith("got only:"):
            cur["got_only"].append(s.split(":", 1)[1].strip())
        elif s.startswith("expected:"):
            cur["pairs"].append(["expected:", s.split(":", 1)[1].strip(), None])
        elif s.startswith("got:"):
            val = s.split(":", 1)[1].strip()
            if cur["pairs"] and cur["pairs"][-1][2] is None:
                cur["pairs"][-1][2] = val
            else:
                cur["got_only"].append(val)
    return blocks


def classify_block(blk: dict) -> dict:
    """Keyed semantic diff for one mismatch block."""
    exp_lines = [p[1] for p in blk["pairs"]] + blk["exp_only"]
    got_lines = [p[2] for p in blk["pairs"] if p[2] is not None] + blk["got_only"]
    exp_set = collections.Counter(exp_lines)
    got_set = collections.Counter(got_lines)

    # Positional-shift pairs: C's sorted-line comparison prints adjacent
    # (exp[i], got[i]) lines; when one side has an extra line, every later
    # pair is shifted, so the two printed lines belong to different keys.
    shift_pairs = 0
    for _, e, g in blk["pairs"]:
        if g is None:
            continue
        if e == g:
            continue
        if exp_set[g] > 0 and got_set[e] == 0 or got_set[e] > 0 and exp_set[g] == 0:
            shift_pairs += 1

    exp_only = list((exp_set - got_set).elements())
    got_only = list((got_set - exp_set).elements())

    by_key: dict[str, dict] = {}
    for line in exp_only:
        tag, key = semantic_key(line)
        d = by_key.setdefault(key, {"tag": tag, "key": key, "exp": [], "got": []})
        d["exp"].append(line)
    for line in got_only:
        tag, key = semantic_key(line)
        d = by_key.setdefault(key, {"tag": tag, "key": key, "exp": [], "got": []})
        d["got"].append(line)

    classes: list[str] = []
    details: list[str] = []
    zone_deltas: list[dict] = []
    zone_exp: dict[str, list[str]] = {}
    zone_got: dict[str, list[str]] = {}
    for key, d in sorted(by_key.items()):
        tag = d["tag"]
        if tag == "Z":
            # Key is Z:<seat>:<zone>; each side should have <=1 line per key.
            ec = zone_cards(d["exp"][0]) if d["exp"] else []
            gc = zone_cards(d["got"][0]) if d["got"] else []
            zone_exp[key] = ec
            zone_got[key] = gc
            continue
        if tag == "PD":
            classes.append("prompt_mismatch")
            e = d["exp"][0][3:] if d["exp"] else "(none)"
            g = d["got"][0][3:] if d["got"] else "(none)"
            details.append(f"PD {e} -> {g}")
        elif tag == "PF":
            classes.append("prompt_options_mismatch")
            details.append(f"PF {d['exp'][0][3:] if d['exp'] else '-'} -> {d['got'][0][3:] if d['got'] else '-'}")
        elif tag == "PH":
            classes.append("phase_mismatch")
            details.append(f"PH {d['exp'][0][3:] if d['exp'] else '-'} -> {d['got'][0][3:] if d['got'] else '-'}")
        elif tag == "M":
            kind = key.split(":")[1]
            classes.append(f"mod_{kind}_mismatch")
            e = d["exp"][0] if d["exp"] else "(absent)"
            g = d["got"][0] if d["got"] else "(absent)"
            details.append(f"{e} -> {g}")
        elif tag == "E":
            classes.append("energy_mismatch")
            details.append(f"{d['exp'][0] if d['exp'] else '-'} -> {d['got'][0] if d['got'] else '-'}")
        elif tag == "ST":
            classes.append("stage_mismatch")
            details.append(f"{key}")
        elif tag == "U":
            classes.append("under_cards_mismatch")
            details.append(f"{key}")
        elif tag == "O":
            classes.append("orientation_mismatch")
            details.append(f"{key}")
        elif tag == "REV":
            classes.append("reveal_mismatch")
            details.append("REV")
        else:
            classes.append("other_delta")
            details.append(key)

    # Classify zone deltas by card-count transfers rather than listing cards.
    all_zone_keys = sorted(set(zone_exp) | set(zone_got))
    order_only = True
    for key in all_zone_keys:
        ec, gc = zone_exp.get(key, []), zone_got.get(key, [])
        if collections.Counter(ec) != collections.Counter(gc) or len(ec) != len(gc):
            order_only = False
        if ec != gc:
            zone_deltas.append({
                "key": key, "rust_count": len(ec), "c_count": len(gc),
                "rust_minus_c": len(ec) - len(gc),
                "order_only": collections.Counter(ec) == collections.Counter(gc),
                "sample_lost": list((collections.Counter(ec) - collections.Counter(gc)).elements())[:3],
                "sample_gained": list((collections.Counter(gc) - collections.Counter(ec)).elements())[:3],
            })
    if zone_deltas:
        if order_only and all(z["order_only"] for z in zone_deltas):
            classes.append("zone_order_diff")
            details.append("zone order diff (" + ",".join(z["key"] for z in zone_deltas[:3]) + ")")
        else:
            sources: list[str] = []
            sinks: list[str] = []
            for z in zone_deltas:
                _, seat, zone = z["key"].split(":")
                zname = f"p{seat}:{zone}"
                if z["rust_minus_c"] > 0:
                    sources.append(zname)
                elif z["rust_minus_c"] < 0:
                    sinks.append(zname)
            src_s = ",".join(dict.fromkeys(sources)) or "?"
            dst_s = ",".join(dict.fromkeys(sinks)) or "?"
            src_zones = {s.split(":")[-1] for s in sources}
            dst_zones = {s.split(":")[-1] for s in sinks}
            if src_zones and dst_zones and src_zones == dst_zones and sources != sinks:
                label = "wrong_seat_routing"
            elif len(src_zones) == 1 and len(dst_zones) == 1:
                label = ZONE_TRANSFER_LABELS.get((next(iter(src_zones)), next(iter(dst_zones))))
                if label is None:
                    label = f"{next(iter(src_zones))}->{next(iter(dst_zones))}"
            elif not sources or not sinks:
                label = "zone_presence_only"
            else:
                label = "multi_zone_transfer"
            cls = "zone_transfer:" + label
            classes.append(cls)
            n = sum(abs(z["rust_minus_c"]) for z in zone_deltas)
            details.append(f"{src_s}->{dst_s} ({n} card delta)")
            for z in zone_deltas[:4]:
                if z["order_only"]:
                    details.append(f"  {z['key']}: order only ({z['rust_count']} cards)")
                else:
                    lost = ",".join(z["sample_lost"]) or "-"
                    gained = ",".join(z["sample_gained"]) or "-"
                    details.append(
                        f"  {z['key']}: rust={z['rust_count']} c={z['c_count']} "
                        f"lost=[{lost}] gained=[{gained}]"
                    )

    if blk["kind"] == "ar_mismatch":
        classes = ["ar_mismatch"]
        details = [blk["header"]]
    elif blk["kind"] == "check_fail":
        classes = ["check_fail"]
        details = [blk["header"]]
    elif blk["kind"] == "sync_roundtrip_fail":
        classes = ["sync_roundtrip_fail"] + classes
    if not classes:
        classes = ["other_delta"]
        details = [blk["header"]]
    return {
        "kind": blk["kind"], "op": blk["op"], "op_full": blk.get("op_full", blk["op"]),
        "header": blk["header"],
        "classes": sorted(set(classes)), "primary_class": choose_primary(classes),
        "details": details, "zone_deltas": zone_deltas,
        "pairs": len(blk["pairs"]), "shift_pairs": shift_pairs,
        "exp_only": exp_only, "got_only": got_only,
    }


def choose_primary(classes: list[str]) -> str:
    """Pick the highest-priority semantic class for grouping."""
    cs = set(classes)
    for c in CLASS_PRIORITY:
        if c in cs:
            return c
    for c in sorted(cs):
        if c.startswith("zone_transfer"):
            return c
    return sorted(cs)[0]


# ---------------------------------------------------------------------------
# Ability corpus + AST feature extraction
# ---------------------------------------------------------------------------

class AbilityCorpus:
    def __init__(self, abilities_path: Path = ABILITIES_JSON, cards_path: Path = CARDS_JSON):
        self.abilities_path = abilities_path
        self.cards_path = cards_path
        self.card_abilities: dict[str, dict[int, dict]] = collections.defaultdict(dict)
        self.card_text: dict[str, str] = {}
        self.card_name: dict[str, str] = {}
        self.card_entries: dict[str, dict] = {}
        if abilities_path.exists():
            data = json.loads(abilities_path.read_text(encoding="utf-8"))
            for u in data.get("unique_abilities", []):
                for ref in u.get("cards", []):
                    m = re.match(r"^(PL![^\s|]+)\s*\|\s*(.*?)\s*\(ab#(\d+)\)\s*$", ref)
                    if not m:
                        continue
                    card_no, name, ab_idx = m.group(1), m.group(2), int(m.group(3))
                    self.card_abilities[card_no][ab_idx] = u
                    self.card_name[card_no] = name
                    self.card_entries[card_no] = u
        if cards_path.exists():
            cards = json.loads(cards_path.read_text(encoding="utf-8"))
            for card_no, c in cards.items():
                if isinstance(c, dict):
                    if c.get("ability"):
                        self.card_text[card_no] = c["ability"]
                    if c.get("name"):
                        self.card_name[card_no] = c["name"]
        # feature -> set of (card_no, ab_idx)
        self.feature_abilities: dict[str, set[tuple[str, int]]] = collections.defaultdict(set)
        for card_no, by_idx in self.card_abilities.items():
            for ab_idx, u in by_idx.items():
                for feat in extract_ast_features(u):
                    self.feature_abilities[feat].add((card_no, ab_idx))
        self.features_by_ability: dict[tuple[str, int], list[str]] = {
            (card_no, ab_idx): extract_ast_features(u)
            for card_no, by_idx in self.card_abilities.items()
            for ab_idx, u in by_idx.items()
        }

    def text_for(self, card_no: str, ab_idx: int | None = None) -> str:
        u = self.card_abilities.get(card_no, {}).get(ab_idx) if ab_idx is not None else None
        if u:
            return u.get("full_text") or u.get("triggerless_text") or ""
        return self.card_text.get(card_no, "")

    def ast_for(self, card_no: str, ab_idx: int | None = None) -> dict | None:
        if ab_idx is None:
            return self.card_entries.get(card_no)
        return self.card_abilities.get(card_no, {}).get(ab_idx)


def extract_ast_features(u: dict) -> list[str]:
    """Rankable AST feature tags for one parsed ability."""
    feats: set[str] = set()
    cost = u.get("cost")
    if isinstance(cost, dict):
        feats.add("cost:present")
        if cost.get("optional"):
            feats.add("cost:optional")
        if cost.get("action"):
            feats.add(f"cost:action={cost['action']}")
        if cost.get("source") or cost.get("destination"):
            feats.add(f"cost:path={cost.get('source')}->{cost.get('destination')}")
        if "count" in cost:
            feats.add("cost:count")
    effect = u.get("effect")
    if isinstance(effect, dict) and effect.get("action"):
        feats.add(f"effect:action={effect['action']}")

    def walk(o, path: str):
        if isinstance(o, dict):
            for k, v in o.items():
                p = f"{path}.{k}" if path else k
                if k == "action" and isinstance(v, str):
                    feats.add(f"action={v}")
                elif k == "condition" and isinstance(v, dict):
                    ct = v.get("type") or v.get("operator") or "dict"
                    feats.add(f"condition={ct}")
                elif k == "conditions" and isinstance(v, list):
                    feats.add("condition:compound")
                elif k == "dynamic_count":
                    if isinstance(v, dict):
                        feats.add(f"dynamic_count={v.get('type')}:{v.get('reference')}")
                    else:
                        feats.add(f"dynamic_count={v}")
                elif k == "per_unit_source":
                    feats.add(f"per_unit_source={v}")
                elif k == "per_unit" and v:
                    feats.add("per_unit")
                elif k == "per_unit_count":
                    feats.add("per_unit_count")
                elif k in KNOWN_AST_KEYS:
                    pass
                else:
                    feats.add(f"extra_key={k}")
                walk(v, p)
        elif isinstance(o, list):
            for v in o:
                walk(v, path + "[]")

    walk({"cost": cost, "effect": effect}, "")
    return sorted(feats)


# ---------------------------------------------------------------------------
# Trace attribution (card_no, ability index)
# ---------------------------------------------------------------------------

def read_trace(path: Path) -> tuple[list[str], dict[int, str], dict[str, tuple[str, int | None, str]]]:
    """Return (lines, id->card_no, op_index->(card_no, ab_idx, action))."""
    try:
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return [], {}, {}
    id_to_card: dict[int, str] = {}
    for m in CARD_TOKEN_RE.finditer("\n".join(lines)):
        id_to_card[int(m.group(2))] = m.group(1)
    crumbs: dict[str, tuple[str, int | None, str]] = {}
    for line in lines:
        m = ABIL_CRUMB_RE.match(line.strip())
        if m:
            card_no, cid, ab_s, action = m.groups()
            ab = int(ab_s) if ab_s.isdigit() else None
            if card_no == "-" and cid.isdigit():
                card_no = id_to_card.get(int(cid), "-")
            crumbs[action.strip()] = (card_no, ab, action.strip())
    return lines, id_to_card, crumbs


def attribute_op(op: str, diffs: list[str], lines: list[str], id_to_card: dict[int, str],
                 crumbs: dict[str, tuple[str, int | None, str]], test_name: str,
                 op_full: str | None = None):
    """Resolve (card_no, ab_idx, attribution_source) for the failing op."""
    blob = "\n".join(diffs)
    m = DIRECT_CARD_RE.search(blob)
    if m:
        return m.group(1), int(m.group(3)), "fire_idx"

    # Exact breadcrumb emitted right before the failing op (full action string).
    if op_full and op_full in crumbs:
        card_no, ab, _ = crumbs[op_full]
        if card_no != "-":
            return card_no, ab, "breadcrumb"
    if op in crumbs:
        card_no, ab, _ = crumbs[op]
        if card_no != "-":
            return card_no, ab, "breadcrumb"

    # Grep the op line itself for `A fire_idx/activate_idx PL!...@<id> <ab>`.
    for ln in lines:
        if op_full and ln.strip() == op_full or ln.startswith(op + " "):
            mm = re.match(r"A\s+(?:fire_idx|activate_idx)\s+(PL![^\s@]+)@(-?\d+)\s+(\d+)", ln)
            if mm:
                return mm.group(1), int(mm.group(3)), "op"
            mm = re.match(r"A\s+(?:activate|play|play_nb|play_double)\s+(\d+)", ln)
            if mm:
                cid = int(mm.group(1))
                if cid in id_to_card:
                    return id_to_card[cid], None, "id_token"
            break

    # Most recent breadcrumb with an identified card preceding the first diff.
    # `A select`/`A pass`/`A play` breadcrumbs are often emitted with `card=-`
    # (the action belongs to a queued trigger, not the immediate card); fall
    # back to the most recent `# RESOLVE card=... ab=...` emitted before the
    # failing op so those traces still join to their owning ability.
    op_pos = next((i for i, ln in enumerate(lines) if ln.startswith(op + " ")), -1)
    if op_pos >= 0:
        for ln in reversed(lines[:op_pos]):
            if ln.startswith("# ABIL "):
                mm = ABIL_CRUMB_RE.match(ln.strip())
                if mm and mm.group(1) != "-":
                    ab_s = mm.group(3)
                    return mm.group(1), int(ab_s) if ab_s.isdigit() else None, "last_breadcrumb"
            if ln.startswith("A fire_idx ") or ln.startswith("A activate_idx "):
                p = ln.split()
                if len(p) >= 4:
                    return p[2].split("@")[0], int(p[3]) if p[3].isdigit() else None, "earlier_fire_idx"
            if ln.startswith("# RESOLVE "):
                mm = RESOLVE_CRUMB_RE.match(ln.strip())
                if mm and mm.group(1) != "-":
                    ab_s = mm.group(3)
                    return mm.group(1), int(ab_s) if ab_s.isdigit() else None, "resolve_before_op"

    # Recalc/fixture failures may have no action-op line at all: use the last
    # resolved ability in the trace (the one whose effect the block mirrors).
    for ln in reversed(lines):
        if ln.startswith("# RESOLVE "):
            mm = RESOLVE_CRUMB_RE.match(ln.strip())
            if mm and mm.group(1) != "-":
                ab_s = mm.group(3)
                return mm.group(1), int(ab_s) if ab_s.isdigit() else None, "last_resolve"

    # Test-name hint (e.g. `kokoro_...`, `q359_kanan_...`) as last resort.
    m = CARD_IN_TEST_RE.search(test_name)
    if m:
        return m.group(1), None, "test_name"
    return None, None, "unattributed"


# ---------------------------------------------------------------------------
# Main analysis
# ---------------------------------------------------------------------------

def analyze(summary: dict, trace_reader=read_trace, corpus: AbilityCorpus | None = None) -> dict:
    corpus = corpus or AbilityCorpus()
    rows = summary.get("rows", [])
    by_status = collections.Counter(r["status"] for r in rows)
    diverged = [r for r in rows if r["status"] == "DIVERGED"]

    # Cache trace contents (many analyses need them once per row).
    trace_cache: dict[str, tuple[list[str], dict[int, str], dict[str, tuple[str, int | None, str]]]] = {}

    def get_trace(r):
        p = r.get("file", "")
        if p not in trace_cache:
            trace_cache[p] = trace_reader(Path(p)) if p else ([], {}, {})
        return trace_cache[p]

    op_counts = collections.Counter()
    op_class_counts = collections.Counter()
    class_counts = collections.Counter()
    class_details: dict[str, list[str]] = collections.defaultdict(list)
    handler_counts: dict[str, int] = collections.Counter()
    problem_rows: list[dict] = []
    total_pairs = total_shift_pairs = 0
    first_positional_noise = 0

    # Ability join across ALL traces (PASS + DIVERGED + PARTIAL + SETUP_ONLY).
    card_stats: dict[tuple[str | None, int | None], dict] = collections.defaultdict(
        lambda: {"pass": 0, "diverged": 0, "partial": 0, "setup_only": 0, "other": 0, "sources": collections.Counter()}
    )
    feature_hits: dict[str, list[int]] = collections.defaultdict(lambda: [0, 0, 0, 0, 0])
    cluster_examples: dict[tuple[str | None, int | None], list[str]] = collections.defaultdict(list)
    cluster_ops: dict[tuple[str | None, int | None], collections.Counter] = collections.defaultdict(collections.Counter)
    cluster_classes: dict[tuple[str | None, int | None], collections.Counter] = collections.defaultdict(collections.Counter)
    cluster_features: dict[tuple[str | None, int | None], set[str]] = collections.defaultdict(set)

    # Unverified-category diagnostics (PARTIAL / SETUP_ONLY).
    partial_pd = collections.Counter()
    partial_ops = collections.Counter()
    setup_test_prefixes = collections.Counter()
    partial_prompt_import = collections.Counter()
    partial_op_counts = collections.Counter()
    setup_recalc_tests = 0

    for r in rows:
        st = r["status"]
        lines, id_to_card, crumbs = get_trace(r)
        test_name = r.get("test", "")
        diffs = r.get("diffs", [])
        blocks = [classify_block(b) for b in parse_diff_blocks(diffs)]
        first = blocks[0] if blocks else None

        # ALL abilities appearing in this trace (used for AST feature fail rates).
        trace_ability_keys: set[tuple[str, int | None]] = set()
        for cn in id_to_card.values():
            if cn in corpus.card_abilities:
                for ab in corpus.card_abilities[cn]:
                    trace_ability_keys.add((cn, ab))
            elif cn in corpus.card_entries:
                trace_ability_keys.add((cn, None))
        for ln in lines:
            if ln.startswith("A fire_idx ") or ln.startswith("A activate_idx "):
                p = ln.split()
                if len(p) >= 4 and p[2].startswith("PL!"):
                    trace_ability_keys.add((p[2].split("@")[0], int(p[3]) if p[3].isdigit() else None))
        for cn, ab, _ in crumbs.values():
            if cn and cn != "-":
                trace_ability_keys.add((cn, ab))
        m_hint = CARD_IN_TEST_RE.search(test_name)
        if m_hint:
            hint_cn = m_hint.group(1)
            if hint_cn in corpus.card_abilities:
                for ab in corpus.card_abilities[hint_cn]:
                    trace_ability_keys.add((hint_cn, ab))
            else:
                trace_ability_keys.add((hint_cn, None))
        feats = set()
        for key in trace_ability_keys:
            feats.update(corpus.features_by_ability.get(key, ()))
        si = {"PASS": 0, "DIVERGED": 1, "PARTIAL": 2, "SETUP_ONLY": 3}.get(st)
        for f in feats:
            feature_hits[f][0] += 1
            if si is not None:
                feature_hits[f][1 + si] += 1

        # Triggering card attribution for this trace (for card+ability clusters).
        trigger_keys: set[tuple[str, int | None]] = set()
        for cn, ab, _ in reversed(list(crumbs.values())):
            if cn and cn != "-":
                trigger_keys.add((cn, ab))
                break
        if not trigger_keys:
            for ln in reversed(lines):
                if ln.startswith("A fire_idx ") or ln.startswith("A activate_idx "):
                    p = ln.split()
                    if len(p) >= 4 and p[2].startswith("PL!"):
                        trigger_keys.add((p[2].split("@")[0], int(p[3]) if p[3].isdigit() else None))
                        break
        if not trigger_keys and m_hint:
            hint_cn = m_hint.group(1)
            if hint_cn in corpus.card_abilities:
                for ab in corpus.card_abilities[hint_cn]:
                    trigger_keys.add((hint_cn, ab))
            else:
                trigger_keys.add((hint_cn, None))
        # For a diverged trace the owning ability is the one attached to the
        # failing block (exact breadcrumb / op / nearest RESOLVE), not simply
        # the last card breadcrumb or fire_idx anywhere in the trace.
        div_cn = div_ab = div_src = None
        if st == "DIVERGED":
            div_cn, div_ab, div_src = attribute_op(
                first["op"] if first else "(no-diff-detail)", diffs, lines,
                id_to_card, crumbs, test_name,
                first["op_full"] if first else None)
            if div_cn is not None:
                trigger_keys = {(div_cn, div_ab)}
        for key in trigger_keys:
            s = card_stats[key]
            if st == "PASS":
                s["pass"] += 1
            elif st == "DIVERGED":
                s["diverged"] += 1
            elif st == "PARTIAL":
                s["partial"] += 1
            elif st == "SETUP_ONLY":
                s["setup_only"] += 1
            else:
                s["other"] += 1

        if st == "PARTIAL":
            for ln in lines:
                if ln.startswith("PD "):
                    partial_pd[ln[3:].strip()] += 1
                    break
            for ln in lines:
                mm = re.match(r"A\s+([A-Za-z0-9_]+)", ln)
                if mm:
                    partial_ops[mm.group(1)] += 1
            # Count blocked answer opportunities: a SYNC carrying a non-none
            # PD immediately followed by an A select / A resume. These are
            # traces whose prompt came from an untraced fixture action; C's
            # ability queue is not serialized, so it cannot answer them yet.
            for i, ln in enumerate(lines):
                if not ln.startswith("SYNC"):
                    continue
                pd_line = next((lines[j][3:].strip() for j in range(i + 1, min(i + 40, len(lines)))
                                if lines[j].startswith("PD ")), None)
                if not pd_line or pd_line == "none":
                    continue
                nxt = next((lines[j] for j in range(i + 1, min(i + 45, len(lines)))
                            if lines[j].startswith("A ")), None)
                if nxt and nxt.split()[1] in ("select", "resume"):
                    partial_prompt_import[pd_line.split(":")[0]] += 1
                    partial_op_counts[nxt.split()[1]] += 1
        elif st == "SETUP_ONLY":
            prefix = "::".join(test_name.split("::")[:2]) or "(root)"
            setup_test_prefixes[prefix] += 1
            if any(ln.startswith("R ") for ln in lines):
                setup_recalc_tests += 1

        if st != "DIVERGED":
            continue

        op = first["op"] if first else "(no-diff-detail)"
        op_counts[op] += 1
        primary = first["primary_class"] if first else "no_diff_detail"
        class_counts[primary] += 1
        op_class_counts[(op, primary)] += 1
        if len(class_details[primary]) < 6:
            class_details[primary].append(f"{test_name} [{op}] " + "; ".join(first["details"][:3]) if first else test_name)
        for b in blocks:
            total_pairs += b["pairs"]
            total_shift_pairs += b["shift_pairs"]
        if first and first["pairs"] and first["shift_pairs"] >= 1:
            first_positional_noise += 1

        cn, ab, src = div_cn, div_ab, div_src
        if cn is not None:
            card_stats[(cn, ab if ab is not None else None)]["sources"][src] += 1
            key = (cn, ab if ab is not None else None)
            cluster_examples[key].append(test_name)
            cluster_ops[key][op] += 1
            cluster_classes[key][primary] += 1
            cluster_features[key].update(feats)
        problem_rows.append({
            "op": op, "class": primary, "card_no": cn, "ab_idx": ab,
            "test": test_name, "handlers": [], "feats": feats,
            "detail": first["details"][0] if first and first["details"] else "",
            "actions_fail": r.get("actions_fail", 0),
        })

    # Feature fail-rate ranking across ALL traced abilities (PASS + DIVERGED).
    baseline = len(diverged) / max(1, len(rows))
    verified_total = sum(1 for r in rows if r["status"] in ("PASS", "DIVERGED"))
    verified_diverged = sum(1 for r in rows if r["status"] == "DIVERGED")
    baseline_verified = verified_diverged / max(1, verified_total)

    feature_stats = []
    for feat, (total, passed, div, partial, setup) in feature_hits.items():
        if total < 5:
            continue
        keys = corpus.feature_abilities.get(feat, set())
        rate = div / total
        feature_stats.append({
            "feature": feat, "traces": total, "diverged": div,
            "pass": passed, "partial": partial, "setup_only": setup,
            "fail_rate": round(rate, 4),
            "lift": round(rate / baseline, 2) if baseline else 0.0,
            "needs_new_test": div > 0 and passed == 0,
            "abilities_with_feature": len(keys),
            "top_cards": [f"{cn}#ab{ab}" for cn, ab in sorted(keys, key=lambda k: -card_stats.get(k, {}).get("diverged", 0))[:3]],
        })
    # Prefer high-signal features: enough failures, high fail rate / lift.
    feature_stats.sort(key=lambda x: (-x["diverged"], -x["fail_rate"], x["feature"]))

    # Rank diverged tests by the highest-lift ability feature they exercise:
    # those tests give the most signal per fix when burning down C handlers.
    feat_lift = {f["feature"]: f["lift"] for f in feature_stats}
    feat_counts = {f["feature"]: f["diverged"] for f in feature_stats}
    # Only high-lift AST features drive feature-specific handler pointers; a
    # common feature with ~1× lift would otherwise implicate every C file.
    for pr in problem_rows:
        strong = {f for f in pr["feats"] if feat_lift.get(f, 0.0) >= 2.0}
        pr["handlers"] = suggest_handlers(pr["op"], pr["class"], strong)
        for h in pr["handlers"]:
            handler_counts[h] += 1

    # Single "oh, these are the problems" shortlist: group diverged traces by
    # (triggering op, semantic class, attributed card+ability) and attach the
    # highest-lift AST feature and likely C handler files.
    prob_groups: dict[tuple, dict] = collections.defaultdict(
        lambda: {"count": 0, "tests": [], "details": [], "handlers": collections.Counter()}
    )
    for pr in problem_rows:
        card_key = (pr["card_no"], pr["ab_idx"]) if pr["card_no"] else None
        gk = (pr["op"], pr["class"], card_key)
        g = prob_groups[gk]
        g["count"] += 1
        if len(g["tests"]) < 3:
            g["tests"].append(pr["test"])
        if pr["detail"] and len(g["details"]) < 2 and pr["detail"] not in g["details"]:
            g["details"].append(pr["detail"])
        for h in pr["handlers"]:
            g["handlers"][h] += 1
    top_problems = []
    for (op, cls, card_key), g in prob_groups.items():
        fset = cluster_features.get(card_key, set()) if card_key else set()
        ranked_feats = sorted(fset, key=lambda f: (-feat_lift.get(f, 0.0), -feat_counts.get(f, 0)))
        top_feat = ranked_feats[0] if ranked_feats else None
        cn, ab = card_key if card_key else (None, None)
        top_problems.append({
            "op": op, "semantic_class": cls,
            "card_no": cn, "ab_idx": ab,
            "card_name": corpus.card_name.get(cn, "") if cn else "",
            "diverged": g["count"],
            "share": round(g["count"] / max(1, len(diverged)), 4),
            "top_feature": top_feat,
            "feature_lift": feat_lift.get(top_feat, 0.0) if top_feat else 0.0,
            "handlers": [h for h, _ in g["handlers"].most_common(3)],
            "symptom": "; ".join(g["details"]),
            "example_tests": g["tests"],
            "card_text": corpus.text_for(cn, ab) if cn else "",
        })
    top_problems.sort(key=lambda x: (-x["diverged"], -x["feature_lift"], x["semantic_class"]))

    prioritized_tests = []
    for r in diverged:
        fset = set()
        lines, id_to_card, crumbs = trace_cache.get(r.get("file", ""), ([], {}, {}))
        keys = set()
        for cn in id_to_card.values():
            for ab in corpus.card_abilities.get(cn, ()):
                keys.add((cn, ab))
        for cn, ab, _ in crumbs.values():
            if cn and cn != "-":
                keys.add((cn, ab))
        for cn, ab in keys:
            fset.update(corpus.features_by_ability.get((cn, ab), ()))
        lifts = [feat_lift.get(f, 0.0) for f in fset]
        best = max(lifts) if lifts else 0.0
        blocks = [classify_block(b) for b in parse_diff_blocks(r.get("diffs", []))]
        first = blocks[0] if blocks else None
        prioritized_tests.append({
            "test": r.get("test", ""), "op": first["op"] if first else "(unknown)",
            "semantic_class": first["primary_class"] if first else "no_diff_detail",
            "max_feature_lift": round(best, 2),
            "actions_fail": r.get("actions_fail", 0),
            "ar_mismatch": r.get("ar_mismatch", 0),
        })
    prioritized_tests.sort(key=lambda x: (-x["max_feature_lift"], -x["actions_fail"], x["test"]))

    # Card + ability-index clusters ranked by diverged trace count.
    clusters = []
    for (cn, ab), s in card_stats.items():
        if s["diverged"] == 0 or cn is None:
            continue
        u = corpus.ast_for(cn, ab)
        ast = {k: v for k, v in u.items() if k in ("triggers", "use_limit", "is_null", "cost", "effect")} if u else {}
        ckey = (cn, ab)
        cf = cluster_features.get(ckey, set())
        top_feat = sorted(cf, key=lambda f: (-feat_lift.get(f, 0.0), -feat_counts.get(f, 0)))[0] if cf else None
        clusters.append({
            "card_no": cn, "ab_idx": ab, "card_name": corpus.card_name.get(cn, ""),
            "diverged": s["diverged"], "pass": s["pass"], "partial": s["partial"],
            "setup_only": s["setup_only"],
            "fail_rate": round(s["diverged"] / max(1, s["diverged"] + s["pass"]), 4),
            "attribution": dict(s["sources"]),
            "top_op": cluster_ops[ckey].most_common(1)[0][0] if cluster_ops[ckey] else "",
            "top_class": cluster_classes[ckey].most_common(1)[0][0] if cluster_classes[ckey] else "",
            "top_feature": top_feat,
            "feature_lift": feat_lift.get(top_feat, 0.0) if top_feat else 0.0,
            "handlers": suggest_handlers(
                cluster_ops[ckey].most_common(1)[0][0] if cluster_ops[ckey] else "",
                cluster_classes[ckey].most_common(1)[0][0] if cluster_classes[ckey] else "",
                {f for f in cf if feat_lift.get(f, 0.0) >= 2.0},
            ),
            "text": corpus.text_for(cn, ab),
            "ast": ast,
            "sample_tests": cluster_examples.get(ckey, [])[:3],
        })
    clusters.sort(key=lambda x: (-x["diverged"], -x["fail_rate"], x["card_no"]))

    return {
        "status_counts": dict(by_status),
        "total_traces": len(rows),
        "baseline_fail_rate": round(baseline, 4),
        "baseline_verified_fail_rate": round(baseline_verified, 4),
        "positional_shift_noise": {
            "first_diff_blocks_with_shift_pairs": first_positional_noise,
            "first_diff_blocks_total": len(diverged),
            "pairs_total": total_pairs, "shift_pairs": total_shift_pairs,
        },
        "op_counts": dict(op_counts),
        "semantic_class_counts": dict(class_counts),
        "op_by_class_counts": {f"{op}|{cls}": n for (op, cls), n in op_class_counts.most_common()},
        "semantic_class_examples": dict(class_details),
        "handler_counts": dict(handler_counts),
        "top_problems": top_problems[:30],
        "feature_fail_rates": feature_stats,
        "card_ability_clusters": clusters,
        "prioritized_tests": prioritized_tests[:50],
        "unverified_diagnostics": {
            "partial_prompt_types": dict(partial_pd.most_common(20)),
            "partial_ops": dict(partial_ops.most_common(20)),
            "partial_prompt_import_opportunities": sum(partial_prompt_import.values()),
            "partial_prompt_import_types": dict(partial_prompt_import.most_common(20)),
            "partial_prompt_import_ops": dict(partial_op_counts.most_common(10)),
            "setup_only_prefixes": dict(setup_test_prefixes.most_common(20)),
            "setup_only_with_recalc_op": setup_recalc_tests,
        },
    }


def compact_ast(ast: dict, max_chars: int = 650) -> str:
    """Compact parsed ability JSON (drop repeated text fields) for the report."""
    def strip(o):
        if isinstance(o, dict):
            return {k: strip(v) for k, v in o.items() if k != "text"}
        if isinstance(o, list):
            return [strip(v) for v in o]
        return o
    s = json.dumps(strip(ast), ensure_ascii=False, separators=(",", ":"))
    return s if len(s) <= max_chars else s[:max_chars] + "..."


def render_markdown(analysis: dict, out_dir: Path) -> str:
    """Render the semantic report sections (also appended to report.md)."""
    lines: list[str] = []
    st = analysis["status_counts"]
    div = st.get("DIVERGED", 0)
    noise = analysis["positional_shift_noise"]
    base = analysis["baseline_fail_rate"]
    lines += [
        "", "## Semantic divergence analysis", "",
        f"- Joined traces: {analysis['total_traces']} "
        f"({st.get('PASS', 0)} PASS / {div} DIVERGED / {st.get('PARTIAL', 0)} PARTIAL / "
        f"{st.get('SETUP_ONLY', 0)} SETUP_ONLY); baseline fail rate {base:.1%}.",
        f"- Keyed semantic diffs eliminate positional shift noise: "
        f"{noise['first_diff_blocks_with_shift_pairs']}/{noise['first_diff_blocks_total']} "
        f"first-diff blocks had shifted index pairs; "
        f"{noise['shift_pairs']}/{noise['pairs_total']} printed pairs were shift artifacts.",
        "", "### THESE ARE THE PROBLEMS — ranked fix shortlist", "",
        "Each row joins the failing op, keyed semantic symptom, attributed card+ability, "
        "highest-lift AST feature, and heuristic C handler files (relative to `engine_c_wip/`).",
        "",
    ]
    for i, p in enumerate(analysis.get("top_problems", [])[:15], 1):
        card = f"{p['card_no']} ab#{p['ab_idx']} ({p['card_name']})" if p["card_no"] else "(no active ability)"
        feat = f"`{p['top_feature']}` ({p['feature_lift']:.1f}×)" if p["top_feature"] else "-"
        handlers = ", ".join(f"`{h}`" for h in p["handlers"]) or "-"
        symptom = p["symptom"][:140] or "-"
        lines.append(
            f"{i}. **{p['diverged']} traces ({p['share']:.1%}) — `{p['op']}` → `{p['semantic_class']}`** "
            f"· {card} · feature {feat} · C: {handlers}"
        )
        lines.append(f"    - Symptom: `{symptom}`")
        if p["example_tests"]:
            lines.append(f"    - Example: `{p['example_tests'][0]}`")
    lines += [
        "", "### Likely C handler files (heuristic pointers by diverged trace count)", "",
        "| C file | Diverged traces |", "|---|---:|",
    ]
    for h, n in sorted(analysis.get("handler_counts", {}).items(), key=lambda kv: -kv[1])[:12]:
        lines.append(f"| `{h}` | {n} |")
    lines += ["", "### Triggering op (first failing block)", "",
        "| Op | Diverged | Share |", "|---|---:|---:|",
    ]
    for op, n in sorted(analysis["op_counts"].items(), key=lambda kv: -kv[1]):
        lines.append(f"| `{op}` | {n} | {n / max(1, div):.1%} |")

    lines += ["", "### Semantic diff class (keyed, zone-aware)", "",
              "| Class | Diverged | Share |", "|---|---:|---:|"]
    for cls, n in sorted(analysis["semantic_class_counts"].items(), key=lambda kv: -kv[1]):
        lines.append(f"| `{cls}` | {n} | {n / max(1, div):.1%} |")

    lines += ["", "### Op × semantic class (top 30)", "",
              "| Op | Class | Diverged |", "|---|---|---:|"]
    for key, n in list(analysis["op_by_class_counts"].items())[:30]:
        op, cls = key.split("|", 1)
        lines.append(f"| `{op}` | `{cls}` | {n} |")

    feats = analysis["feature_fail_rates"]
    lines += ["", "### Ability AST features ranked by fail rate", "",
              "Features extracted from `cards/abilities.json` across all joined traces "
              "(PASS + DIVERGED + PARTIAL + SETUP_ONLY); `lift` is fail rate / corpus baseline.",
              "", "| Feature | Traces | Diverged | Fail rate | Lift | Top card+ability |",
              "|---|---:|---:|---:|---:|---|"]
    for f in feats[:35]:
        tops = ", ".join(f["top_cards"][:2])
        lines.append(f"| `{f['feature']}` | {f['traces']} | {f['diverged']} | "
                     f"{f['fail_rate']:.1%} | {f['lift']:.1f}× | {tops} |")

    by_lift = [f for f in feats if f["traces"] >= 5]
    by_lift.sort(key=lambda x: (-x["lift"], -x["diverged"]))
    lines += ["", "### Highest-lift ability features (>=5 traces, broken/missing C branches)", "",
              "| Feature | Traces | Diverged | Fail rate | Lift | Top card+ability |",
              "|---|---:|---:|---:|---:|---|"]
    for f in by_lift[:25]:
        tops = ", ".join(f["top_cards"][:2])
        lines.append(f"| `{f['feature']}` | {f['traces']} | {f['diverged']} | "
                     f"{f['fail_rate']:.1%} | {f['lift']:.1f}× | {tops} |")

    lines += ["", "### Diverged card + ability-index clusters", "",
              "Ranked by diverged trace count; each shows its dominant op / semantic class, "
              "card text and compact parsed JSON (full AST in `semantic_analysis.json`).", ""]
    for c in analysis["card_ability_clusters"][:20]:
        ab_s = f"ab#{c['ab_idx']}" if c["ab_idx"] is not None else "ab#?"
        feat = f"`{c['top_feature']}` ({c['feature_lift']:.1f}×)" if c.get("top_feature") else "-"
        handlers = ", ".join(f"`{h}`" for h in c.get("handlers", [])) or "-"
        lines.append(f"#### {c['card_no']} ({c['card_name']}) {ab_s} — "
                     f"{c['diverged']} diverged / {c['pass']} passed ({c['fail_rate']:.0%} fail) "
                     f"· `{c.get('top_op')}` → `{c.get('top_class')}`")
        lines.append(f"- Signal: {feat} · C: {handlers}")
        if c["text"]:
            lines.append(f"- Card text: {c['text'][:220]}")
        if c["ast"]:
            lines.append(f"- Parsed JSON: `{compact_ast(c['ast'])}`")
        if c["sample_tests"]:
            lines.append(f"- Example: `{c['sample_tests'][0]}`")
        lines.append("")

    ud = analysis["unverified_diagnostics"]
    lines += ["### Unverified categories (making more tests useful)", "",
              f"- `PARTIAL` ({st.get('PARTIAL', 0)} traces): blocked answer ops {ud['partial_ops']}. "
              f"{ud['partial_prompt_import_opportunities']} have a `SYNC` carrying a non-`none` `PD` "
              f"immediately before `A select`/`A resume` ({ud['partial_prompt_import_ops']}): "
              f"PD types {ud['partial_prompt_import_types']}. Those prompts come from untraced "
              "fixture actions; C's ability queue is not serialized in `SYNC`, so it cannot "
              "answer them yet (requires an `R`-op / queue import in `trace_replay.c`).",
              f"- `SETUP_ONLY` ({st.get('SETUP_ONLY', 0)} traces): "
              f"{ud['setup_only_with_recalc_op']} contain an `R` op; the rest are pure "
              "helper/assertion tests with no verified engine transition. Top prefixes: "
              f"{ud['setup_only_prefixes']}.",
              "", "### Useful-test shortlist (highest-lift ability branches to cover/repair)", "",
              "| Feature | Diverged / Traces | Pass | Lift | Top card+ability |",
              "|---|---:|---:|---:|---|"]
    blind = [f for f in feats if f["lift"] >= 2.5 and f["diverged"] >= 5]
    blind.sort(key=lambda x: (-x["lift"], -x["diverged"]))
    for f in blind[:20]:
        lines.append(f"| `{f['feature']}` | {f['diverged']} / {f['traces']} | "
                     f"{f['pass']} | {f['lift']:.1f}× | {', '.join(f['top_cards'][:2])} |")
    if not blind:
        lines.append("- (none in this corpus)")
    lines += ["", "### Highest-signal diverged tests (ranked by max ability-feature lift)", "",
              "| Test | Op | Semantic class | Max lift | Fail blocks |",
              "|---|---|---|---:|---:|"]
    for t in analysis.get("prioritized_tests", [])[:15]:
        lines.append(f"| `{t['test']}` | `{t['op']}` | `{t['semantic_class']}` | "
                     f"{t['max_feature_lift']:.1f}× | {t['actions_fail']} |")
    lines.append("")
    return "\n".join(lines)


def write_outputs(summary: dict, summary_path: Path, out_dir: Path,
                  corpus: AbilityCorpus | None = None) -> dict:
    analysis = analyze(summary, corpus=corpus)
    (out_dir / "semantic_analysis.json").write_text(
        json.dumps(analysis, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    semantic_md = render_markdown(analysis, out_dir)
    (out_dir / "semantic_report.md").write_text(
        "# Semantic parity analysis\n" + semantic_md, encoding="utf-8"
    )
    report_path = out_dir / "report.md"
    old = report_path.read_text(encoding="utf-8") if report_path.exists() else ""
    marker = "## Semantic divergence analysis"
    base = old.split(marker, 1)[0].rstrip() + "\n" if marker in old else old.rstrip() + "\n"
    # Drop legacy positional line-count clusters / raw diff dumps when upgrading
    # an existing report, so the report is grouped by op + semantic class only.
    for legacy in ("## Top divergence clusters", "## Sample diverged traces"):
        if legacy in base:
            base = base.split(legacy, 1)[0].rstrip() + "\n"
    (out_dir / "report.md").write_text(base + semantic_md, encoding="utf-8")
    return analysis


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--summary", required=True, help="Path to summary.json from run_rust_trace_parity.py")
    ap.add_argument("--out", default="", help="Output directory (default: summary's parent)")
    ap.add_argument("--abilities", default=str(ABILITIES_JSON))
    ap.add_argument("--cards", default=str(CARDS_JSON))
    args = ap.parse_args()
    sp = Path(args.summary)
    out = Path(args.out) if args.out else sp.parent
    out.mkdir(parents=True, exist_ok=True)
    summary = json.loads(sp.read_text(encoding="utf-8"))
    corpus = AbilityCorpus(Path(args.abilities), Path(args.cards))
    analysis = write_outputs(summary, sp, out, corpus)
    print(json.dumps({
        "status_counts": analysis["status_counts"],
        "op_counts": analysis["op_counts"],
        "top_classes": sorted(analysis["semantic_class_counts"].items(), key=lambda kv: -kv[1])[:12],
        "top_features": [(f["feature"], f["diverged"], f["fail_rate"]) for f in analysis["feature_fail_rates"][:12]],
        "top_clusters": [(c["card_no"], c["ab_idx"], c["diverged"]) for c in analysis["card_ability_clusters"][:12]],
        "report": str(out / "report.md"),
    }, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
