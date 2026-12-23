"""Generalised ability-dial runner.

For each registered dial (cards/ability_dials.json) and each dose value:
mutate ONE numeric field in the parsed effect tree, recompile baked
bytecode (cards/compile_abilities.py), rebuild bot_arena in a separate
target dir (rabuka_dose_target), run audit games per condition env, and
extract the dial's behaviour metric from the audit traces.

Safety: refuses to run if cards/abilities.json is dirty in git (a
concurrent session may own it); backs up all files the compiler rewrites
and restores them byte-exact in a finally block, verifying hashes.

Usage:
  py -3 tools/dial_run.py                 # all dials
  py -3 tools/dial_run.py honoka_dig_look # one dial
  py -3 tools/dial_run.py --force         # ignore dirty-cards guard

Output: per-dial dose x condition behaviour table on stdout; audits and
built exes under %TEMP%/opencode/dials/<dial_id>/.
"""
import json, os, shutil, subprocess, sys, hashlib, collections

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.path.join(ROOT, 'engine')
OUTROOT = os.environ.get('DIAL_OUTROOT', r'C:\Users\trios\AppData\Local\Temp\opencode\dials')
BACKUP = os.environ.get('DIAL_BACKUP', r'C:\Users\trios\AppData\Local\Temp\opencode\dials_backup')
DOSE_TARGET = os.environ.get('DIAL_DOSE_TARGET', 'C:/Users/trios/AppData/Local/Temp/rabuka_dose_target')
FILES = ['cards/abilities.json', 'cards/build/abilities.bin.z', 'cards/build/abilities.bin',
         'cards/build/abilities_gen.rs', 'cards/build/abilities_strings.bin',
         'cards/build/bytecode_data.c', 'engine/src/ability/abilities_gen.rs',
         'platforms/snes/bytecode_data.c', 'cards/build/generation_manifest.json']

def sha(p):
    return hashlib.sha256(open(p, 'rb').read()).hexdigest()[:16]

def norm(s):
    import unicodedata
    return unicodedata.normalize('NFKC', s or '').upper()

def find_entry(data, dial):
    """Locate the unique_ability entry for dial.card_no (+ optional ab#)."""
    want = norm(dial['card_no'])
    wantab = dial.get('ability')
    hits = []
    for a in data['unique_abilities']:
        for c in a.get('cards', []):
            head = norm(str(c).split('|')[0].strip())
            if head == want:
                if wantab is None or f'(ab#{wantab})' in str(c):
                    hits.append(a)
                    break
    return hits

def get_path(obj, path):
    for p in path:
        obj = obj[p]
    return obj

def set_path(obj, path, val):
    for p in path[:-1]:
        obj = obj[p]
    obj[path[-1]] = val

def is_skip(d, spec):
    ch = d.get('chosen') or {}
    if ch.get('action_type') == 'ChoiceSkip':
        return True
    # A count-0 "any number" prompt ends with an EMPTY ChoiceSelect ("Done"),
    # not a ChoiceSkip. Opt in per dial so existing metrics keep their meaning.
    if spec.get('empty_select_is_skip') and ch.get('action_type') == 'ChoiceSelect':
        params = ch.get('parameters') or {}
        if not params.get('card_indices'):
            return True
    return False

def extract_metric(paths, spec):
    buckets = collections.Counter()
    for pth in paths:
        if not os.path.exists(pth):
            continue
        for line in open(pth, encoding='utf-8'):
            if not line.strip():
                continue
            d = json.loads(line)
            if d.get('event') != 'decision' or not d.get('pending_choice'):
                continue
            if spec.get('phases') and d.get('phase') not in spec['phases']:
                continue
            det = d.get('pending_choice_detail') or {}
            if not isinstance(det, dict) or not det:
                continue
            kind = next(iter(det))
            if spec.get('kinds') and kind not in spec['kinds']:
                continue
            v = det[kind] if isinstance(det[kind], dict) else {}
            if spec.get('zone') and v.get('zone') != spec['zone']:
                continue
            if spec.get('desc_contains') and spec['desc_contains'] not in (v.get('description_en') or ''):
                continue
            bucket = spec.get('bucket', 'none')
            if bucket == 'hand_size_11':
                hand = ((d.get('view') or {}).get('own') or {}).get('hand') or []
                b = 'le11' if len(hand) <= 11 else 'ge12'
            elif bucket == 'turn_le2':
                b = 't_le2' if (d.get('turn') or 99) <= 2 else 't_gt2'
            else:
                b = 'all'
            buckets[(b, 'skip' if is_skip(d, spec) else 'take')] += 1
    return buckets

def run(cmd, cwd, env, tag):
    print(f'[run] {tag}', flush=True)
    # errors='replace': cargo/rustc emit Japanese (cp932) on this machine;
    # locale decoding kills the reader thread and masks the real failure.
    r = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True,
                       encoding='utf-8', errors='replace')
    if r.returncode != 0:
        print(f"[FAIL] {tag} rc={r.returncode}\n{(r.stdout or '')[-1200:]}\n{(r.stderr or '')[-1200:]}", flush=True)
        raise SystemExit(1)
    return r

def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    force = '--force' in sys.argv
    reg = json.load(open(os.path.join(ROOT, 'cards/ability_dials.json'), encoding='utf-8'))
    dials = [d for d in reg['dials'] if not args or d['id'] in args]
    if not dials:
        print('no dials matched:', args); return
    if not force:
        st = subprocess.run(['git', 'status', '--porcelain', '--', 'cards/abilities.json'],
                            cwd=ROOT, capture_output=True, text=True,
                            encoding='utf-8', errors='replace')
        if st.stdout.strip():
            print('REFUSING: cards/abilities.json is dirty (concurrent session may own it). Commit/stash it or pass --force.')
            return
    os.makedirs(OUTROOT, exist_ok=True); os.makedirs(BACKUP, exist_ok=True)
    orig = {}
    absent = set()

    def backup_path(rel):
        # Keyed by the FULL relative path: FILES holds two basename
        # collisions (abilities_gen.rs, bytecode_data.c), so a basename key
        # made the later copy overwrite the earlier one and the restore wrote
        # the wrong file's bytes.
        return os.path.join(BACKUP, rel)

    for rel in FILES:
        src = os.path.join(ROOT, rel)
        if not os.path.exists(src):
            # Generated outputs need not exist on a fresh tree; the tool must
            # be able to bootstrap its own inputs instead of dying with a bare
            # FileNotFoundError.
            print(f'[absent] {rel} (skipped)', flush=True)
            absent.add(rel)
            continue
        dst = backup_path(rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy2(src, dst)
        orig[rel] = sha(src)
    # Printed-dose exe cache: the unmutated-dose binary is identical for
    # every dial at the same clean HEAD, and its build is ~1/4 of a dial's
    # wall time. Only used when engine/src + cards are porcelain-clean
    # (uncommitted WIP would silently change the binary).
    def _git_out(args):
        r = subprocess.run(['git'] + args, cwd=ROOT, capture_output=True, text=True,
                           encoding='utf-8', errors='replace')
        return (r.stdout or '').strip()
    _head = _git_out(['rev-parse', '--short=12', 'HEAD'])
    _src_clean = (_git_out(['status', '--porcelain', '--', 'engine/src', 'cards/abilities.json']) == '')
    CACHE_EXE = os.path.join(OUTROOT, '_exe_cache', _head or 'unknown', 'bot_arena.exe')
    CACHE_OK = bool(_head) and _src_clean
    env = dict(os.environ); env['CARGO_TARGET_DIR'] = DOSE_TARGET; env['PYTHONIOENCODING'] = 'utf-8'
    py = sys.executable
    results = {}
    try:
        for dial in dials:
            outdir = os.path.join(OUTROOT, dial['id']); os.makedirs(outdir, exist_ok=True)
            base_json = json.load(open(backup_path('cards/abilities.json'), encoding='utf-8'))
            probe = json.loads(json.dumps(base_json))
            hits = find_entry(probe, dial)
            assert len(hits) == 1, f"{dial['id']}: selector matched {len(hits)} entries"
            printed_val = get_path(hits[0], dial['path'])
            print(f"\n=== DIAL {dial['id']} card={dial['card_no']} path={'.'.join(map(str, dial['path']))} printed={printed_val} ===", flush=True)
            print(f"    theory: {dial.get('theory', '')[:220]}", flush=True)
            results[dial['id']] = {}
            for dose in dial['doses']:
                data = json.loads(json.dumps(base_json))
                entry = find_entry(data, dial)[0]
                set_path(entry, dial['path'], dose)
                with open(os.path.join(ROOT, 'cards/abilities.json'), 'w', encoding='utf-8') as fh:
                    json.dump(data, fh, ensure_ascii=False)
                exe = os.path.join(outdir, f"bot_arena_{dial['id']}_d{dose}.exe".replace('-', 'm'))
                if dose == printed_val and CACHE_OK and os.path.exists(CACHE_EXE):
                    print(f"[cache] printed-dose exe reused ({CACHE_EXE})", flush=True)
                    shutil.copy2(CACHE_EXE, exe)
                else:
                    run([py, 'cards/compile_abilities.py'], ROOT, env, f"compile {dial['id']} dose={dose}")
                    run(['cargo', 'run', '--profile', 'arena', '--bin', 'bot_arena', '--',
                         'v15', 'v15', '1', dial['decks'][0], '--games', '1', '--seed', str(dial['seed']), '--jobs', '1'],
                        ENGINE, env, f"build {dial['id']} dose={dose}")
                    shutil.copy2(os.path.join(DOSE_TARGET.replace('/', '\\'), 'arena', 'bot_arena.exe'), exe)
                    if dose == printed_val and CACHE_OK and not os.path.exists(CACHE_EXE):
                        os.makedirs(os.path.dirname(CACHE_EXE), exist_ok=True)
                        shutil.copy2(exe, CACHE_EXE)
                        print(f"[cache] printed-dose exe stored ({CACHE_EXE})", flush=True)
                for cond, cenv in dial.get('conditions', {'base': {}}).items():
                    paths = []
                    for deck in dial['decks']:
                        tag = f"{dial['id']}_d{dose}_{deck}_{cond}"
                        audit = os.path.join(outdir, tag + '.jsonl')
                        cmd = [exe, 'v15', 'v15', '10', deck, '--games', str(dial.get('games', 12)),
                               '--seed', str(dial.get('seed', 213)), '--jobs', '8']
                        for k, v in cenv.items():
                            cmd += ['--env', f'{k}={v}']
                        cmd += ['--audit', audit, '--outcomes', os.path.join(outdir, tag + '.csv')]
                        r = subprocess.run(cmd, cwd=ENGINE, capture_output=True, text=True,
                                           encoding='utf-8', errors='replace')
                        print(f"  [{'OK' if r.returncode == 0 else 'FAIL'}] {tag} rc={r.returncode}", flush=True)
                        paths.append(audit)
                    results[dial['id']][(dose, cond)] = extract_metric(paths, dial['metric'])
    finally:
        for rel in FILES:
            if rel in absent:
                continue
            dst = os.path.join(ROOT, rel)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            shutil.copy2(backup_path(rel), dst)
        bad = [
            rel for rel, h in orig.items()
            if not os.path.exists(os.path.join(ROOT, rel))
            or sha(os.path.join(ROOT, rel)) != h
        ]
        ok = not bad
        print(f'\nRESTORED byte-exact: {ok}', flush=True)
        if bad:
            print(f'  MISMATCH: {bad}', flush=True)
            restore_failed = True
        else:
            restore_failed = False
    for did, table in results.items():
        print(f'\n--- {did} ---')
        dial = next(d for d in dials if d['id'] == did)
        for dose in dial['doses']:
            for cond in dial.get('conditions', {'base': {}}):
                c = table.get((dose, cond), {})
                parts = []
                for b in sorted(set(k[0] for k in c)):
                    t, s = c.get((b, 'take'), 0), c.get((b, 'skip'), 0)
                    parts.append(f"{b}: {t}/{t+s} ({t/(t+s):.1%})" if t + s else f"{b}: -")
                print(f"  dose={dose} cond={cond}: " + ' | '.join(parts))
    if restore_failed:
        # A failed restore is a data-integrity failure, not a note: the run's
        # measurements are meaningless if the tree was left mutated.
        sys.exit(1)

if __name__ == '__main__':
    main()
