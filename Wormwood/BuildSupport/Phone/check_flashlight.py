"""Check captures from --check-flashlight, using only the standard library."""
import json
import sys
from pathlib import Path


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_frame(path):
    with path.open('rb') as source:
        require(source.readline().strip() == b'P6', f'Expected RGB capture in {path}')
        width, height = map(int, source.readline().split())
        require(source.readline().strip() == b'255', f'Expected 8-bit capture in {path}')
        rgb = source.read()
    require(len(rgb) == width * height * 3, f'Incomplete capture in {path}')
    # Sample the same screen locations across backend sizes. Wide margins
    # allow for MSAA and the different output transforms on native devices.
    return [sum(rgb[offset:offset+3])
            for y in range(96) for x in range(128)
            for offset in [3 * ((y * height // 96) * width + x * width // 128)]]


def check(root):
    report = json.loads((root / 'report.json').read_text())
    counts = {row['name']: row['original_triangles'] for row in report}

    def change(on, off):
        require(counts[on] == counts[off], f'{on} changed scene geometry')
        a, b = (read_frame(root / f'{name}.ppm') for name in (on, off))
        return [after - before for after, before in zip(a, b)]

    require(not any(change('off-again', 'off')), 'Lamp still visible after switching off')
    level = change('aim-level', 'off')
    down = change('aim-down', 'off')
    blocked = change('partial-shadow', 'off')
    require(sum(abs(x - y) for x, y in zip(level, down)) > len(level) * 4,
            'Pitch change did not move the beam across the wall and floor')
    # The blocker is only on the left. Avoid the filtered shadow edge.
    left = range(0, 40)
    right = range(64, 96)
    def energy(frame, columns):
        return sum(v for i, v in enumerate(frame) if i % 128 in columns)
    require(energy(blocked, left) < 0.5 * energy(level, left),
            'Left side of beam passed through the blocker')
    require(energy(blocked, right) > 0.95 * energy(level, right) > 0,
            'Blocker darkened the unobstructed side')
    for name in ('theatre', 'stage', 'grass'):
        delta = change(name + '-on', name + '-off')
        # The grass fixture contains gaps between blades. Require coverage
        # across the beam, so a handful of bright blades cannot pass.
        coverage = [sum(v > 24 for i, v in enumerate(delta) if i % 128 // 16 == col)
                    for col in range(2, 6)]
        require(min(coverage) > 100, f'{name} beam coverage failed in center strips {coverage}')
        print(f'{root.name} {name} illuminated samples per center strip {coverage}')


if __name__ == '__main__':
    if len(sys.argv) < 2:
        sys.exit('Usage: check_flashlight.py CAPTURE_DIRECTORY ...')
    for directory in sys.argv[1:]:
        check(Path(directory))
