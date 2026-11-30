"""Convert the authored Backrooms material masters with Blender, offline only.

Blender performs all image resizing and PNG encoding.  The small PNG reader
below only serializes those exported bytes into the renderer's RGBA8 bank; it
does not synthesize, repaint, sharpen, recolor or resample image content.
"""
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import struct
import zlib

import bpy


SIZE = 512
LEVELS = tuple(SIZE >> level for level in range(10))
LAYERS = 8
BANK_BYTES = sum(size * size * 4 for size in LEVELS) * LAYERS


@dataclass(frozen=True)
class Surface:
    slot: int
    filename: str
    master: str
    description: str


SURFACES = (
    Surface(0, 'carpet.png', 'carpet.png', 'Muted olive checker pile; original Cardinal 52 reference'),
    Surface(1, 'wallpaper.png', 'wallpaper.png', 'Broad vertical gold/brown stripes; original Cardinal 684 reference'),
    Surface(2, 'ceiling.png', 'ceiling.png', 'Quiet cream stipple/check ceiling; original Cardinal 56 reference'),
    Surface(3, 'fluorescent.png', 'fluorescent.png', 'Cool mint/cyan frosted diffuser and gray frame; original Cardinal 54 reference'),
    Surface(4, 'acoustic.png', 'acoustic.png', 'Optional cream tile grid; original Cardinal 50 reference'),
)


def _paeth(left, above, upper_left):
    prediction = left + above - upper_left
    distances = (abs(prediction-left), abs(prediction-above), abs(prediction-upper_left))
    return (left, above, upper_left)[distances.index(min(distances))]


def read_png_rgba(path):
    """Decode lossless PNG scanlines in their file order, without color changes."""
    encoded = path.read_bytes()
    if encoded[:8] != b'\x89PNG\r\n\x1a\n':
        raise ValueError(f'Not a PNG: {path}')
    offset, chunks = 8, []
    width = height = channels = None
    while offset < len(encoded):
        count, kind = struct.unpack_from('>I4s', encoded, offset)
        payload = encoded[offset+8:offset+8+count]
        crc = struct.unpack_from('>I', encoded, offset+8+count)[0]
        if zlib.crc32(kind + payload) & 0xffffffff != crc:
            raise ValueError(f'PNG checksum mismatch: {path}')
        if kind == b'IHDR':
            width, height, depth, color, compression, filtering, interlace = struct.unpack('>IIBBBBB', payload)
            if depth != 8 or color not in (2, 6) or compression or filtering or interlace:
                raise ValueError(f'Expected non-interlaced 8-bit RGB/RGBA PNG: {path}')
            channels = 4 if color == 6 else 3
        elif kind == b'IDAT':
            chunks.append(payload)
        elif kind == b'IEND':
            break
        offset += 12 + count
    if width is None or height is None or channels is None:
        raise ValueError(f'Missing PNG header: {path}')
    raw = zlib.decompress(b''.join(chunks))
    stride = width * channels
    if len(raw) != height * (stride+1):
        raise ValueError(f'Unexpected PNG payload size: {path}')
    previous = bytearray(stride)
    pixels = bytearray()
    for row_index in range(height):
        start = row_index * (stride+1)
        filter_type = raw[start]
        row = bytearray(raw[start+1:start+1+stride])
        for index in range(stride):
            left = row[index-channels] if index >= channels else 0
            above = previous[index]
            upper_left = previous[index-channels] if index >= channels else 0
            if filter_type == 1:
                prediction = left
            elif filter_type == 2:
                prediction = above
            elif filter_type == 3:
                prediction = (left+above)//2
            elif filter_type == 4:
                prediction = _paeth(left, above, upper_left)
            elif filter_type == 0:
                prediction = 0
            else:
                raise ValueError(f'Unsupported PNG scanline filter: {path}')
            row[index] = (row[index]+prediction) & 255
        if channels == 4:
            pixels.extend(row)
        else:
            for index in range(0, stride, channels):
                pixels.extend(row[index:index+3])
                pixels.append(255)
        previous = row
    return width, height, bytes(pixels)


def build_material_bank(root, art, output):
    """Return runtime PNG paths after exporting every level of every slot."""
    master_dir = art / 'Materials'
    runtime_dir = output / 'Backrooms'
    runtime_dir.mkdir(parents=True, exist_ok=True)
    # Intermediate levels are editable authoring assets, never packaged content.
    mip_dir = art / 'Materials' / 'Mips'
    mip_dir.mkdir(parents=True, exist_ok=True)
    bank = bytearray()
    slots = []
    runtime_paths = {}
    for surface in SURFACES:
        master_path = master_dir / surface.master
        if not master_path.is_file():
            raise FileNotFoundError(f'Missing authored HQ material master: {master_path}')
        source = bpy.data.images.load(str(master_path), check_existing=False)
        source_dimensions = tuple(source.size)
        if min(source_dimensions) < SIZE:
            raise ValueError(f'Authored material master must be at least {SIZE}px: {master_path}')
        # Blender's generated alpha image guarantees an RGBA PNG even when a
        # supplied master has RGB storage. This is an exact channel copy; all
        # resampling remains Image.scale below.
        image = bpy.data.images.new(f'Backrooms slot {surface.slot} export',
                                    width=source_dimensions[0], height=source_dimensions[1],
                                    alpha=True, float_buffer=False)
        # Set color interpretation BEFORE writing the buffer. Changing it on a
        # generated image afterward can reload the empty generated source and
        # discard the copied pixels in Blender 5.
        image.colorspace_settings.name = 'sRGB'
        image.pixels.foreach_set(source.pixels[:])
        image.update()
        image.alpha_mode = 'STRAIGHT'
        bpy.data.images.remove(source)
        # A byte image retains its sRGB albedo values when saved with Image.save;
        # save_render would apply the scene view transform and is not used here.
        image.file_format = 'PNG'
        levels = []
        for level, size in enumerate(LEVELS):
            image.scale(size, size)
            png = runtime_dir / surface.filename if level == 0 else mip_dir / f'{Path(surface.filename).stem}-{size}.png'
            image.filepath_raw = str(png)
            image.save()
            width, height, rgba = read_png_rgba(png)
            if (width, height) != (size, size) or len(rgba) != size*size*4:
                raise ValueError(f'Unexpected material mip dimensions: {png}')
            levels.append({'level': level, 'size': size, 'offset': len(bank), 'bytes': len(rgba)})
            bank.extend(rgba)
        bpy.data.images.remove(image)
        runtime_paths[surface.slot] = runtime_dir / surface.filename
        slots.append({
            'slot': surface.slot,
            'surface_tag': 316+surface.slot,
            'description': surface.description,
            'master': str(master_path.relative_to(root)),
            'master_pixels': list(source_dimensions),
            'master_sha256': hashlib.sha256(master_path.read_bytes()).hexdigest(),
            'runtime': str((runtime_dir / surface.filename).relative_to(root)),
            'levels': levels,
        })
    empty_slot = bytes(sum(size*size*4 for size in LEVELS))
    for slot in range(len(SURFACES), LAYERS):
        start = len(bank)
        bank.extend(empty_slot)
        slots.append({'slot': slot, 'surface_tag': 316+slot, 'reserved': True, 'offset': start, 'bytes': len(empty_slot)})
    if len(bank) != BANK_BYTES or BANK_BYTES != 11_184_800:
        raise ValueError(f'Unexpected Backrooms material bank length: {len(bank)}')
    bank_path = runtime_dir / 'backrooms_materials.rgba'
    bank_path.write_bytes(bank)
    manifest = {
        'format': 2,
        'description': 'Deterministic procedural Blender materials matching original Cardinal forms and measured palettes; no generated-image source',
        'encoding': 'RGBA8 sRGB albedo, unpremultiplied alpha',
        'row_order': 'top-to-bottom',
        'layout': 'slot-major; complete 512-to-1 mip chain within each of eight slots',
        'base_size': SIZE,
        'mip_sizes': list(LEVELS),
        'bank_bytes': len(bank),
        'bank_sha256': hashlib.sha256(bank).hexdigest(),
        'slots': slots,
    }
    (runtime_dir / 'material_bank.json').write_text(json.dumps(manifest, indent=2)+'\n')
    print('PRISMALS_BACKROOMS_MATERIALS', len(bank), len(SURFACES), 'authored slots', flush=True)
    return runtime_paths
