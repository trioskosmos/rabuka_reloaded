#!/usr/bin/env python3
"""One entry point for the whole card pipeline. Everything else is a library.

The corpus is a chain of generated artifacts, and each link is a separate script
that must run in a fixed order against the previous link's output. That order used
to live in prose in `docs/ADDING_AN_EXPANSION.md` and in muscle memory, which is
how a re-download once shipped without `compile_cards.py` (the engine then served
the old pool) and once dropped every card's `faq` (nothing failed — an empty list
is valid). This script is that prose, executed.

    python cards/refresh.py                  # regenerate artifacts from cards.json
    python cards/refresh.py --import BP08    # scrape one expansion, then regenerate
    python cards/refresh.py --redownload     # full API pull, diff, install, regenerate
    python cards/refresh.py --check          # verify only, write nothing
    python cards/refresh.py --test           # ...and run the engine suite too
    python cards/refresh.py --images-only    # just fetch card art the web UI is missing

`--check` is safe in CI: it runs the extractor with `--validate-only` and the
inventory with `--check`, neither of which writes.

Exit codes: 0 clean, 1 a step failed or a check found drift.

See docs/ADDING_AN_EXPANSION.md for what each artifact is and why the field
mapping is the way it is. This script deliberately does not duplicate that.
"""

import argparse
import datetime
import json
import shutil
import subprocess
import sys
import zlib
from pathlib import Path

CARDS = Path(__file__).resolve().parent
ROOT = CARDS.parent
PY = sys.executable


def step(title):
    print(f"\n{'=' * 72}\n== {title}\n{'=' * 72}", flush=True)


def run(title, args, cwd=CARDS, optional=False, python=None):
    """Run one pipeline step, streaming its output. Returns True on success."""
    step(title)
    cmd = [python or PY] + [str(a) for a in args]
    print(f"$ {' '.join(cmd)}\n", flush=True)
    code = subprocess.call(cmd, cwd=str(cwd))
    if code != 0:
        label = "FAILED (non-fatal)" if optional else "FAILED"
        print(f"\n!! {title}: {label} (exit {code})", flush=True)
        return False
    return True


def cargo_test():
    # `--tests`, not `--test run_all`: the project gate is every test target
    # (run_all plus the extracted roots like llcg_bridge).
    step("engine suite (cargo test --tests)")
    code = subprocess.call(["cargo", "test", "--tests"], cwd=str(ROOT / "engine"))
    return code == 0


def has_pillow(python):
    probe = subprocess.run(
        [python, "-c", "import PIL"], capture_output=True
    )
    return probe.returncode == 0


def pillow_python():
    """An interpreter that can convert images, preferring the one running this script.

    Deliberately separate from PY: the build steps should run under a STABLE
    interpreter, because `zlib.compress` output depends on the zlib build and the
    manifest records which one wrote the committed blobs. Card art is not part of
    the build, so it is allowed to run somewhere else — otherwise "Pillow is only
    installed for that other Python" would force a needless recompression of the
    blobs.
    """
    candidates = [PY, shutil.which("python"), shutil.which("python3")]
    seen = set()
    for python in candidates:
        if not python or python in seen:
            continue
        seen.add(python)
        if has_pillow(python):
            return python
    return None


def fetch_images(optional=True):
    python = pillow_python()
    if python is None:
        print(
            "\n!! skipping card art: no interpreter with Pillow was found.\n"
            f"   tried: {PY}, python, python3\n"
            "   pip install Pillow   (for whichever of those you use), then re-run with\n"
            "   --images-only to fetch just the art.\n"
            "   This does not affect the engine — art is not a build input.",
            flush=True,
        )
        # Skipped is not failed: art is not a build input, so a missing Pillow must
        # not turn an otherwise clean regeneration into a non-zero exit.
        return True if optional else False
    if python != PY:
        print(f"\n(using {python} for card art — it has Pillow, this one does not)")
    return run(
        "card art for the web UI",
        ["fetch_missing_images.py"],
        python=python,
        optional=optional,
    )


# ---------------------------------------------------------------------------
# corpus
# ---------------------------------------------------------------------------


def import_expansion(code, with_images):
    """One new set, merged into the existing corpus."""
    ok = run(
        f"scrape {code}",
        ["scrape_expansion.py", code] + ([] if with_images else ["--no-images"]),
    )
    return ok


def redownload(with_images):
    """Full API pull into a separate file, diffed, then installed over cards.json.

    The pull never writes cards.json itself — `redownload_all.py` deliberately
    targets `cards_redownload.json`, so there is always a file to diff against and
    a file to fall back to. Installing is a separate, explicit copy here, with the
    previous corpus kept beside the raw payloads.
    """
    if not run("download every expansion", ["redownload_all.py", "--merge-missing"]):
        return False

    # Informational, and it must run BEFORE the install: it compares the fresh
    # pull against the corpus still on disk.
    run("diff against the current corpus", ["diff_redownload.py"], optional=True)

    step("install cards_redownload.json -> cards.json")
    backup = CARDS / "_redownload" / (
        "cards_before_" + datetime.datetime.now().strftime("%Y%m%d_%H%M%S") + ".json"
    )
    shutil.copy2(CARDS / "cards.json", backup)
    shutil.copy2(CARDS / "cards_redownload.json", CARDS / "cards.json")
    print(f"previous corpus kept at {backup.relative_to(ROOT)}")
    print(f"installed {CARDS / 'cards.json'}")

    if not with_images:
        return True
    return fetch_images(optional=True)


# ---------------------------------------------------------------------------
# regeneration
# ---------------------------------------------------------------------------


def regenerate():
    """cards.json -> every generated artifact, in dependency order."""
    ok = True
    # name_key first: it writes cards.json, so it must precede anything that reads it.
    ok &= run("backfill name_key", ["normalise_names.py"])
    ok &= run("card blob + cards_gen.rs", ["compile_cards.py"])
    # Single regeneration entry point: abilities.json, bytecode, abilities_gen.rs and
    # both decoders. Never hand-edit the *_gen.rs files it writes.
    ok &= run(
        "abilities.json + bytecode + decoders",
        ["ability_extraction/extract_card_abilities.py"],
    )
    # --families is required for docs/ABILITY_FAMILIES.md; without it that file
    # silently goes stale while everything else updates.
    ok &= run("coverage inventory + docs", ["test_inventory.py", "--families"])
    ok &= run("group tree", ["gen_group_tree.py"])
    return ok


# ---------------------------------------------------------------------------
# verification
# ---------------------------------------------------------------------------


def provenance():
    """Is `cards.bin.z` actually the blob that `cards.json` compiles to?

    Recomputed rather than read from `generation_manifest.json`, because that file
    is a single slot shared by two compilers: `compile_cards.py` and
    `compile_abilities.py` both write it, so after a full run it describes
    abilities.json and says nothing about the card blob. Recompiling in-process
    answers the question directly and cannot drift.

    This is the check that was missing when a re-download replaced cards.json and
    nobody re-ran `compile_cards.py`: the engine kept serving the previous pool and
    every test still passed.

    `zlib.compress` output depends on the zlib BUILD, not just the level —
    CPython 3.14's zlib-ng emits ~70 fewer bytes for the same payload than
    CPython 3.13's plain zlib, and both streams are readable by either build.
    So the gate compares the DECOMPRESSED payload against a fresh compile: a
    different compression is reported as a note, not a failure (CI's default
    python3 is plain zlib, the committed blob was written by 3.14/zlib-ng).
    A stale or corrupt blob still fails. The manifest keeps recording which
    zlib wrote the committed blob.
    """
    sys.path.insert(0, str(CARDS))
    import compile_cards  # noqa: PLC0415 - local, and only this check needs it

    blob_path = CARDS / "build" / "cards.bin.z"
    if not blob_path.exists():
        print(f"{blob_path} is missing — run compile_cards.py")
        return False

    cards_dict = json.loads((CARDS / "cards.json").read_text(encoding="utf-8"))
    blob, _, _ = compile_cards.compile_all(cards_dict)
    want = compile_cards.compress_with_header(blob, b"CARD")
    got = blob_path.read_bytes()

    if want == got:
        print(f"{len(cards_dict)} cards -> {len(got)}b, matches cards.json exactly")
        return True

    # The manifest's top level describes whichever compiler ran last, but D130
    # keeps per-compiler sections — the CARDS section's zlib is the fact that
    # matters here, regardless of run order (top level kept as the fallback
    # for pre-merge manifests).
    built_zlib = "?"
    manifest_path = CARDS / "build" / "generation_manifest.json"
    if manifest_path.exists():
        try:
            man = json.loads(manifest_path.read_text(encoding="utf-8"))
            cards_section = (man.get("compilers") or {}).get("cards") or {}
            built_zlib = (cards_section.get("output") or {}).get("zlib") or man.get(
                "output", {}
            ).get("zlib", "?")
        except (ValueError, OSError):
            pass

    def payload(data: bytes) -> bytes:
        """Decompress exactly one zlib stream, rejecting trailing garbage."""
        dec = zlib.decompressobj()
        out = dec.decompress(data) + dec.flush()
        if not dec.eof or dec.unused_data or dec.unconsumed_tail:
            raise ValueError("not a single complete zlib stream")
        return out

    try:
        got_payload, want_payload = payload(got), payload(want)
    except (zlib.error, ValueError) as exc:
        print(f"cards.bin.z is not a valid zlib stream ({exc}) — rebuild with "
              "compile_cards.py")
        return False

    if got_payload == want_payload:
        print(f"{len(cards_dict)} cards -> {len(got)}b: payload matches cards.json "
              f"exactly. Compressed with zlib {built_zlib}, this interpreter has "
              f"{zlib.ZLIB_VERSION} ({len(want)}b) — different zlib builds, no data "
              "drift; no rebuild needed.")
        return True

    print(f"cards.bin.z does not match a fresh compile of cards.json "
          f"(on disk {len(got)}b, recompiled {len(want)}b; payloads differ).")
    if len(got_payload) == len(want_payload):
        print("  Same payload length, different bytes — the blob was edited by hand or "
              "written by a different generator. Rebuild with compile_cards.py.")
    else:
        print("  cards.json changed since the blob was built — the engine is serving a "
              "stale pool. Run compile_cards.py.")
    return False


def wire_contract():
    """Run the Python wire-contract tests. Returns True when every module passes.

    These are NOT cargo tests and they are NOT pytest: `_runner.py` discovers
    `test_*` callables explicitly and treats a module that yields zero tests as a
    hard failure. They guard the encoder/decoder contract that no other gate can
    see — most importantly
    `test_ability_compiler.py::test_action_table_entries_are_all_executable_or_documented`,
    which is the only thing proving that every `action` name
    `ACTION_TO_VARIANT_TAG` can emit is a name `ActionType::from_str` can read
    (it derives the executable set from `enums.rs`). Without it the failure mode
    is silent: `decode_effect_field` logs `unknown action string` and keeps the
    default action, so the ability executes as something it is not.

    They had never been wired into any gate — CI runs only `cargo test` — so a
    clean `--check` said nothing about them. That is the same rot that took the
    `json_path_test` oracle down to a compile error nobody noticed.
    """
    step("python wire-contract tests")
    tests_dir = CARDS / "ability_extraction" / "tests"
    modules = sorted(tests_dir.glob("test_*.py"))
    if not modules:
        print(f"!! no wire-contract test modules under {tests_dir}", flush=True)
        return False
    ok = True
    for module in modules:
        print(f"$ {PY} {module.name}", flush=True)
        code = subprocess.call([PY, str(module)], cwd=str(tests_dir))
        if code != 0:
            print(f"\n!! {module.name} FAILED (exit {code})", flush=True)
            ok = False
    return ok


def check(regenerated=False):
    """Every gate, without writing anything. Returns True when clean.

    `regenerated=True` (the default `main()` flow, where `regenerate()`
    just ran in this process): the parser round-trip and inventory
    freshness steps are skipped because their inputs were produced by
    the steps above moments ago — re-running them only re-read the
    same files the regeneration just wrote (~40s of a default run).
    Everything not produced by `regenerate()` (provenance recompiled
    in-process, wire contract, semantic invariants, name_key, art)
    still runs. Standalone `--check` passes False and runs all steps.
    """
    step("verify")
    results = []

    step("build provenance")
    results.append(("build provenance", provenance()))

    if regenerated:
        step("parser round-trip + validation baseline (skipped: just regenerated)")
        results.append(("parser round-trip", True))
    else:
        ok = run("parser round-trip + validation baseline", [
            "ability_extraction/extract_card_abilities.py", "--validate-only",
        ])
        results.append(("parser round-trip", ok))

    if regenerated:
        step("inventory freshness (skipped: just regenerated)")
        results.append(("inventory freshness", True))
    else:
        ok = run("inventory freshness", ["test_inventory.py", "--check"])
        results.append(("inventory freshness", ok))

    ok = run("name_key freshness", ["normalise_names.py", "--check"])
    results.append(("name_key freshness", ok))

    ok = run("card art parity", ["fetch_missing_images.py", "--check"], optional=True)
    results.append(("card art parity", ok))

    results.append(("wire contract", wire_contract()))

    ok = run("semantic invariants", ["semantic_invariants.py"])
    results.append(("semantic invariants", ok))

    step("summary")
    width = max(len(name) for name, _ in results)
    for name, ok in results:
        print(f"  {'PASS' if ok else 'FAIL'}  {name:<{width}}")
    clean = all(ok for _, ok in results)
    print(f"\n{'clean' if clean else 'DRIFT - see the failing step above'}")
    return clean


def main():
    ap = argparse.ArgumentParser(
        description="Regenerate the card pipeline, or refresh the corpus and regenerate.",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog=__doc__,
    )
    ap.add_argument("--import", dest="import_expansion", metavar="CODE",
                    help="scrape one expansion (e.g. BP08) into cards.json, then regenerate")
    ap.add_argument("--redownload", action="store_true",
                    help="pull every expansion, diff it, install it, then regenerate")
    ap.add_argument("--check", action="store_true",
                    help="verify only: write nothing, fail on drift")
    ap.add_argument("--test", action="store_true", help="also run cargo test --test run_all")
    ap.add_argument("--no-images", action="store_true",
                    help="skip the card-art download (network)")
    ap.add_argument("--images-only", action="store_true",
                    help="only fetch the missing card art; touch nothing else")
    ap.add_argument("--no-regen", action="store_true",
                    help="with --import/--redownload: stop after the corpus is written")
    args = ap.parse_args()

    if args.check:
        return 0 if check() else 1

    if args.images_only:
        return 0 if fetch_images(optional=False) else 1

    with_images = not args.no_images
    ok = True

    if args.redownload:
        ok = redownload(with_images)
    elif args.import_expansion:
        ok = import_expansion(args.import_expansion, with_images)

    regenerated = False
    if ok and not args.no_regen:
        ok = regenerate()
        regenerated = ok
        if with_images and not args.redownload:
            ok &= fetch_images(optional=True)

    if ok and args.test:
        ok = cargo_test()

    if ok:
        ok = check(regenerated=regenerated)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
