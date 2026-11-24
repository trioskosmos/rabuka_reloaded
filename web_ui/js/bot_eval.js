// Stockfish-style v15 Bot Eval overlay (read-only via GET /api/bot/eval).
(function () {
    let enabled = false;
    let timer = null;
    let inflight = false;

    function esc(s) {
        return String(s)
            .replace(/&/g, "&amp;")
            .replace(/</g, "&lt;")
            .replace(/>/g, "&gt;");
    }

    function render(data) {
        const barFill = document.getElementById("bot-eval-bar-fill");
        const barLabel = document.getElementById("bot-eval-bar-label");
        const summary = document.getElementById("bot-eval-summary");
        const list = document.getElementById("bot-eval-list");
        if (!barFill || !barLabel || !summary || !list) return;

        const p1 = Math.max(0, Math.min(100, Number(data.p1_win_pct || 50)));
        const p2 = 100 - p1;
        barFill.style.width = p1.toFixed(1) + "%";
        barLabel.textContent = `P1 ${p1.toFixed(1)}%  |  P2 ${p2.toFixed(1)}%`;
        summary.textContent = `${data.summary || ""}  [${data.phase || ""}]`;

        const cands = Array.isArray(data.candidates) ? data.candidates : [];
        if (cands.length === 0) {
            list.innerHTML = `<div style="color:#888;font-size:12px;padding:6px 2px;">No ranked moves in ${esc(data.phase || "this phase")}.</div>`;
            return;
        }
        list.innerHTML = cands.map((c, idx) => {
            const isBest = idx === 0;
            const bg = isBest ? "rgba(46, 204, 113, 0.16)" : "rgba(255,255,255,0.03)";
            const border = isBest ? "1px solid rgba(46, 204, 113, 0.45)" : "1px solid rgba(255,255,255,0.08)";
            const scoreStr = isBest
                ? `<span style="color:#2ecc71;font-weight:700;">BEST (${c.score >= 0 ? "+" : ""}${Number(c.score).toFixed(3)})</span>`
                : `<span style="color:#f39c12;">${Number(c.delta).toFixed(3)}</span> <span style="color:#888;">(${c.score >= 0 ? "+" : ""}${Number(c.score).toFixed(3)})</span>`;
            return `
                <div style="background:${bg};border:${border};border-radius:6px;padding:6px 8px;margin-bottom:5px;">
                    <div style="display:flex;justify-content:space-between;gap:8px;align-items:baseline;">
                        <span style="font-size:12px;font-weight:600;color:#eee;">#${c.rank} ${esc(c.label)}</span>
                        <span style="font-size:11px;white-space:nowrap;font-family:monospace;">${scoreStr}</span>
                    </div>
                    <div style="font-size:11px;color:#9aa7b8;font-family:monospace;margin-top:2px;">${esc(c.detail)}</div>
                </div>`;
        }).join("");
    }

    async function refresh() {
        if (!enabled || inflight) return;
        inflight = true;
        try {
            const resp = await fetch("/api/bot/eval", { cache: "no-store" });
            if (resp.ok) {
                const data = await resp.json();
                render(data);
            }
        } catch (_) {
            // Server busy or disconnected; next poll retries quietly.
        } finally {
            inflight = false;
        }
    }

    function setEnabled(next) {
        enabled = next;
        const panel = document.getElementById("bot-eval-panel");
        const btn = document.getElementById("bot-eval-btn");
        if (panel) panel.style.display = enabled ? "flex" : "none";
        if (btn) {
            btn.style.background = enabled ? "rgba(46, 204, 113, 0.25)" : "";
            btn.style.borderColor = enabled ? "#2ecc71" : "#2ecc71";
        }
        if (timer) {
            clearInterval(timer);
            timer = null;
        }
        if (enabled) {
            refresh();
            timer = setInterval(refresh, 900);
        }
    }

    window.addEventListener("DOMContentLoaded", () => {
        const btn = document.getElementById("bot-eval-btn");
        const closeBtn = document.getElementById("bot-eval-close");
        const refBtn = document.getElementById("bot-eval-refresh");
        if (btn) btn.addEventListener("click", () => setEnabled(!enabled));
        if (closeBtn) closeBtn.addEventListener("click", () => setEnabled(false));
        if (refBtn) refBtn.addEventListener("click", () => refresh());
    });
})();
