#!/usr/bin/env python3
"""Training dashboard: gate history + per-epoch training curves, as one HTML.

Dependency-free on purpose - the default python env has no matplotlib, and the
whole point is that this runs wherever the trainer runs. The SVG is emitted by
hand.

Inputs (all optional, read from --root):
  gates.csv        cycle,win,loss,draw,rate,steps,shaped,best_rate,mix
  metrics_N.csv    epoch,pg_loss,v_loss,entropy,approx_kl,clipfrac,grad_norm,...

    python tools/plot_dashboard.py
    python tools/plot_dashboard.py --root training/logs --out training/logs/dashboard.html
"""

import argparse
import csv
import glob
import os
import re

W, H = 880, 200
PL, PR, PT, PB = 58, 14, 14, 26


def fnum(v):
    try:
        return float(v)
    except (TypeError, ValueError):
        return None


def read_gates(path):
    rows = []
    if not os.path.exists(path):
        return rows
    with open(path, newline="", encoding="utf-8") as fh:
        for r in csv.DictReader(fh):
            c, rate = fnum(r.get("cycle")), fnum(r.get("rate"))
            if c is None or rate is None:
                continue
            rows.append(
                {
                    "cycle": int(c),
                    "rate": rate,
                    "shaped": fnum(r.get("shaped")) or 0.0,
                    "steps": fnum(r.get("steps")) or 0.0,
                    "mix": r.get("mix") or "",
                }
            )
    return rows


def read_metrics(root):
    rows = []
    for path in sorted(
        glob.glob(os.path.join(root, "metrics_*.csv")),
        key=lambda p: int(re.findall(r"\d+", os.path.basename(p))[-1]),
    ):
        cyc = int(re.findall(r"\d+", os.path.basename(path))[-1])
        with open(path, newline="", encoding="utf-8") as fh:
            for r in csv.DictReader(fh):
                ep = fnum(r.get("epoch"))
                if ep is None:
                    continue
                rows.append(
                    {
                        "x": cyc + ep / 10.0,
                        "pg": fnum(r.get("pg_loss")),
                        "v": fnum(r.get("v_loss")),
                        "ent": fnum(r.get("entropy")),
                        "kl": fnum(r.get("approx_kl")),
                        "gn": fnum(r.get("grad_norm")),
                        "cf": fnum(r.get("clipfrac")),
                    }
                )
    return rows


def chart(pts, colour, fmt="{:.3f}", zero=False, dashed=None):
    if not pts:
        return '<div class="empty">no data yet</div>'
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    if zero:
        y0, y1 = min(y0, 0.0), max(y1, 0.0)
    if y1 - y0 < 1e-9:
        y0, y1 = y0 - 0.5, y1 + 0.5
    pad = (y1 - y0) * 0.14
    y0, y1 = y0 - pad, y1 + pad
    if x1 - x0 < 1e-9:
        x0, x1 = x0 - 1.0, x1 + 1.0

    def sx(x):
        return PL + (x - x0) / (x1 - x0) * (W - PL - PR)

    def sy(y):
        return H - PB - (y - y0) / (y1 - y0) * (H - PT - PB)

    out = [f'<svg viewBox="0 0 {W} {H}" preserveAspectRatio="none">']
    for i in range(5):
        yv = y0 + (y1 - y0) * i / 4.0
        yy = sy(yv)
        out.append(
            f'<line x1="{PL}" y1="{yy:.1f}" x2="{W - PR}" y2="{yy:.1f}" class="grid"/>'
        )
        out.append(
            f'<text x="{PL - 7}" y="{yy + 3.5:.1f}" text-anchor="end" class="ax">{fmt.format(yv)}</text>'
        )
    if zero and y0 < 0 < y1:
        out.append(
            f'<line x1="{PL}" y1="{sy(0):.1f}" x2="{W - PR}" y2="{sy(0):.1f}" class="zero"/>'
        )
    out.append(
        '<polyline points="'
        + " ".join(f"{sx(x):.1f},{sy(y):.1f}" for x, y in pts)
        + f'" fill="none" stroke="{colour}" stroke-width="1.8"/>'
    )
    for x, y in pts:
        out.append(f'<circle cx="{sx(x):.1f}" cy="{sy(y):.1f}" r="2.2" fill="{colour}"/>')
    if dashed:
        out.append(
            '<polyline points="'
            + " ".join(f"{sx(x):.1f},{sy(y):.1f}" for x, y in dashed)
            + f'" fill="none" stroke="{colour}" stroke-width="1" stroke-dasharray="4 4" opacity="0.55"/>'
        )
    out.append(f'<text x="{PL}" y="{H - 7}" class="ax">{x0:g}</text>')
    out.append(
        f'<text x="{W - PR}" y="{H - 7}" text-anchor="end" class="ax">{x1:g}</text>'
    )
    out.append("</svg>")
    return "".join(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default="training/logs")
    ap.add_argument("--out", default=None)
    a = ap.parse_args()

    gates = read_gates(os.path.join(a.root, "gates.csv"))
    met = read_metrics(a.root)
    out_path = a.out or os.path.join(a.root, "dashboard.html")

    rate = [(g["cycle"], g["rate"] * 100.0) for g in gates]
    best, best_pts = 0.0, []
    for g in gates:
        best = max(best, g["rate"])
        best_pts.append((g["cycle"], best * 100.0))
    shaped = [(g["cycle"], g["shaped"]) for g in gates]
    steps = [(g["cycle"], g["steps"]) for g in gates]
    pg = [(m["x"], m["pg"]) for m in met if m["pg"] is not None]
    vl = [(m["x"], m["v"]) for m in met if m["v"] is not None]
    ent = [(m["x"], m["ent"]) for m in met if m["ent"] is not None]
    kl = [(m["x"], m["kl"]) for m in met if m["kl"] is not None]
    gn = [(m["x"], m["gn"]) for m in met if m["gn"] is not None]
    cf = [(m["x"], m["cf"]) for m in met if m["cf"] is not None]

    if gates:
        last = gates[-1]
        stats = (
            f'<div class="stats">'
            f'<div><b>{len(gates)}</b><span>gated cycles</span></div>'
            f'<div><b>{best * 100:.1f}%</b><span>best win rate</span></div>'
            f'<div><b>{last["rate"] * 100:.1f}%</b><span>latest</span></div>'
            f'<div><b>{last["shaped"]:+.3f}</b><span>board development</span></div>'
            f'<div><b>{len(met)}</b><span>epochs logged</span></div>'
            f"</div>"
        )
    else:
        stats = '<div class="empty">no gate rows yet</div>'

    html = f"""<!doctype html><meta charset="utf-8"><title>Rabuka PPO training</title>
<style>
 :root {{ color-scheme: dark }}
 body {{ background:#11141b; color:#e7eaf0; margin:0; padding:26px 28px 40px;
        font:14px/1.55 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif }}
 h1 {{ font-size:17px; font-weight:600; margin:0 0 3px }}
 .sub {{ color:#7f8798; font-size:12px; margin-bottom:20px }}
 .sub code {{ background:#1c2029; padding:1px 5px; border-radius:4px; font-size:11px }}
 .stats {{ display:flex; gap:30px; flex-wrap:wrap; margin-bottom:22px }}
 .stats div {{ display:flex; flex-direction:column }}
 .stats b {{ font-size:23px; font-weight:600; letter-spacing:-.01em }}
 .stats span {{ color:#7f8798; font-size:10px; text-transform:uppercase; letter-spacing:.06em; margin-top:2px }}
 .card {{ background:#161a22; border:1px solid #212734; border-radius:10px;
          padding:13px 15px 6px; margin-bottom:13px }}
 .card h2 {{ font-size:12.5px; font-weight:600; margin:0 }}
 .card p {{ color:#7f8798; font-size:11px; margin:2px 0 6px }}
 .grid2 {{ display:grid; grid-template-columns:1fr 1fr; gap:13px }}
 @media(max-width:780px) {{ .grid2 {{ grid-template-columns:1fr }} }}
 .empty {{ color:#5d6575; font-size:12px; padding:14px 0 }}
 svg {{ width:100%; height:{H}px; display:block }}
 .grid {{ stroke:#232a36; stroke-width:1 }}
 .zero {{ stroke:#3b4353; stroke-width:1; stroke-dasharray:4 4 }}
 .ax {{ fill:#7f8798; font-size:10px }}
</style>
<h1>Rabuka PPO — training dashboard</h1>
<div class="sub">regenerate with <code>python tools/plot_dashboard.py</code></div>
{stats}
<div class="card"><h2>Win rate vs opponent — the gate, 200 games</h2>
<p>Solid = each gated cycle. Dashed = best-so-far. A drop &gt;4pp restores best.bin.</p>
{chart(rate, "#4f9cf9", "{:.0f}", dashed=best_pts)}</div>
<div class="card"><h2>Board development — mean success-zone differential</h2>
<p>The objective the win rate is too coarse to resolve. 0 = even board, negative = losing the race.</p>
{chart(shaped, "#3ecf8e", "{:+.2f}", zero=True)}</div>
<div class="grid2">
<div class="card"><h2>Policy loss</h2><p>clipped surrogate, per epoch</p>{chart(pg, "#c792ea", "{:+.3f}", zero=True)}</div>
<div class="card"><h2>Value loss</h2><p>0.5 · max(MSE, clipped MSE)</p>{chart(vl, "#f0a35e", "{:.3f}")}</div>
<div class="card"><h2>Entropy</h2><p>higher = policy less deterministic</p>{chart(ent, "#4fd1c5", "{:.2f}")}</div>
<div class="card"><h2>Approx KL</h2><p>above 0.075 the epoch loop early-stops</p>{chart(kl, "#e05c5c", "{:.4f}")}</div>
<div class="card"><h2>Gradient norm</h2><p>before clipping</p>{chart(gn, "#9aa4b8", "{:.2f}")}</div>
<div class="card"><h2>Clip fraction</h2><p>share of ratios outside 1±0.2</p>{chart(cf, "#eab308", "{:.3f}")}</div>
</div>
<div class="card"><h2>Corpus size</h2><p>steps collected per cycle</p>{chart(steps, "#8b93a3", "{:.0f}")}</div>
"""
    with open(out_path, "w", encoding="utf-8") as fh:
        fh.write(html)
    print(f"wrote {out_path}  ({len(gates)} gate rows, {len(met)} epochs)")


if __name__ == "__main__":
    main()
