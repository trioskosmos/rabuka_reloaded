"""Log in to decklog once, in a browser window this script opens.

This is the only step that needs a human. Cookies lifted from disk do not work because
the decklog session lives in Chrome's memory, so the login has to happen in a real
browser window. It uses a dedicated profile directory, so it is independent of your
normal Chrome and keeps working even if your main browser is closed.

Run it, log in when the window appears, and it exits on its own. After that,
harvest_all.py needs nothing further from you.
"""

import json
import sys
from pathlib import Path

PROFILE = Path(__file__).resolve().parent / ".chrome-profile"
UA = ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
      "(KHTML, like Gecko) Chrome/153.0.0.0 Safari/537.36")


def main():
    from playwright.sync_api import sync_playwright
    PROFILE.mkdir(parents=True, exist_ok=True)
    print(f"profile: {PROFILE}")
    print("a Chrome window will open on the decklog search page")
    print("log in there (any login method). this script exits when it detects the session.\n")

    with sync_playwright() as pw:
        ctx = pw.chromium.launch_persistent_context(
            user_data_dir=str(PROFILE),
            headless=False, user_agent=UA,
            args=["--disable-blink-features=AutomationControlled", "--no-sandbox"],
        )
        # Single-window on purpose: a persistent context starts with a
        # default page, and every extra new_page() is another visible
        # window a human can log into while the driver's `page` stays
        # anonymous. One window, one page - the human logs in there, and
        # the probe runs on that same page whenever it is on the decklog
        # origin (mid-login it is off-origin and the probe just waits).
        page = ctx.new_page()
        for extra in list(ctx.pages):
            if extra is not page:
                try:
                    extra.close()
                except Exception:
                    pass
        page.goto("https://decklog.bushiroad.com/search?c=11",
                  wait_until="domcontentloaded", timeout=60000)
        # Functional fallback for the "is_logined" DOM check: /detail/{enc}
        # returns [] anonymously and the deck code once logged in, which is
        # exactly the capability harvest_all.py phase 1 needs. Borrow any
        # known enc from the existing search metadata.
        known_enc = None
        meta_path = Path(__file__).resolve().parent / "search_meta.jsonl"
        if meta_path.exists():
            for ln in meta_path.read_text(encoding="utf-8").splitlines()[:50]:
                try:
                    row = json.loads(ln)
                except json.JSONDecodeError:
                    continue
                if row.get("enc"):
                    known_enc = row["enc"]
                    break

        def detail_raw():
            # Fresh-enc probe: take enc[0] from this session's own search,
            # then /detail/ it (POST, credentials include, no body - the
            # proven browser-console shape). A stored enc from an old
            # harvest returns [] even fully logged in (measured), so it
            # must never be used as the login probe.
            if not page.url.startswith("https://decklog.bushiroad.com"):
                return None
            try:
                return page.evaluate(
                    """async () => {
                        const param = {content: '11', deck_param1: '', deck_param2: '',
                          keyword: '', keyword_or: '', keyword_not: '', user_title: '',
                          deckcode: '', exact_match: 0, search_main_deck: 0,
                          exclude_error: 1, order: 'date'};
                        const sr = await fetch(
                          'https://decklog.bushiroad.com/system/app/api/recipesearch/1',
                          {method: 'POST', credentials: 'include',
                           headers: {'Content-Type': 'application/json'},
                           body: JSON.stringify({param})});
                        const sj = await sr.json();
                        const enc = sj && sj.list && sj.list[0] && sj.list[0].enc;
                        if (!enc) return null;
                        const r = await fetch(
                          'https://decklog.bushiroad.com/system/app/api/detail/' + enc,
                          {method: 'POST', credentials: 'include'});
                        return await r.text();
                    }""",
                )
            except Exception:
                return None

        def detail_resolves(raw=None):
            if raw is None:
                raw = detail_raw()
            try:
                data = json.loads(raw) if raw else None
            except Exception:
                return False
            return isinstance(data, dict) and bool(data.get("deck_id"))

        try:
            print("waiting as long as it takes - log in whenever you are ready", flush=True)
            last_url = None
            for i in range(1800):
                page.wait_for_timeout(2000)
                try:
                    raw = detail_raw() if i % 3 == 2 else None
                    if page.url.startswith("https://decklog.bushiroad.com") and (
                            "is_logined" in page.content() or detail_resolves(raw)):
                        print("\nsession detected - closing the window", flush=True)
                        ctx.close()
                        return 0
                    if i % 15 == 14:
                        snippet = (raw or "")[:100].replace("\n", " ")
                        print(f"  [{(i + 1) * 2}s] url={page.url[:70]} detail={snippet!r}",
                              flush=True)
                    if page.url != last_url:
                        last_url = page.url
                        print(f"  url -> {page.url[:90]}", flush=True)
                except Exception:
                    pass
                if i % 30 == 29:
                    print(f"  still waiting ({(i + 1) * 2 // 60} min)", flush=True)
            print("still no login; leaving the window open anyway")
            return 1
        except KeyboardInterrupt:
            ctx.close()
            return 130


if __name__ == "__main__":
    sys.exit(main())