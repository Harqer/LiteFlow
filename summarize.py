#!/usr/bin/env python3
"""Summarize actual JSONL observations. No external dependencies."""
import argparse, json, math, re
from collections import defaultdict
from pathlib import Path

def quantile(values, q):
    v=sorted(x for x in values if x is not None and math.isfinite(x))
    if not v: return None
    p=(len(v)-1)*q; lo=int(p); hi=min(lo+1,len(v)-1)
    return v[lo]+(p-lo)*(v[hi]-v[lo])

def words(text): return re.findall(r"[a-z0-9]+(?:'[a-z0-9]+)?",text.lower())
def distance(ref,hyp):
    prev=list(range(len(hyp)+1))
    for i,a in enumerate(ref,1):
        cur=[i]
        for j,b in enumerate(hyp,1): cur.append(min(cur[-1]+1,prev[j]+1,prev[j-1]+(a!=b)))
        prev=cur
    return prev[-1]

def summarize(rows, refs):
    groups=defaultdict(list)
    for r in rows:
        if r.get('event')=='benchmark': groups[(r['paced'],r['threads'])].append(r)
    results=[]
    for (paced,threads),rs in sorted(groups.items(),reverse=True):
        valid=[r for r in rs if r.get('text','').strip() and r.get('decode_steps',0)>0]
        first=[r.get('first_partial_ms') for r in valid]
        final=[r['stop_to_raw_final_ms'] for r in valid]
        total_words=errors=0
        for r in rs:
            ref=refs.get(r['file'],refs.get(Path(r['file']).name))
            if ref is not None:
                rw=words(ref); total_words+=len(rw); errors+=distance(rw,words(r.get('text','')))
        def maxval(k): return max((r[k] for r in rs if r.get(k) is not None),default=None)
        results.append(dict(paced=paced,threads=threads,n=len(rs),valid=len(valid),first_p50=quantile(first,.5) if paced else None,first_p95=quantile(first,.95) if paced else None,final_p50=quantile(final,.5),final_p95=quantile(final,.95),rtf_p50=quantile([r.get('rtf_compute') for r in valid],.5),peak_rss_kib=maxval('peak_rss_kib'),cpu_core_pct_p50=quantile([100*r['process_cpu_ms']/r['session_wall_ms'] for r in valid if r['session_wall_ms']>0],.5),wer=errors/total_words if total_words else None))
    return results

def main():
    p=argparse.ArgumentParser(); p.add_argument('--references',type=Path); p.add_argument('files',nargs='+',type=Path); a=p.parse_args()
    refs=json.loads(a.references.read_text()) if a.references else {}
    rows=[]
    for f in a.files:
        for line in f.read_text().splitlines():
            if line.strip(): rows.append(json.loads(line))
    results=summarize(rows,refs)
    if not results: raise SystemExit('No benchmark observations')
    def fmt(v): return 'N/A' if v is None else f'{v:.2f}'
    for g in results:
        print(f"\n{'PACED' if g['paced'] else 'FAST'} | {g['threads']} thread(s) | valid {g['valid']}/{g['n']}")
        print(f"First partial p50/p95 (ms): {fmt(g['first_p50'])} / {fmt(g['first_p95'])}")
        print(f"Stop → raw final p50/p95 (ms): {fmt(g['final_p50'])} / {fmt(g['final_p95'])}")
        print(f"Compute RTF p50: {fmt(g['rtf_p50'])} | Peak process RAM (MiB): {fmt(g['peak_rss_kib']/1024 if g['peak_rss_kib'] is not None else None)}")
        print(f"CPU % of one logical core (p50): {fmt(g['cpu_core_pct_p50'])} | WER %: {fmt(g['wer']*100 if g['wer'] is not None else None)}")
        if g['valid'] != g['n']: print('WARNING: missing/empty transcriptions excluded from timing percentiles; count as failures.')
    if any(g['valid']!=g['n'] for g in results): raise SystemExit(2)
if __name__=='__main__': main()
