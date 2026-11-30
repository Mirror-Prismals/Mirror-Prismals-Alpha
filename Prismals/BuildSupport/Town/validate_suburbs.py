"""Validate shipped suburb geometry, pedestrian gaps and connected road graph."""
import json
import math
from pathlib import Path

root = Path(__file__).resolve().parents[2]
data = json.loads((root / 'Procedures/Assets/Town/plan.json').read_text())
sites, nodes, roads = data['sites'], data['nodes'], data['roads']
assert len(sites) == 62 and len(sites) <= 64
assert len(roads) < 128
homes = [s for s in sites if ' / ' in s['name']]
assert len(homes) == 54
assert {'Wren Play Green', 'Linden Common', 'Meadow Play Green', 'Orchard Square'} <= {s['name'] for s in sites}
seen = {'park'}
while True:
    before = len(seen)
    for road in roads:
        assert road['from'] in nodes and road['to'] in nodes
        assert 4 <= road['width'] <= 16
        if road['from'] in seen or road['to'] in seen:
            seen.update((road['from'], road['to']))
    if len(seen) == before:
        break
assert seen == set(nodes)
for p in nodes.values():
    assert all(math.isfinite(v) and abs(v) <= 1400 for v in p)
for site in sites:
    assert len(site['vertices']) % 3 == 0 and len(site['vertices']) <= 90000
    assert len(site['solids']) < 2048
    assert all(len(v) == 7 and all(math.isfinite(n) for n in v) for v in site['vertices'])
    assert all(0 < n <= 300 for n in site['size'])
    for solid in site['solids']:
        assert all(0 < n <= 300 for n in solid['size'])
# Straight greenways thread the eight-metre gaps between lots, not houses.
for road in roads:
    if road['name'] != 'Pedestrian greenway':
        continue
    a, b = nodes[road['from']], nodes[road['to']]
    assert a[0] == b[0]
    for home in homes:
        x, _, z = home['center']
        half_x, half_z = (v / 2 for v in home['size'])
        intersects_z = max(min(a[1], b[1]), z-half_z) < min(max(a[1], b[1]), z+half_z)
        assert not (intersects_z and abs(a[0]-x) < half_x+road['width']/2), home['name']
# Foundation footprints must not overlap other parcels.
for i, a in enumerate(sites):
    for b in sites[i+1:]:
        dx = abs(a['center'][0]-b['center'][0])
        dz = abs(a['center'][2]-b['center'][2])
        assert dx >= (a['size'][0]+b['size'][0])/2 or dz >= (a['size'][1]+b['size'][1])/2, (a['name'], b['name'])
print(f"Validated {len(homes)} homes, {len(sites)} sites, {len(roads)} connected road/walk segments; {sum(len(s['vertices'])//3 for s in sites)} authored triangles.")
