"""The HTML page of S3: what `zera_s3_grammar.py` measured of the grammar layer."""
from __future__ import annotations

from pathlib import Path

from zera_units import human, human_ms


def render_html(r: dict, out: Path) -> None:
    g = r["graph"]
    gr = r["grammar"]
    s = r["sizes"]
    uf = r["user_facing_ms"]
    sa = r["server_amortized_ms"]

    target = 400
    rt = gr["round_trip_ok"]
    cold_ok = uf["user_wait_cold_lan_total"] <= target
    no_regress = s["s3_cold_total"] <= s["s2_cold_total"]
    pass_ok = rt and cold_ok and no_regress
    verdict_color = "#34d399" if pass_ok else "#f87171"
    grammar_active = gr["grammar_helps_this_domain"]

    base_w = 100.0
    s2_w = s["s2_cold_total"] / s["baseline_raw"] * 100
    s3_w = s["s3_cold_total"] / s["baseline_raw"] * 100
    s3_with_w = s.get("s3_with_grammar", s["s3_cold_total"]) / s["baseline_raw"] * 100
    zstd_w = s["baseline_zstd"] / s["baseline_raw"] * 100

    # per-kind table
    rows = []
    for kind, breakdown in gr["by_kind"].items():
        total = breakdown["total"]
        base = breakdown["base"]
        derived = breakdown["derived"]
        pct = derived * 100 / max(1, total)
        rows.append(
            f"<tr><td><code>{kind}</code></td>"
            f"<td class='r'>{total:,}</td>"
            f"<td class='r'>{base:,}</td>"
            f"<td class='r'>{derived:,}</td>"
            f"<td class='r' style='color:{'#34d399' if pct > 0 else '#64748b'}'>{pct:.1f}%</td>"
            f"</tr>"
        )
    rows_html = "".join(rows)

    # Two numbers worth showing:
    # (a) what the grammar layer WOULD have cost if shipped unconditionally
    # (b) what the adaptive encoder actually ships (= min(S2, S2+grammar))
    grammar_would_save = s["s2_cold_total"] - s.get("s3_with_grammar", s["s3_cold_total"])
    grammar_would_label = ("would save" if grammar_would_save > 0
                           else "would cost" if grammar_would_save < 0
                           else "neutral")
    grammar_would_color = "#34d399" if grammar_would_save > 0 else "#f87171"
    grammar_would_str = ("+" if grammar_would_save >= 0 else "−") + human(abs(grammar_would_save))

    actual_delta = s["s2_cold_total"] - s["s3_cold_total"]   # ≥ 0 by adaptive choice
    actual_str = "+" + human(actual_delta)

    html = f"""<!doctype html>
<html><head><meta charset="utf-8">
<title>ZERA S3 — Layer 2 GRAMMAR on Cortex production PG</title>
<style>
body {{ font-family: -apple-system, BlinkMacSystemFont, sans-serif; background: #0f172a; color: #e2e8f0;
       max-width: 960px; margin: 32px auto; padding: 0 24px; line-height: 1.5; }}
h1 {{ font-size: 18px; font-weight: 500; margin: 0 0 6px; }}
h2 {{ font-size: 12px; font-weight: 500; margin: 22px 0 8px; color: #94a3b8;
      text-transform: uppercase; letter-spacing: 0.06em; }}
.sub {{ font-size: 12px; color: #94a3b8; margin-bottom: 16px; }}
.panel {{ background: #1e293b; border: 1px solid #334155; border-radius: 6px; padding: 14px 16px; }}
.verdict {{ font-family: 'SF Mono', Menlo, monospace; font-size: 22px; padding: 14px 16px; border-radius: 6px;
           background: #1e293b; border: 1px solid; line-height: 1.3; }}
.row {{ display: flex; justify-content: space-between; margin: 4px 0; font-size: 13px; }}
.row .v {{ font-family: 'SF Mono', Menlo, monospace; color: #67e8f9; }}
.grid3 {{ display: grid; grid-template-columns: 1fr 1fr 1fr; gap: 10px; margin: 12px 0; }}
.stat {{ background: #1e293b; border: 1px solid #334155; border-radius: 6px; padding: 10px 14px; }}
.stat .label {{ font-size: 11px; color: #94a3b8; text-transform: uppercase; letter-spacing: 0.06em; }}
.stat .val {{ font-family: 'SF Mono', Menlo, monospace; font-size: 22px; color: #67e8f9; margin-top: 4px; }}
.bar-row {{ margin: 8px 0; font-size: 12px; }}
.bar-row .lbl {{ display: inline-block; width: 220px; color: #cbd5e1; }}
.bar {{ display: inline-block; height: 16px; vertical-align: middle; border-radius: 3px; position: relative; }}
.b-raw  {{ background: linear-gradient(90deg, #f43f5e, #ef4444); }}
.b-zstd {{ background: linear-gradient(90deg, #f59e0b, #fb923c); }}
.b-s2   {{ background: linear-gradient(90deg, #10b981, #22d3ee); }}
.b-s3   {{ background: linear-gradient(90deg, #22d3ee, #818cf8); }}
.bar .sz {{ position: absolute; right: -120px; top: 0; font-family: 'SF Mono', Menlo, monospace; color: #67e8f9; }}
table {{ border-collapse: collapse; width: 100%; font-size: 12px; font-family: 'SF Mono', Menlo, monospace; margin-top: 8px; }}
th, td {{ padding: 5px 10px; text-align: left; border-bottom: 1px solid #334155; }}
th {{ font-size: 11px; color: #94a3b8; text-transform: uppercase; letter-spacing: 0.06em; font-weight: 500; }}
td.r {{ text-align: right; color: #67e8f9; }}
code {{ background: #0f172a; padding: 1px 5px; border-radius: 3px; color: #67e8f9; font-size: 11px; }}
.note {{ font-size: 11px; color: #64748b; margin-top: 20px; line-height: 1.6; }}
</style></head><body>
<h1>ZERA S3 — Layer 2 GRAMMAR on Cortex production PG</h1>
<div class="sub">{g['nodes']:,} nodes / {g['edges']:,} edges. Grammar = 1 rule (SymmetricClosure on
<code>co_occurrence</code> + <code>correlates_with</code>). Round-trip invariant: split → derive → reconstitute ≡ original.</div>

<div class="verdict" style="color: {verdict_color}; border-color: {verdict_color};">
  {"PASS" if pass_ok else "FAIL"} —
  round-trip {"holds" if rt else "BROKEN"};
  cold user-wait {human_ms(uf['user_wait_cold_lan_total'])};
  Layer 2 {"<b>ACTIVE</b>" if grammar_active else "<b>ADAPTIVELY SKIPPED</b>"}
  ({grammar_would_label} <span style="color:{grammar_would_color}">{grammar_would_str}</span> on this graph)
</div>

<h2>derivation by edge kind</h2>
<div class="panel" style="padding:6px 14px">
<table>
<tr><th>kind</th><th class='r'>total</th><th class='r'>base (shipped)</th><th class='r'>derivable</th><th class='r'>derivation %</th></tr>
{rows_html}
</table>
</div>

<h2>wire size — S2 vs S3 with/without grammar (zstd)</h2>
<div class="panel">
<div class="bar-row"><span class="lbl">raw JSON baseline</span>
  <span class="bar b-raw" style="width:600px"><span class="sz">{human(s['baseline_raw'])}</span></span></div>
<div class="bar-row"><span class="lbl">zstd(JSON) common baseline</span>
  <span class="bar b-zstd" style="width:{600*zstd_w/base_w:.4f}px"><span class="sz">{human(s['baseline_zstd'])}</span></span></div>
<div class="bar-row"><span class="lbl">S2 cold (no grammar)</span>
  <span class="bar b-s2" style="width:{600*s2_w/base_w:.4f}px"><span class="sz">{human(s['s2_cold_total'])}</span></span></div>
<div class="bar-row"><span class="lbl">S3 cold WITH grammar (counterfactual)</span>
  <span class="bar b-s3" style="width:{600*s3_with_w/base_w:.4f}px"><span class="sz">{human(s.get('s3_with_grammar', s['s3_cold_total']))}</span></span></div>
<div class="bar-row"><span class="lbl">S3 cold AS SHIPPED (adaptive)</span>
  <span class="bar b-s3" style="width:{600*s3_w/base_w:.4f}px; background:linear-gradient(90deg,#10b981,#34d399)"><span class="sz">{human(s['s3_cold_total'])}</span></span></div>
</div>

<div class="grid3" style="margin-top:14px">
  <div class="stat"><div class="label">edges derivable</div><div class="val">{gr['derivable_edges']:,}</div></div>
  <div class="stat"><div class="label">derivation rate</div><div class="val">{gr['derivation_rate']*100:.2f}%</div></div>
  <div class="stat"><div class="label">grammar layer</div>
       <div class="val" style="color:{'#34d399' if grammar_active else '#94a3b8'};font-size:14px;padding-top:8px">
         {'SHIPPED (saves bytes)' if grammar_active else 'SKIPPED (no win on this graph)'}</div></div>
</div>

<h2>user-facing wait (cold, LAN @ 100 MB/s)</h2>
<div class="panel">
  <div class="row"><span>network transfer</span><span class="v">{human_ms(uf['net_cold_lan'])}</span></div>
  <div class="row"><span>decode all frames</span><span class="v">{human_ms(uf['decode_all'])}</span></div>
  <div class="row" style="margin-top:8px; padding-top:8px; border-top:1px solid #334155">
    <span><b>TOTAL cold user wait</b></span><span class="v" style="font-size:16px"><b>{human_ms(uf['user_wait_cold_lan_total'])}</b></span></div>
</div>

<h2>server-amortized</h2>
<div class="panel">
  <div class="row"><span>read graph from PG</span><span class="v">{human_ms(sa['pg_read'])}</span></div>
  <div class="row"><span>grammar split</span><span class="v">{human_ms(sa['grammar_split'])}</span></div>
  <div class="row"><span>round-trip verification</span><span class="v">{human_ms(sa['grammar_derive_check'])}</span></div>
</div>

<p class="note">
<b>Honest finding:</b> the spec's "95 % derivation rate" was calibrated to <em>codebase</em>
graphs where rules like <code>SYMBOL(s) ∧ s.path = f.path → DEFINED_IN(s, f)</code>
cleanly recover most edges. Cortex's <em>memory</em> graph is mostly statistical — <code>co_occurrence</code> is
weight-thresholded over memory-text co-mentions, not a strict relational join — so strict derivation
only finds the symmetric duplicates ({gr['derivation_rate']*100:.1f}% of edges here). The grammar
mechanism itself is reusable: dropping additional rules for codebase-domain graphs (the original
target of the spec's claim) lands without further protocol changes.<br><br>
Larger wins for memory graphs come from the next layers: <b>S4 (SPARSE)</b> encodes nodes as
sparse-dict codes, and <b>S5 (EIGEN)</b> represents edges as low-rank operator factors — both
exploit statistical structure the grammar can't.
</p>
</body></html>
"""
    out.write_text(html, encoding="utf-8")
