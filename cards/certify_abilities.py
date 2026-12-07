#!/usr/bin/env python3
"""Certified-ability registry with hash invalidation.

`test_inventory.py` answers "does a test touch this ability". This registry
answers "has a human/agent reviewed THIS ability end to end and pinned the
review with tests" — the four-point checklist from TEST_AUDIT_PLAN:

  clause_trace  — every printed clause maps to an IR field (no clause dropped)
  real_phase    — the pin drives real phases, not hand-pushed state
  boundary      — a threshold/limit case is pinned on both sides
  distractor    — a same-zone/same-name look-alike is pinned NOT to trigger

A review goes stale silently, so every entry is keyed on two hashes:

  ir_hash       — sha256 of the ability's parsed record in cards/abilities.json.
                  Unrelated corpus edits never demote unrelated abilities;
                  touching THIS ability's IR does.
  engine hashes — sha256 of each engine file the ability's dispatch arm lives
                  in. A change to the consuming branch invalidates the entry
                  even though the IR is untouched.

Usage:
  python cards/certify_abilities.py            # validate + report
  python cards/certify_abilities.py --check    # same, exit 1 on any invalidation
  python cards/certify_abilities.py --add 572 --engine engine/src/turn/phases.rs,engine/src/turn/live/scoring.rs \
      --pinned-by engine/tests/test_modules/.../some_test.rs --checks clause_trace,real_phase --note "..."
  python cards/certify_abilities.py --drop 572
"""

import argparse
import hashlib
import json
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ABILITIES_JSON = ROOT / "cards" / "abilities.json"
REGISTRY = ROOT / "engine" / "tests" / "CERTIFIED_ABILITIES.json"
VALID_CHECKS = ("clause_trace", "real_phase", "boundary", "distractor")


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_engine_file(path) -> str:
    """sha256 over the file's CONTENT, line endings normalized.

    Certification pins the dispatch arm's logic; a CRLF/LF round trip through
    an editor must not invalidate a review whose bytes are otherwise identical
    (engine/src/turn/phases.rs flipped endings between the pin and the next
    --check and invalidated entry 572 with zero content change).
    """
    return sha256_bytes(path.read_bytes().replace(b"\r\n", b"\n"))


def canonical_ir_hash(record) -> str:
    """sha256 over the ability's parsed record, key-order independent."""
    blob = json.dumps(record, ensure_ascii=False, sort_keys=True,
                      separators=(",", ":")).encode("utf-8")
    return sha256_bytes(blob)


def load_abilities():
    with open(ABILITIES_JSON, encoding="utf-8") as f:
        data = json.load(f)
    return data["unique_abilities"]


def load_registry():
    if not REGISTRY.exists():
        return {"schema": 1, "entries": {}}
    with open(REGISTRY, encoding="utf-8") as f:
        return json.load(f)


def write_registry(reg):
    REGISTRY.write_text(
        json.dumps(reg, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def validate_entry(idx, entry, abilities):
    """Return a list of invalidation reasons for one entry."""
    reasons = []
    if idx >= len(abilities):
        return [f"ability idx {idx} no longer exists (corpus has {len(abilities)})"]
    record = abilities[idx]
    cards = {c.split(" | ")[0] for c in record.get("cards", [])}
    if entry.get("card_no") not in cards:
        reasons.append(
            f"card_no {entry.get('card_no')} is not one of ability {idx}'s prints "
            "(corpus re-grouped this ability)"
        )
    current_ir = canonical_ir_hash(record)
    if current_ir != entry.get("ir_hash"):
        reasons.append("parsed IR changed (ir_hash mismatch) — re-review the pin")
    for rel, expected in (entry.get("engine") or {}).items():
        path = ROOT / rel
        if not path.exists():
            reasons.append(f"engine file {rel} no longer exists")
        elif sha256_engine_file(path) != expected:
            reasons.append(f"engine branch changed: {rel} — re-check the dispatch arm")
    for rel in entry.get("pinned_by") or []:
        if not (ROOT / rel).exists():
            reasons.append(f"pin file no longer exists: {rel}")
    missing = [c for c in VALID_CHECKS if c not in (entry.get("checks") or [])]
    if missing:
        reasons.append(f"checklist incomplete, missing: {', '.join(missing)}")
    return reasons


def report(check: bool) -> int:
    reg = load_registry()
    abilities = load_abilities()
    entries = reg.get("entries", {})
    print(f"Certified abilities: {len(entries)} / {len(abilities)}")
    print(f"  checklist: {'all four' if all('distractor' in (e.get('checks') or []) and 'boundary' in (e.get('checks') or []) for e in entries.values()) else 'partial — see rows below'}")
    print()
    invalidated = 0
    for idx_s in sorted(entries, key=int):
        idx = int(idx_s)
        entry = entries[idx_s]
        reasons = validate_entry(idx, entry, abilities)
        status = "OK" if not reasons else "INVALIDATED"
        print(f"[{status}] {idx:>4} {entry.get('card_no')} {entry.get('trigger')} — {entry.get('note', '')[:80]}")
        for reason in reasons:
            print(f"        {reason}")
        invalidated += bool(reasons)
    if invalidated:
        print(f"\n{invalidated} of {len(entries)} entries invalidated.")
        if check:
            print("CHECK FAIL: certified-ability registry is stale — re-review the invalidated entries")
            return 1
    else:
        print(f"\nAll {len(entries)} entries still hash-valid.")
    return 0


def add_entry(args) -> int:
    reg = load_registry()
    abilities = load_abilities()
    idx = args.add
    if idx >= len(abilities):
        print(f"ERROR: ability idx {idx} out of range ({len(abilities)} abilities)")
        return 1
    record = abilities[idx]
    cards = [c.split(" | ")[0] for c in record.get("cards", [])]
    engine = {}
    for rel in (args.engine or "").split(","):
        rel = rel.strip()
        if not rel:
            continue
        path = ROOT / rel
        if not path.exists():
            print(f"ERROR: engine file {rel} does not exist")
            return 1
        engine[rel] = sha256_engine_file(path)
    pinned = [p.strip() for p in (args.pinned_by or "").split(",") if p.strip()]
    for rel in pinned:
        if not (ROOT / rel).exists():
            print(f"ERROR: pin file {rel} does not exist")
            return 1
    checks = [c.strip() for c in (args.checks or "").split(",") if c.strip()]
    bad = [c for c in checks if c not in VALID_CHECKS]
    if bad:
        print(f"ERROR: unknown checks {bad}; valid: {', '.join(VALID_CHECKS)}")
        return 1
    entry = {
        "card_no": args.card_no or cards[0],
        "trigger": record.get("triggers"),
        "ir_hash": canonical_ir_hash(record),
        "engine": engine,
        "checks": checks,
        "pinned_by": pinned,
        "certified_at": str(date.today()),
        "note": args.note or "",
    }
    reg.setdefault("entries", {})[str(idx)] = entry
    write_registry(reg)
    print(f"Certified ability {idx} ({entry['card_no']}) with {len(engine)} engine file(s), {len(pinned)} pin(s).")
    return report(check=False)


def drop_entry(args) -> int:
    reg = load_registry()
    removed = reg.get("entries", {}).pop(str(args.drop), None)
    write_registry(reg)
    if removed is None:
        print(f"ERROR: no entry for ability {args.drop}")
        return 1
    print(f"Dropped certification for ability {args.drop} ({removed.get('card_no')}).")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--check", action="store_true", help="exit 1 if any entry is invalidated")
    ap.add_argument("--add", type=int, metavar="IDX", help="certify ability IDX")
    ap.add_argument("--drop", type=int, metavar="IDX", help="remove certification for IDX")
    ap.add_argument("--card-no", help="representative card (default: first print of the ability)")
    ap.add_argument("--engine", help="comma-separated engine files the dispatch arm lives in")
    ap.add_argument("--pinned-by", help="comma-separated test files pinning the review")
    ap.add_argument("--checks", help=f"comma-separated subset of {','.join(VALID_CHECKS)}")
    ap.add_argument("--note", help="one-line review summary")
    args = ap.parse_args()
    if args.add is not None:
        return add_entry(args)
    if args.drop is not None:
        return drop_entry(args)
    return report(check=args.check)


if __name__ == "__main__":
    sys.exit(main())
