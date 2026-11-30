"""Summarize matched area-soak runs without treating fresh scenes as scanout FPS."""
import json,hashlib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2];OUT=ROOT/'output/town-expansion'
summary={}
keys=['active_frames','loop_fps','fresh_scene_fps','median_ms','p95_ms','max_ms','retained_frames','dropped_frames']
for name in ['before-native','before-current','after-first','after-clean-a','after-clean-b','after-final-a','after-final-b','town-review-occlusion']:
 path=OUT/name/'game-frame-timing.json'
 if path.exists():
  d=json.loads(path.read_text());summary[name]={key:d[key] for key in keys}
  for filename in ['interactive-WebGPU.json','performance.json']:
   p=OUT/name/filename
   if p.exists():
    v=json.loads(p.read_text())
    if filename=='performance.json':summary[name]['audio']=v.get('audio')
files=['target/release/wormwood','Theatre/Plan.rs','Theatre/Waterpark.rs','BaseSystem/LayerFour/TheatreAppearance.rs','BaseSystem/LayerFour/AppearanceSystem.rs','BaseSystem/LayerTwo/TheatreSystem.rs','Host/Host.rs','Procedures/Assets/Town/plan.json','Procedures/Assets/Town/civic.json','Procedures/Assets/Town/marsh.json','Procedures/Assets/Waterpark/waterpark.json','Procedures/Assets/Waterpark/tube.json']
summary['candidate_sha256']={p:hashlib.sha256((ROOT/p).read_bytes()).hexdigest() for p in files}
summary['method']='macOS native WebGPU, 1280x960 captures, 1200-frame area-soak, fixed 1/60 diagnostic dt, all normal audio/world/water work enabled. Town review is separate, uses noon, and is not the matched baseline.'
summary['limits']='Loop throughput and fresh-scene delivery are not physical scanout FPS. Single-lap runs do not establish long-session stability or audio glitch freedom. before-native overlapped an initial release build; before-current is the clean pre-asset-expansion baseline. after-first overlapped test compilation and is diagnostic only. after-clean-a/b precede the final auditorium occlusion improvement; after-final-a/b use the released candidate.'
(OUT/'comparison.json').write_text(json.dumps(summary,indent=2)+'\n')
rows=['Town expansion native flight measurements','',summary['method'],'','Run                         loop FPS  fresh scenes/s  median ms  p95 ms  worst ms']
for name,d in summary.items():
 if isinstance(d,dict) and 'loop_fps'in d:rows.append(f'{name:27} {d["loop_fps"]:8.2f} {d["fresh_scene_fps"]:15.2f} {d["median_ms"]:10.2f} {d["p95_ms"]:7.2f} {d["max_ms"]:9.2f}')
rows+=['',summary['limits']]
(OUT/'RESULTS.txt').write_text('\n'.join(rows)+'\n')
print('\n'.join(rows))
