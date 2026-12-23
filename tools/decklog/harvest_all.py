"""One command, end to end: every Loveca deck from decklog.

    python tools/decklog/harvest_all.py

Phases, all automatic once `login.py` has been done once:

  1. codes   walk the search pages and resolve enc -> deck code in the logged-in
             browser. Saves codes.txt + search_meta.jsonl as it goes, and recycles the
             tab every RECYCLE_EVERY pages because Chrome's renderer runs out of sockets
             after a few thousand requests to one origin (net::ERR_INSUFFICIENT_RESOURCES).
  2. cards   fetch every deck's card list anonymously over plain HTTP with a thread
             pool. Writes raw/<code>.json (verbatim source) and html/<code>.html (the
             decklog DOM shape, so the web UI converter can paste it).
  3. verify  audit the harvest and print the headline numbers.

Every phase resumes. Re-running picks up where it stopped.
"""

import argparse
import importlib.util
import json
import random
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROFILE = HERE / ".chrome-profile"
CODES = HERE / "codes.txt"
META = HERE / "search_meta.jsonl"
RAW = HERE / "raw"
HTML = HERE / "html"
ANALYSIS = HERE / "analysis"

API = "https://decklog.bushiroad.com/system/app/api"
GAME = 11
UA = ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
      "(KHTML, like Gecko) Chrome/153.0.0.0 Safari/537.36")

RECYCLE_EVERY = 150
DETAIL_CONCURRENCY = 5
SEARCH_CONCURRENCY = 2
REQUEST_PAUSE_MS = 40


def load_sibling(name):
    spec = importlib.util.spec_from_file_location(name, HERE / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def build_param(keyword=""):
    return {"content": str(GAME), "deck_param1": "", "deck_param2": "",
            "keyword": keyword, "keyword_or": "", "keyword_not": "",
            "user_title": "", "deckcode": "", "exact_match": 0,
            "search_main_deck": 0, "exclude_error": 1, "order": "date"}


def read_done():
    codes, meta = [], {}
    if CODES.exists():
        codes = [l.strip() for l in CODES.read_text(encoding="utf-8").splitlines() if l.strip()]
    if META.exists():
        for l in META.read_text(encoding="utf-8").splitlines():
            if l.strip():
                try:
                    r = json.loads(l)
                    if r.get("code"):
                        meta[r["code"]] = r
                except json.JSONDecodeError:
                    pass
    return codes, meta


class Session:
    """Logged-in browser context, with automatic tab recycling.

    A fresh tab means a fresh renderer, which is the only reliable cure for
    ERR_INSUFFICIENT_RESOURCES. Recycling here is what makes an unattended run
    possible at all.
    """

    def __init__(self, pw, headed=False):
        self.pw = pw
        self.headed = headed
        self.ctx = None
        self.page = None
        self.reqs = 0
        # Playwright's sync API is not thread-safe: phase_codes resolves a
        # page's decks through a ThreadPoolExecutor sharing this one page.
        # Serialise the evaluate calls (detail latency is ~100ms, so the
        # pool gains nothing anyway) instead of racing the driver.
        import threading
        self._lock = threading.Lock()
        self.open_context()

    def _goto_search(self):
        # fetch() needs a decklog-origin page, and logged_in() inspects the
        # rendered DOM: an about:blank page satisfies neither. The explicit
        # user_agent matters just as much - Playwright's default headless UA
        # ("HeadlessChrome/...") gets a hard CloudFront 403 on the API.
        self.page.goto("https://decklog.bushiroad.com/search?c=11",
                       wait_until="domcontentloaded", timeout=60000)

    def open_context(self):
        self.close()
        self.ctx = self.pw.chromium.launch_persistent_context(
            user_data_dir=str(PROFILE), headless=not self.headed, user_agent=UA,
            args=["--disable-blink-features=AutomationControlled", "--no-sandbox"],
        )
        self.ctx.set_default_timeout(45000)
        self.page = self.ctx.new_page()
        # Headed persistent contexts start with a default page too; close
        # extras so there is exactly one visible window to log into.
        for extra in list(self.ctx.pages):
            if extra is not self.page:
                try:
                    extra.close()
                except Exception:
                    pass
        self._goto_search()

    def close(self):
        for closer in (self.ctx,):
            try:
                if closer:
                    closer.close()
            except Exception:
                pass
        self.ctx = None
        self.page = None

    def recycle(self):
        # Swap the tab, not the browser: the socket exhaustion is per-renderer, so a
        # fresh tab is the cure and it costs a fraction of relaunching the context.
        # If the whole context died, relaunch it - progress lives on disk, not in here.
        try:
            if self.page:
                self.page.close()
        except Exception:
            pass
        try:
            self.page = self.ctx.new_page()
            self._goto_search()
        except Exception:
            self.open_context()

    def post(self, path, body=None):
        with self._lock:
            return self._post_locked(path, body)

    def _post_locked(self, path, body=None):
        for attempt in range(3):
            try:
                res = self.page.evaluate(
                    """async ({path, body}) => {
                        const r = await fetch('https://decklog.bushiroad.com/system/app/api' + path, {
                            method: 'POST',
                            credentials: 'include',
                            headers: body ? {'Content-Type': 'application/json'} : {},
                            body: body ? JSON.stringify(body) : undefined,
                        });
                        const t = await r.text();
                        return t && t !== '[]' ? t : null;
                    }""",
                    {"path": path, "body": body},
                )
                self.reqs += 1
                if res:
                    return json.loads(res)
                return None
            except Exception:
                self.recycle()
                time.sleep(1.0 + attempt)
        return None

    def logged_in(self):
        try:
            if "is_logined" in self.page.content():
                return True
        except Exception:
            pass
        # Mid-login the page sits on the Bushiroad account origin. Probing
        # from there is useless (CORS) and destructive: post() recycles the
        # page on fetch errors, closing the human's login flow. Never touch
        # the page while it is off the decklog origin.
        try:
            if not self.page.url.startswith("https://decklog.bushiroad.com"):
                return False
        except Exception:
            return False
        # Functional probe with a FRESH enc from this session's own search:
        # /detail/{enc} returns [] anonymously and the deck dict once the
        # DeckLog session is established (after the /title auth exchange).
        # A stored enc from search_meta.jsonl is not a valid probe - old
        # decks return [] even fully logged in (measured 2026-12-15).
        try:
            probe = self.post("/recipesearch/1", {"param": build_param()})
            items = (probe or {}).get("list") or []
            if not items or not items[0].get("enc"):
                return False
            detail = self.post(f"/detail/{items[0]['enc']}")
        except Exception:
            return False
        return isinstance(detail, dict) and bool(detail.get("deck_id"))


def phase_codes(args):
    from concurrent.futures import ThreadPoolExecutor

    print("=" * 70)
    print("PHASE 1  codes  (logged-in browser)")
    print("=" * 70)

    codes, meta = read_done()
    print(f"resuming with {len(codes)} codes already harvested")

    if not PROFILE.exists():
        raise SystemExit("no profile: run login.py once first")

    from playwright.sync_api import sync_playwright
    with sync_playwright() as pw:
        s = Session(pw, headed=args.headed)
        if not s.logged_in():
            if not args.headed:
                raise SystemExit(
                    "not logged in. Run: python tools/decklog/login.py  (one time)")
            # Bushiroad's session cookie does not survive a browser restart
            # (measured: headed login detects, clean close, headless relaunch
            # is anonymous again), so login and code resolution must happen
            # in ONE browser session. In headed mode, wait in this window.
            print("not logged in - waiting for login in the open window "
                  "(up to 30 min)...", flush=True)
            for attempt in range(360):
                time.sleep(5)
                # DeckLog login IS Bushi-Navi SSO, two buttons deep:
                # decklog top-nav ブシナビログイン -> bushi-navi top ->
                # a.hll-login (ログイン, top-right; href only appears after
                # hydration, first click lands /home, second goes /login).
                # Press both automatically; with a remembered cookie the
                # round-trip completes alone, otherwise the human types
                # credentials on the form the clicks land on. Off-origin,
                # logged_in() leaves the page untouched until the flow
                # returns to decklog.
                try:
                    if attempt == 0 and s.page.url.startswith(
                            "https://decklog.bushiroad.com"):
                        s.page.locator(
                            "a.nav-link[href='https://www.bushi-navi.com']"
                        ).first.click(timeout=10000)
                        print("  pressed DeckLog Bushi-Navi login link", flush=True)
                    elif attempt % 6 == 0 \
                            and s.page.url.rstrip("/").endswith("/login"):
                        # Press the form's own ログイン submit button as soon
                        # as both fields hold values (autofill or typed).
                        filled = s.page.evaluate(
                            """() => {
                                const m = document.querySelector('#mail');
                                const p = document.querySelector('#pass');
                                return !!(m && p && m.value.length > 0 &&
                                          p.value.length > 0);
                            }""")
                        if filled:
                            s.page.locator("button.blue-btn-01").first.click(timeout=3000)
                            print("  pressed login submit button", flush=True)
                    elif attempt % 6 == 0 and "bushi-navi.com" in s.page.url \
                            and not s.page.url.rstrip("/").endswith("/login"):
                        # Never click on /login itself: that page holds the
                        # credential form, and re-clicking its header login
                        # link would reload it and wipe typed input.
                        # a.hll-login reads ログイン logged-out and ログアウト
                        # logged-in; clicking the latter logs the human out.
                        # Check the label first - if already logged in,
                        # return to DeckLog to mint the DeckLog session.
                        hll_text = s.page.evaluate(
                            """() => {
                                const el = [...document.querySelectorAll('a.hll-login')]
                                  .find(e => e.getBoundingClientRect().width > 0);
                                return el ? el.textContent.trim() : null;
                            }""")
                        if hll_text == "ログアウト":
                            # Logged in on Bushi-Navi (localStorage token).
                            # The DeckLog API session is minted by opening
                            # DeckLog via Bushi-Navi's header link (new tab
                            # at /title, whose deckrecipe_authkey + /auth/
                            # redirect establishes it) - a plain goto to
                            # DeckLog search skips that exchange and the
                            # API keeps returning [] (measured).
                            print("  Bushi-Navi logged in - opening DeckLog "
                                  "via header link", flush=True)
                            idx = s.page.evaluate(
                                """() => {
                                    const els = [...document.querySelectorAll(
                                        'header a, header button, nav a, nav button')]
                                      .filter(e => e.getBoundingClientRect().width > 0);
                                    return els.findIndex(
                                      e => (e.textContent || '').trim() === 'デッキログ');
                                }""")
                            if idx >= 0:
                                try:
                                    with s.ctx.expect_page(timeout=8000) as newp:
                                        s.page.locator(
                                            "header a, header button, nav a, nav button"
                                        ).filter(visible=True).nth(idx).click(timeout=10000)
                                    tp = newp.value
                                    tp.wait_for_load_state(
                                        "domcontentloaded", timeout=20000)
                                    tp.wait_for_timeout(5000)
                                    tp.close()
                                except Exception:
                                    pass
                            s.page.goto(
                                "https://decklog.bushiroad.com/search?c=11",
                                wait_until="domcontentloaded", timeout=60000)
                        elif hll_text == "ログイン":
                            s.page.locator("a.hll-login").first.click(timeout=3000)
                            print(f"  pressed Bushi-Navi login button "
                                  f"(url={s.page.url[:70]})", flush=True)
                except Exception:
                    pass
                if s.logged_in():
                    print("login detected - continuing in this session", flush=True)
                    break
                if attempt % 6 == 5:
                    print(f"  still waiting for login "
                          f"({(attempt + 1) * 5 // 60} min) "
                          f"url={s.page.url[:80]}", flush=True)
            else:
                raise SystemExit("login timed out after 30 min")

        probe = s.post(f"/recipesearch/1", {"param": build_param()})
        if not probe:
            raise SystemExit("search returned nothing; is the session valid?")
        total = probe.get("count") or 0
        pages = probe.get("page_count") or 0
        per_page = len(probe.get("list") or []) or 10
        print(f"{total:,} decks over {pages:,} pages ({per_page}/page)")

        have = set(codes)
        stop = args.max_codes or total
        # `build_param` orders by date (newest first), so page 1 is the newest
        # end of the site. The old formula started at len(have)/per_page,
        # i.e. the OLDEST end, and walked forward into already-known decks.
        start_page = 1
        print(f"starting from page {start_page} (newest first; already have "
              f"{len(have)} codes)")

        cf = CODES.open("a", encoding="utf-8")
        mf = META.open("a", encoding="utf-8")

        def resolve_page(items):
            # One evaluate for the whole page: 10 parallel fetches in the
            # browser. Serial per-item posts measured ~14s/page; pool
            # workers are impossible (Playwright greenlet thread affinity).
            encs = [it.get("enc") for it in items]
            s.reqs += len(encs)
            try:
                texts = s.page.evaluate(
                    """async (encs) => Promise.all(encs.map(async (enc) => {
                        try {
                          const r = await fetch(
                            'https://decklog.bushiroad.com/system/app/api/detail/' + enc,
                            {method: 'POST', credentials: 'include'});
                          return await r.text();
                        } catch (e) { return null; }
                    }))""",
                    encs)
            except Exception:
                texts = []
            out = []
            for item, text in zip(items, texts or []):
                code = None
                if text and text != "[]":
                    try:
                        code = (json.loads(text) or {}).get("deck_id")
                    except Exception:
                        code = None
                out.append((item, code, None))
            while len(out) < len(items):
                out.append((items[len(out)], None, None))
            return out

        page = start_page
        added = 0
        consecutive_known = 0
        try:
            while page <= pages and len(have) < stop:
                got = s.post(f"/recipesearch/{page}", {"param": build_param()})
                items = (got or {}).get("list") or []
                if not items:
                    page += 1
                    continue

                added_this_page = 0
                # Serial on this thread: Playwright's sync API has greenlet
                # thread affinity, so s.post from ThreadPoolExecutor workers
                # raises "Cannot switch to a different thread" (measured).
                # --detail-concurrency is therefore ignored for resolve.
                for item, code, _ in resolve_page(items):
                        if not code or code in have:
                            continue
                        have.add(code)
                        added += 1
                        added_this_page += 1
                        cf.write(code + "\n")
                        mf.write(json.dumps({
                            "code": code, "enc": item.get("enc"),
                            "title": item.get("title") or "",
                            "player_name": item.get("player_name") or "",
                            "publish_date": item.get("publish_date") or "",
                            "fav_count": item.get("fav_count") or 0,
                            "comment": item.get("comment") or "",
                            "regulation": item.get("deck_param1") or "",
                        }, ensure_ascii=False) + "\n")

                if page % 10 == 0:
                    cf.flush()
                    mf.flush()
                    rate = s.reqs / max(1, (page - start_page + 1))
                    print(f"  page {page}/{pages}  codes={len(have)} (+{added})  "
                          f"reqs={s.reqs}")

                # Stop after three consecutive all-known pages, but only
                # once this run has added something. All-known pages before
                # the first addition are the tail of a partial prior run
                # already appended to codes.txt - counting them stops a
                # resumed run at page 3 (measured). A fully caught-up
                # corpus never enters the loop (len(have) == total).
                if added_this_page > 0:
                    consecutive_known = 0
                elif added > 0:
                    consecutive_known += 1
                    if consecutive_known >= 3:
                        print(f"reached already-harvested region at page {page}; stopping")
                        break

                page += 1
                if page % RECYCLE_EVERY == 0:
                    s.recycle()
                    print(f"  recycled the tab at page {page} (fresh renderer)")
                    cf.flush()
                    mf.flush()
                time.sleep(args.pause)
        finally:
            cf.close()
            mf.close()

    print(f"phase 1 done: {len(have)} codes, {added} new")
    return len(have)


def phase_cards(args):
    from concurrent.futures import ThreadPoolExecutor, as_completed

    sl = load_sibling("scrape_decklog")
    codes, _ = read_done()
    codes = list(dict.fromkeys(codes))
    # Resume on the RECORDS actually written to decks.jsonl, not on raw files:
    # `pull` used to save the raw BEFORE deriving the record, so a failure in
    # record_from_raw left a raw behind and the code was skipped forever even
    # though decks.jsonl never got it. A raw without a record is now retried
    # (and reused instead of refetched).
    done = set()
    decks_jsonl = HERE / "decks.jsonl"
    if decks_jsonl.exists():
        with decks_jsonl.open(encoding="utf-8") as f:
            for line in f:
                try:
                    done.add(json.loads(line)["code"])
                except (ValueError, KeyError, TypeError):
                    continue
    todo = [c for c in codes if c not in done]
    print("=" * 70)
    print(f"PHASE 2  cards  ({len(todo)} to fetch, {len(done)} already held)")
    print("=" * 70)
    if not todo:
        print("nothing to do")
        return

    def pull(code):
        try:
            # Reuse a raw already on disk (a previous run saved it but failed
            # before the record): refetching it would be wasted network.
            raw_path = RAW / f"{code}.json"
            if raw_path.exists():
                data = json.loads(raw_path.read_text(encoding="utf-8"))
            else:
                data = sl.fetch_deck(code)
            # Derive FIRST: the raw/html saves are side effects, and doing them
            # before the record is what made a failed record unrecoverable.
            rec = sl.record_from_raw(data, code)
            sl.save_raw(RAW, code, data)
            sl.save_html(HTML, code, data)
            return code, rec, None
        except Exception as exc:
            return code, None, exc

    ok = fail = 0
    with CODES.open("a", encoding="utf-8"):
        pass
    jf = (HERE / "decks.jsonl").open("a", encoding="utf-8")
    tf = (HERE / "decks.txt").open("a", encoding="utf-8")
    try:
        with ThreadPoolExecutor(max_workers=args.workers) as pool:
            futures = [pool.submit(pull, c) for c in todo]
            for i, fut in enumerate(as_completed(futures), 1):
                code, rec, exc = fut.result()
                if exc is not None:
                    fail += 1
                    if fail <= 20:
                        print(f"  {code}: FAILED {exc}")
                    continue
                jf.write(json.dumps(rec, ensure_ascii=False) + "\n")
                tf.write(sl.deck_block(rec))
                ok += 1
                if i % 250 == 0:
                    jf.flush()
                    tf.flush()
                    print(f"  {i}/{len(todo)}  ok={ok} fail={fail}")
                time.sleep(args.card_delay + random.uniform(0, args.card_delay))
    finally:
        jf.close()
        tf.close()
    print(f"phase 2 done: ok={ok} fail={fail}")
    print(f"raw json : {RAW}")
    print(f"html     : {HTML}")


def phase_verify(args):
    sl = load_sibling("scrape_decklog")
    print("=" * 70)
    print("PHASE 3  verify")
    print("=" * 70)
    args.jsonl = str(HERE / "decks.jsonl")
    args.cards_db = "cards/cards.json"
    args.spot_check = args.spot_check
    args.seed = 0
    args.delay = 0.3
    args.allow_unknown = False
    args.regulation = "S"
    args.energy = 12
    sl.cmd_verify(args)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--skip-codes", action="store_true")
    ap.add_argument("--skip-cards", action="store_true")
    ap.add_argument("--headed", action="store_true",
                    help="open a visible window and wait for a human login in it "
                         "(the session cookie does not survive a restart)")
    ap.add_argument("--max-codes", type=int, default=0)
    ap.add_argument("--detail-concurrency", type=int, default=DETAIL_CONCURRENCY)
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument("--pause", type=float, default=0.04)
    ap.add_argument("--card-delay", type=float, default=0.05)
    ap.add_argument("--spot-check", type=int, default=15)
    args = ap.parse_args()

    if not args.skip_codes:
        phase_codes(args)
    if not args.skip_cards:
        phase_cards(args)
    phase_verify(args)
    print("\nall phases complete")


if __name__ == "__main__":
    sys.exit(main())