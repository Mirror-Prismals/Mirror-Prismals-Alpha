#!/usr/bin/env python3
"""Check authored/package ownership and the exported backroom entry clearance."""
import argparse
import json
import math
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT.parent / 'Prismals' / 'Assets'
BACKROOM_MIP_WIDTHS = tuple(1 << level for level in range(9, -1, -1))
BACKROOM_MATERIAL_BYTES = 8 * sum(width * width * 4 for width in BACKROOM_MIP_WIDTHS)

def validate(base, mod):
    for directory in ['Nightworld', 'Player']:
        assert not (base/'Procedures/Assets'/directory).exists(), f'{directory} leaked into base Mirror'
        assert (mod/'Procedures/Assets'/directory).is_dir(), f'Prismals missing {directory}'
    base_scene = json.loads((base/'Procedures/Title/scene.json').read_text())
    scene = json.loads((mod/'Procedures/Title/scene.json').read_text())
    assert base_scene['space'] == 'theatre'
    assert 'scope_paths' not in base_scene
    assert scene['space'] == 'nightworld' and scene['location'] == 'backrooms'
    assert len(scene['scope_paths']) == 8
    for assets, config in [(base, base_scene), (mod, scene)]:
        for song in config['music']:
            relative = Path(song)
            assert not relative.is_absolute() and '..' not in relative.parts
            assert (assets/relative).is_file(), f'Missing local title song: {song}'
    assert base_scene['music'] != scene['music']
    site = json.loads((mod/'Procedures/Assets/Nightworld/site.json').read_text())
    assert 'backrooms.json' in site['interiors']
    rooms = json.loads((mod/'Procedures/Assets/Nightworld/backrooms.json').read_text())
    atlas = mod/'Procedures/Assets/Nightworld'/rooms['material_atlas']
    assert atlas.stat().st_size == BACKROOM_MATERIAL_BYTES, 'Expected eight complete 512x512 through 1x1 RGBA mip chains'
    surfaces = rooms['night_surfaces']
    gains = rooms['night_surface_gains']
    assert len(surfaces) == len(gains) == len(rooms['night'])
    assert {316,317,318,319}.issubset({s[2] for s in surfaces})
    assert all(len(s)==3 and all(math.isfinite(x) for x in s) for s in surfaces)
    assert all(math.isfinite(g) and 0 <= g <= 4 for g in gains)
    assert all(len({s[2] for s in surfaces[i:i+3]})==1 for i in range(0,len(surfaces),3))
    wall_u = [s[0] for s in surfaces if s[2]==317]
    assert max(wall_u)-min(wall_u) > 9, 'Wallpaper should tile by metres, not stretch per wall'
    assert len(site['night'])+len(rooms['night']) <= 180000
    assert len(site['collision_night'])+len(rooms['collision_night']) <= 60000
    lo, hi = rooms['bounds']
    assert all(lo[i] < scene['position'][i] < hi[i] for i in range(3))
    # A centred 2 m walkway enters through X=12. Check both halves at torso
    # height against exported solid boxes, rather than just counting door names.
    for z in [-.9, -.5, 0., .5, .9]:
        p = [12., -92.9, z]
        assert not any(all(b['min'][i] < p[i] < b['max'][i] for i in range(3)) for b in rooms['boxes']), f'Blocked entrance at {p}'

class BoundaryTests(unittest.TestCase):
    def test_prismals_owns_backrooms_avatar_and_title_variant(self):
        validate(ROOT, SOURCE)

if __name__ == '__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--packaged', type=Path)
    args=parser.parse_args()
    if args.packaged:
        validate(args.packaged/'Mirror.app/Contents/Resources/EngineAssets', args.packaged/'Mirror Mod Packages/prismals/Assets')
        print('Packaged base/Prismals asset boundary: PASS')
    else:
        unittest.main(argv=[__file__])
