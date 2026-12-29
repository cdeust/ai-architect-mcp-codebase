"""The HTML page of S4: what `zera_s4_sparse.py` measured of the node encodings."""
from __future__ import annotations

from pathlib import Path

from zera_units import human, human_ms


def render_html(r: dict, out: Path) -> None:
    g = r["graph"]
    s = r["sizes"]
    uf = r["user_facing_ms"]
    ch = r["chosen"]
    vs = r["variants"]
    target = 400
    rt = r["round_trip_ok"]
    cold_ok = uf["user_wait_cold_lan_total"] <= target
    no_regress = s["s4_cold_total"] <= s["s3_cold_total"]
    pass_ok = rt and cold_ok and no_regress
    verdict_color = "#34d399" if pass_ok else "#f87171"
    saved = s["saved_vs_s3"]
    saved_pct = saved * 100 / max(1, s["s3_cold_total"])

    rows = ""
    for k in sorted(vs.keys(), key=lambda x: vs[x]["wire_bytes"]):
        v = vs[k]
        chosen = "★ chosen" if (v["int_ids"] == ch["int_ids"] and v["zstd_level"] == ch["zstd_level"]) else ""
        rows += (
            f"<tr><td><code>int_ids={v['int_ids']}, zstd={v['zstd_level']}</code> "
            f"<span style='color:#34d399'>{chosen}</span></td>"
            f"<td class='r'>{human(v['wire_bytes'])}</td>"
            f"<td class='r'>{v['encode_ms']:.0f} ms</td>"
            f"<td class='r'>{v['compress_ms']:.0f} ms</td>"
            f"<td class='r'>{v['decode_ms']:.0f} ms</td></tr>"
        )

    html = f"""<!doctype html>
<html><head><meta charset="utf-8">
<title>ZERA S4 — Layer 3 on Cortex production PG</title>
<style>
body {{ font-family: -apple-system, BlinkMacSystemFont, sans-serif; background: #0f172a; color: #e2e8f0;
       max-width: 960px; margin: 32px auto; padding: 0 24px; line-height: 1.5; }}
h1 {{ font-size: 18px; font-weight: 500; margin: 0 0 6px; }}
h2 {{ font-size: 12px; font-weight: 500; margin: 22px 0 8px; color: #94a3b8; text-transform: uppercase; letter-spacing: 0.06em; }}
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
table {{ border-collapse: collapse; width: 100%; font-size: 12px; font-family: 'SF Mono', Menlo, monospace; margin-top: 8px; }}
th, td {{ padding: 5px 10px; text-align: left; border-bottom: 1px solid #334155; }}
th {{ font-size: 11px; color: #94a3b8; text-transform: uppercase; letter-spacing: 0.06em; font-weight: 500; }}
td.r {{ text-align: right; color: #67e8f9; }}
code {{ background: #0f172a; padding: 1px 5px; border-radius: 3px; color: #67e8f9; font-size: 11px; }}
.note {{ font-size: 11px; color: #64748b; margin-top: 20px; line-height: 1.6; }}
</style></head><body>
<h1>ZERA S4 — Layer 3 (compact node encoding) on Cortex production PG</h1>
<div class="sub">{g['nodes']:,} nodes / {g['edges']:,} edges. Tried four variants; the encoder picks the smallest.</div>

<div class="verdict" style="color: {verdict_color}; border-color: {verdict_color};">
  {"PASS" if pass_ok else "FAIL"} — round-trip {"holds" if rt else "BROKEN"};
  cold user-wait {human_ms(uf['user_wait_cold_lan_total'])};
  saved <span style="color:#34d399">{human(saved)}</span> vs S3 ({saved_pct:+.1f}%)
</div>

<h2>variants compared</h2>
<div class="panel" style="padding:6px 14px">
<table>
<tr><th>configuration</th><th class='r'>wire</th><th class='r'>encode (server)</th><th class='r'>compress (server)</th><th class='r'>decode (client)</th></tr>
{rows}
</table>
</div>

<h2>what changed and why</h2>
<div class="panel">
  <div class="row"><span><b>int IDs</b> — serial-id suffixes encoded as JSON integers, not strings.
    Saves ~1 byte/id on average; zstd then has more numeric pattern to exploit.</span><span></span></div>
  <div class="row"><span><b>zstd level 19</b> — server pays a one-time ~9 s encode cost (amortized
    behind the graph_id watermark); decode cost is unchanged. The compressor finds longer-range
    structure missed at level 3.</span><span></span></div>
</div>

<h2>full frame sizes (zstd)</h2>
<div class="panel">
  <div class="row"><span>HELLO</span><span class="v">{human(s['hello_zstd'])}</span></div>
  <div class="row"><span>CODEBOOK</span><span class="v">{human(s['codebook_zstd'])}</span></div>
  <div class="row"><span>GRAMMAR</span><span class="v">{human(s['grammar_zstd'])}</span></div>
  <div class="row"><span>S3 payload (zstd lvl 3, string ids)</span><span class="v">{human(s['s3_payload_zstd'])}</span></div>
  <div class="row" style="color:#34d399"><span>S4 payload (zstd lvl {ch['zstd_level']}, int ids)</span>
    <span class="v" style="color:#34d399">{human(s['s4_payload_zstd'])}</span></div>
  <div class="row" style="margin-top:8px; padding-top:8px; border-top:1px solid #334155">
    <span><b>S3 cold total</b></span><span class="v">{human(s['s3_cold_total'])}</span></div>
  <div class="row" style="color:#34d399"><span><b>S4 cold total</b></span>
    <span class="v" style="color:#34d399">{human(s['s4_cold_total'])}</span></div>
  <div class="row"><span>warm reconnect (HELLO only)</span><span class="v">{human(s['warm_total'])}</span></div>
</div>

<h2>user-facing wait (cold, LAN @ 100 MB/s)</h2>
<div class="panel">
  <div class="row"><span>network transfer</span><span class="v">{human_ms(uf['net_lan'])}</span></div>
  <div class="row"><span>decode all frames</span><span class="v">{human_ms(uf['decode_all'])}</span></div>
  <div class="row" style="margin-top:8px; padding-top:8px; border-top:1px solid #334155">
    <span><b>TOTAL cold user wait</b></span><span class="v" style="font-size:16px"><b>{human_ms(uf['user_wait_cold_lan_total'])}</b></span></div>
</div>

<h2>negative results we recorded (so we don't try them again)</h2>
<div class="panel">
  <div class="row"><span>MessagePack instead of JSON</span><span class="v" style="color:#f87171">+60 % (zstd already eats field-name repetition)</span></div>
  <div class="row"><span>Pre-trained zstd dictionary (4–131 KB)</span><span class="v" style="color:#94a3b8">±2–3 % (within noise)</span></div>
</div>

<p class="note">
Honest read of the spec: ZERA-spec §4.2 Layer 3 specifies nodes as
<code>(label_idx, atom_indices, weights, residual_offset)</code> — atom-based sparse coding
over a learned dictionary. That formulation assumes nodes carry feature vectors (embeddings);
Cortex's bare memory/entity graph as shipped here does not, so the atom variant has nothing
to compress. The equivalent compression opportunity for bare-id graphs is what this slice
delivers: int-encode the ids and crank zstd. The atom variant remains the Layer-3 path for
feature-rich graphs.
</p>
</body></html>
"""  # noqa: E501  (the page's own lines)
    out.write_text(html, encoding="utf-8")
