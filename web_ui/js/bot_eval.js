// Quackle-style v15 Coach & Blunder Review overlay (GET /api/bot/eval + /api/bot/review).
(function () {
    let enabled = false;
    let activeTab = "live"; // "live" | "review"
    let showAllCands = false;
    let mistakesOnly = false;
    let timer = null;
    let inflight = false;
    let lastReviewData = null;

    const GRADE_META = {
        Best:       { sym: "✓",  color: "#2ecc71", bg: "rgba(46,204,113,0.16)", border: "rgba(46,204,113,0.45)" },
        Good:       { sym: "○",  color: "#58d68d", bg: "rgba(88,214,141,0.12)", border: "rgba(88,214,141,0.35)" },
        Inaccuracy: { sym: "?!", color: "#f1c40f", bg: "rgba(241,196,15,0.14)", border: "rgba(241,196,15,0.45)" },
        Mistake:    { sym: "?",  color: "#e67e22", bg: "rgba(230,126,34,0.16)", border: "rgba(230,126,34,0.50)" },
        Blunder:    { sym: "??", color: "#e74c3c", bg: "rgba(231,76,60,0.18)",  border: "rgba(231,76,60,0.55)"  },
    };

    function esc(s) {
        return String(s ?? "")
            .replace(/&/g, "&amp;")
            .replace(/</g, "&lt;")
            .replace(/>/g, "&gt;");
    }

    function roomHeaders() {
        const rid = window.currentRoomId || sessionStorage.getItem("rabuka_room_id") || "";
        return rid ? { "X-Room-Id": rid } : {};
    }

    function renderCandidateCard(c, idx) {
        const isBest = idx === 0;
        const bg = isBest ? "rgba(46, 204, 113, 0.16)" : "rgba(255,255,255,0.035)";
        const border = isBest ? "1px solid rgba(46, 204, 113, 0.48)" : "1px solid rgba(255,255,255,0.08)";
        const wpDelta = Number(c.win_pct_delta || 0);
        const scoreStr = isBest
            ? `<span style="color:#2ecc71;font-weight:700;">BEST</span> <span style="color:#9aa7b8;">(${c.score >= 0 ? "+" : ""}${Number(c.score).toFixed(3)})</span>`
            : `<span style="color:${wpDelta <= -5 ? "#e74c3c" : "#f39c12"};font-weight:600;">${wpDelta.toFixed(1)}%</span> <span style="color:#888;">(${Number(c.delta).toFixed(3)})</span>`;
        const whyHtml = c.why
            ? `<div style="font-size:11px;color:${isBest ? "#a9dfbf" : "#9ec5fe"};margin-top:3px;">${esc(c.why)}</div>`
            : "";
        const detailHtml = c.detail
            ? `<div style="font-size:10px;color:#7f8fa4;font-family:monospace;margin-top:2px;">${esc(c.detail)}</div>`
            : "";
        return `
            <div style="background:${bg};border:${border};border-radius:6px;padding:6px 8px;margin-bottom:5px;">
                <div style="display:flex;justify-content:space-between;gap:8px;align-items:baseline;">
                    <span style="font-size:12px;font-weight:600;color:#eee;">#${c.rank} ${esc(c.label)}</span>
                    <span style="font-size:11px;white-space:nowrap;font-family:monospace;">${scoreStr}</span>
                </div>
                ${whyHtml}
                ${detailHtml}
            </div>`;
    }

    function renderLive(data) {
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
        const visible = showAllCands ? cands : cands.slice(0, 3);
        let html = visible.map((c, idx) => renderCandidateCard(c, idx)).join("");
        if (cands.length > 3) {
            html += `<button id="bot-eval-toggle-all" class="btn btn-sm" style="width:100%;padding:3px 6px;font-size:11px;border:1px solid #444;background:rgba(255,255,255,0.04);color:#bbb;border-radius:5px;cursor:pointer;">${showAllCands ? "Show Top 3" : `Show all ${cands.length} moves`}</button>`;
        }
        list.innerHTML = html;
        const toggleBtn = document.getElementById("bot-eval-toggle-all");
        if (toggleBtn) {
            toggleBtn.addEventListener("click", () => {
                showAllCands = !showAllCands;
                renderLive(data);
            });
        }
    }

    function renderLastMoveToast(review) {
        const box = document.getElementById("bot-eval-last-move");
        if (!box) return;
        const entries = Array.isArray(review?.entries) ? review.entries : [];
        if (entries.length === 0) {
            box.style.display = "none";
            return;
        }
        const last = entries[entries.length - 1];
        const gm = GRADE_META[last.grade] || GRADE_META.Good;
        box.style.display = "block";
        box.style.background = gm.bg;
        box.style.border = `1px solid ${gm.border}`;
        const lossStr = last.win_pct_loss >= 0.4 ? ` (−${Number(last.win_pct_loss).toFixed(1)}%)` : "";
        const betterLine = last.grade !== "Best"
            ? `<div style="color:#d6e4f0;margin-top:2px;">Bot preferred: <b>${esc(last.best_label)}</b></div>`
            : "";
        box.innerHTML = `
            <div style="display:flex;justify-content:space-between;align-items:center;">
                <span><b style="color:${gm.color};">${gm.sym} ${esc(last.grade)}</b>${lossStr} · T${last.turn} ${esc(last.phase)}</span>
                <span style="color:#9aa7b8;font-family:monospace;">#${last.move_no}</span>
            </div>
            <div style="color:#cfd8e3;margin-top:1px;">Played: ${esc(last.played_label)}</div>
            ${betterLine}`;
    }

    function renderWinGraph(entries) {
        if (!entries || entries.length < 2) {
            return `<div style="font-size:11px;color:#7f8fa4;text-align:center;padding:8px;border:1px dashed #333;border-radius:6px;">Play 2+ moves to plot the Win% graph.</div>`;
        }
        const w = 360, h = 64, pad = 6;
        const n = entries.length;
        const xAt = (i) => pad + (i / (n - 1)) * (w - 2 * pad);
        const yAt = (pct) => pad + (1 - Math.max(0, Math.min(100, pct)) / 100) * (h - 2 * pad);
        const pts = entries.map((e, i) => `${xAt(i).toFixed(1)},${yAt(e.p1_win_pct).toFixed(1)}`).join(" ");
        const dots = entries.map((e, i) => {
            if (e.grade !== "Blunder" && e.grade !== "Mistake") return "";
            const col = e.grade === "Blunder" ? "#e74c3c" : "#e67e22";
            return `<circle cx="${xAt(i).toFixed(1)}" cy="${yAt(e.p1_win_pct).toFixed(1)}" r="3.2" fill="${col}"><title>Move #${e.move_no} T${e.turn} ${esc(e.grade)}: ${esc(e.played_label)}</title></circle>`;
        }).join("");
        return `
            <svg viewBox="0 0 ${w} ${h}" style="width:100%;height:64px;background:rgba(255,255,255,0.03);border:1px solid rgba(255,255,255,0.08);border-radius:6px;display:block;">
                <line x1="${pad}" y1="${(h / 2).toFixed(1)}" x2="${w - pad}" y2="${(h / 2).toFixed(1)}" stroke="rgba(255,255,255,0.18)" stroke-dasharray="3,3" />
                <polyline fill="none" stroke="#2ecc71" stroke-width="1.8" points="${pts}" />
                ${dots}
            </svg>`;
    }

    function renderReview(review) {
        lastReviewData = review;
        const tabBtn = document.getElementById("bot-eval-tab-review");
        const header = document.getElementById("bot-eval-review-header");
        const graph = document.getElementById("bot-eval-review-graph");
        const list = document.getElementById("bot-eval-review-list");
        const entries = Array.isArray(review?.entries) ? review.entries : [];
        const c = review?.counts || { best: 0, good: 0, inaccuracy: 0, mistake: 0, blunder: 0 };

        if (tabBtn) tabBtn.textContent = `Review (${entries.length})`;
        renderLastMoveToast(review);
        if (!header || !graph || !list) return;

        const acc = Number(review?.accuracy_pct ?? 100).toFixed(1);
        header.innerHTML = `
            <div style="display:flex;justify-content:space-between;align-items:baseline;margin-bottom:5px;">
                <span style="font-size:13px;font-weight:700;color:#fff;">Accuracy: <span style="color:#2ecc71;">${acc}%</span></span>
                <span style="font-size:11px;color:#9aa7b8;font-family:monospace;">${entries.length} moves · avg −${Number(review?.mean_ev_loss || 0).toFixed(3)} EV</span>
            </div>
            <div style="display:flex;gap:4px;flex-wrap:wrap;font-size:10px;font-family:monospace;">
                <span style="padding:2px 6px;border-radius:4px;background:rgba(46,204,113,0.16);color:#2ecc71;">✓ Best ${c.best}</span>
                <span style="padding:2px 6px;border-radius:4px;background:rgba(88,214,141,0.12);color:#58d68d;">○ Good ${c.good}</span>
                <span style="padding:2px 6px;border-radius:4px;background:rgba(241,196,15,0.14);color:#f1c40f;">?! Inacc ${c.inaccuracy}</span>
                <span style="padding:2px 6px;border-radius:4px;background:rgba(230,126,34,0.16);color:#e67e22;">? Mistake ${c.mistake}</span>
                <span style="padding:2px 6px;border-radius:4px;background:rgba(231,76,60,0.18);color:#e74c3c;">?? Blunder ${c.blunder}</span>
            </div>`;

        graph.innerHTML = renderWinGraph(entries);

        const filtered = mistakesOnly
            ? entries.filter((e) => e.grade === "Inaccuracy" || e.grade === "Mistake" || e.grade === "Blunder")
            : entries;

        if (filtered.length === 0) {
            list.innerHTML = `<div style="color:#888;font-size:12px;padding:10px 2px;">${entries.length === 0 ? "Make moves in Main or Live-Set to record a review." : "No mistakes or blunders recorded!"}</div>`;
            return;
        }

        // Most recent moves first so the player sees their latest decision immediately
        list.innerHTML = filtered.slice().reverse().map((e) => {
            const gm = GRADE_META[e.grade] || GRADE_META.Good;
            const lossTxt = e.win_pct_loss >= 0.4 ? `−${Number(e.win_pct_loss).toFixed(1)}%` : "0.0%";
            const top3Html = (e.top3 || []).map((m, idx) => `
                <div style="font-size:11px;padding:3px 6px;margin-top:3px;border-radius:4px;background:${idx === 0 ? "rgba(46,204,113,0.12)" : "rgba(255,255,255,0.03)"};">
                    <div style="display:flex;justify-content:space-between;gap:6px;">
                        <span style="color:#eee;">#${m.rank} ${esc(m.label)}</span>
                        <span style="font-family:monospace;color:${idx === 0 ? "#2ecc71" : "#f39c12"};">${idx === 0 ? "BEST" : `${Number(m.win_pct_delta).toFixed(1)}%`}</span>
                    </div>
                    ${m.why ? `<div style="font-size:10px;color:#9ec5fe;">${esc(m.why)}</div>` : ""}
                </div>`).join("");

            return `
                <details style="background:${gm.bg};border:1px solid ${gm.border};border-radius:6px;padding:6px 8px;margin-bottom:5px;" ${e.grade === "Blunder" || e.grade === "Mistake" ? "open" : ""}>
                    <summary style="cursor:pointer;list-style:none;display:flex;justify-content:space-between;align-items:baseline;gap:6px;">
                        <span style="font-size:11px;font-weight:600;color:#eee;">
                            <span style="color:${gm.color};">${gm.sym}</span> T${e.turn} ${esc(e.phase)} · ${esc(e.played_label)}
                        </span>
                        <span style="font-size:10px;font-family:monospace;color:${gm.color};white-space:nowrap;">${lossTxt}</span>
                    </summary>
                    <div style="margin-top:5px;border-top:1px solid rgba(255,255,255,0.08);padding-top:4px;">
                        <div style="font-size:10px;color:#9aa7b8;margin-bottom:2px;">v15 Top-3 alternatives (P1 Win% was ${Number(e.p1_win_pct).toFixed(1)}%):</div>
                        ${top3Html}
                    </div>
                </details>`;
        }).join("");
    }

    function setTab(tab) {
        activeTab = tab;
        const liveView = document.getElementById("bot-eval-live-view");
        const reviewView = document.getElementById("bot-eval-review-view");
        const tabLive = document.getElementById("bot-eval-tab-live");
        const tabRev = document.getElementById("bot-eval-tab-review");
        if (liveView) liveView.style.display = tab === "live" ? "flex" : "none";
        if (reviewView) reviewView.style.display = tab === "review" ? "flex" : "none";
        if (tabLive) {
            tabLive.style.borderColor = tab === "live" ? "#2ecc71" : "#444";
            tabLive.style.background = tab === "live" ? "rgba(46,204,113,0.25)" : "transparent";
            tabLive.style.color = tab === "live" ? "#fff" : "#bbb";
        }
        if (tabRev) {
            tabRev.style.borderColor = tab === "review" ? "#2ecc71" : "#444";
            tabRev.style.background = tab === "review" ? "rgba(46,204,113,0.25)" : "transparent";
            tabRev.style.color = tab === "review" ? "#fff" : "#bbb";
        }
        if (tab === "review" && lastReviewData) {
            renderReview(lastReviewData);
        }
    }

    async function refresh() {
        if (!enabled || inflight) return;
        inflight = true;
        try {
            const headers = roomHeaders();
            const [evalResp, revResp] = await Promise.all([
                fetch("/api/bot/eval", { cache: "no-store", headers }),
                fetch("/api/bot/review", { cache: "no-store", headers }),
            ]);
            if (evalResp.ok) {
                renderLive(await evalResp.json());
            }
            if (revResp.ok) {
                renderReview(await revResp.json());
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
            btn.style.borderColor = "#2ecc71";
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
        const tabLive = document.getElementById("bot-eval-tab-live");
        const tabRev = document.getElementById("bot-eval-tab-review");
        const filterChk = document.getElementById("bot-eval-filter-mistakes");
        const clearBtn = document.getElementById("bot-eval-review-clear");

        if (btn) btn.addEventListener("click", () => setEnabled(!enabled));
        if (closeBtn) closeBtn.addEventListener("click", () => setEnabled(false));
        if (refBtn) refBtn.addEventListener("click", () => refresh());
        if (tabLive) tabLive.addEventListener("click", () => setTab("live"));
        if (tabRev) tabRev.addEventListener("click", () => setTab("review"));
        if (filterChk) {
            filterChk.addEventListener("change", () => {
                mistakesOnly = filterChk.checked;
                if (lastReviewData) renderReview(lastReviewData);
            });
        }
        if (clearBtn) {
            clearBtn.addEventListener("click", async () => {
                await fetch("/api/bot/review/clear", { method: "POST" }).catch(() => {});
                refresh();
            });
        }
    });
})();
