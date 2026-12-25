"""One runtime asset inventory for native desktop packages; never copy USER or Saves."""
from pathlib import Path
import json
import base64
import binascii
import struct
import zlib
import shutil
import hashlib
from macOS.license_materials import stage_engine_licenses

def stage_drum_pads(root: Path, assets: Path):
    """Only ship the finished offline pad bank, never Blender sources or previews."""
    relative = Path('Art/AudioWorkstation/DrumPads')
    source = Path(root) / relative
    manifest = json.loads((source/'manifest.json').read_text())
    entries = manifest.get('entries', [])
    if (manifest.get('schema') != 1 or manifest.get('width') != 256
            or manifest.get('height') != 256 or manifest.get('colors') != 8
            or manifest.get('states') != 3 or len(entries) != 24
            or {(e.get('color'), e.get('state')) for e in entries}
               != {(color, state) for color in range(8) for state in range(3)}
            or any(e.get('width') != 256 or e.get('height') != 256
                   or type(e.get('offset')) is not int or e['offset'] < 0 for e in entries)):
        raise ValueError('Drum-pad baked artwork manifest is incomplete')
    pixels = (source/'images.rgba8').read_bytes()
    expected = max(e['offset'] + 256*256 for e in entries)*4
    if len(pixels) != expected or hashlib.sha256(pixels).hexdigest() != manifest.get('images_sha256'):
        raise ValueError('Drum-pad baked image bank is missing or incomplete; rebuild it offline')
    destination = Path(assets) / relative
    destination.mkdir(parents=True, exist_ok=True)
    for name in ['manifest.json', 'images.rgba8']:
        shutil.copy2(source/name, destination/name)

def validate_theme_thumbnails(theme_dir: Path):
    """Reject incomplete bundled thumbnail catalogs before publishing an app."""
    expected = {p.stem for p in theme_dir.glob('*.json')} | {'Classic Minimal'}
    catalog = json.loads((theme_dir/'thumbnails.catalog').read_text())
    if not isinstance(catalog, dict):
        raise ValueError('Theme thumbnail catalog must be an object')
    invalid = []
    for name in sorted(expected):
        try:
            png = base64.b64decode(catalog.get(name, ''), validate=True)
        except (ValueError, TypeError, binascii.Error):
            png = b''
        # Verify every chunk and the compressed data, not just the PNG magic.
        try:
            if not png.startswith(b'\x89PNG\r\n\x1a\n'):
                raise ValueError('not PNG')
            at, pixels, ended = 8, bytearray(), False
            while at < len(png):
                size, tag = struct.unpack_from('>I4s', png, at)
                data = png[at+8:at+8+size]
                crc = struct.unpack_from('>I', png, at+8+size)[0]
                if zlib.crc32(tag+data) != crc:
                    raise ValueError('invalid PNG CRC')
                if at == 8 and (tag != b'IHDR' or struct.unpack('>2I5B', data) != (360,200,8,2,0,0,0)):
                    raise ValueError('invalid thumbnail format')
                if tag == b'IDAT':
                    pixels.extend(data)
                at += 12+size
                if tag == b'IEND':
                    ended = size == 0 and at == len(png)
                    break
            if not ended or len(zlib.decompress(pixels)) != 200*(360*3+1):
                raise ValueError('incomplete PNG')
        except (ValueError, struct.error, zlib.error):
            invalid.append(name)
    if invalid:
        raise ValueError('Missing or invalid theme thumbnails: ' + ', '.join(invalid)
                         + '; run BuildSupport/Workstation/build_theme_thumbnails.py')

def stage_runtime_assets(root: Path, assets: Path):
    root, assets = Path(root), Path(assets)
    validate_theme_thumbnails(root/'Art/AudioWorkstation/CardinalThemes')
    assets.mkdir(parents=True, exist_ok=True)
    for name in ['Procedures','Systems','SimulationWorkshop']:shutil.copytree(root/name,assets/name,ignore=shutil.ignore_patterns('__pycache__'))
    shutil.copytree(root/'Platform/Vst2Compat',assets/'Platform/Vst2Compat',
                    ignore=shutil.ignore_patterns('__pycache__','*.pyc','native_worker'))
    # Desktop packages are installed by the player outside this signed app.
    # AUTHOR POLICY: ship immutable per-component lighting; never bake at launch.
    # The default July theme needs this offline image bank at first startup.
    # Copying only its manifest produces a signed app which immediately fails.
    bank = root/'Art/AudioWorkstation/Baked'
    bank_manifest = json.loads((bank/'manifest.json').read_text())
    # Manifest offsets count RGBA32F pixels (16 bytes each).
    expected_bytes = max(entry['offset'] * 16 + entry['bytes'] for entry in bank_manifest['entries'])
    if not (bank/'images.rgba32f').is_file() or (bank/'images.rgba32f').stat().st_size != expected_bytes:
        raise ValueError('Default DAW baked image bank is missing or incomplete; restore images.rgba32f before building')
    # Private builds can run from an artist's checkout or from a clean source
    # export. Blender's numbered backups never belong to either runtime bank.
    skip_backups = shutil.ignore_patterns('*.blend[0-9]*')
    shutil.copytree(bank,assets/'Art/AudioWorkstation/Baked',ignore=skip_backups)
    candy_bank = root/'Art/AudioWorkstation/CandyShell/Baked'
    candy_manifest = json.loads((candy_bank/'manifest.json').read_text())
    candy_bytes = max(entry['offset'] * 16 + entry['bytes'] for entry in candy_manifest['entries'])
    if not (candy_bank/'images.rgba32f').is_file() or (candy_bank/'images.rgba32f').stat().st_size != candy_bytes:
        raise ValueError('CandyShell baked image bank is missing or incomplete; restore its matching images.rgba32f before building')
    shutil.copytree(candy_bank,assets/'Art/AudioWorkstation/CandyShell/Baked',ignore=skip_backups)
    shutil.copytree(root/"Art/AudioWorkstation/VuMeter",assets/"Art/AudioWorkstation/VuMeter")
    stage_drum_pads(root, assets)
    studio=Path('Art/AudioWorkstation/StudioBackdrop')
    (assets/studio).mkdir(parents=True)
    for image in ['studio.rgba8','studio.png']:
        shutil.copy2(root/studio/image,assets/studio/image)
    # Monthly and Cardinal presets; July retains the default red ruby artwork.
    shutil.copytree(root/'Art/AudioWorkstation/CardinalThemes',assets/'Art/AudioWorkstation/CardinalThemes',ignore=shutil.ignore_patterns('Reference'))
    # Lighting-only rigs are shared by themes and the visual stage editor.
    rigs=Path('Art/AudioWorkstation/LightRigs')
    shutil.copytree(root/rigs,assets/rigs)
    cursor_path=Path('Art/AudioWorkstation/Cursors')
    shutil.copytree(root/cursor_path,assets/cursor_path)
    if not (assets/cursor_path/'trails.json').is_file() or not any((assets/cursor_path/'outline').glob('*.png')):
        raise RuntimeError('Cursor presets or icon artwork missing from app bundle')
    # Package the runtime panel meshes, not Blender sources or studio previews.
    panel_path=Path('Art/AudioWorkstation/GemPanels')
    (assets/panel_path).mkdir(parents=True)
    for name in ['GemPanel_Broad.glb','GemPanel_Tall.glb','GemPanel_Compact.glb','GemPanel_Strip.glb','GemPanels_manifest.json','GemPanels_runtime.json','GemPanels_AgX.bin']:
        shutil.copy2(root/panel_path/name,assets/panel_path/name)
    controls_path=Path('Art/AudioWorkstation/DecorativeControls')
    shutil.copytree(root/controls_path,assets/controls_path)
    edison_path=Path('Art/AudioWorkstation/EdisonHardware')
    (assets/edison_path).mkdir(parents=True)
    for name in ['runtime.bin','runtime.json','connected.bin','connected.json']:
        shutil.copy2(root/edison_path/name,assets/edison_path/name)
    engraving_path=Path('Art/AudioWorkstation/LaserEngraving')
    (assets/engraving_path).mkdir(parents=True)
    for name in ['engraving.json','engraving.bin','density.bin']:
        shutil.copy2(root/engraving_path/name,assets/engraving_path/name)
    control_engraving_path=Path('Art/AudioWorkstation/ControlEngraving')
    (assets/control_engraving_path).mkdir(parents=True)
    for name in ['control_engraving.json','control_engraving.bin']:
        shutil.copy2(root/control_engraving_path/name,assets/control_engraving_path/name)
    monitor_path=Path('Art/AudioWorkstation/InputMonitor')
    (assets/monitor_path).mkdir(parents=True)
    for name in ['runtime.json','runtime.bin']:
        shutil.copy2(root/monitor_path/name,assets/monitor_path/name)
    arm_path=Path('Art/AudioWorkstation/CrosswalkArming')
    (assets/arm_path).mkdir(parents=True)
    for name in ['runtime.json','runtime.bin']:
        shutil.copy2(root/arm_path/name,assets/arm_path/name)
    bubble_path=Path('Art/AudioWorkstation/BubbleNotes')
    (assets/bubble_path).mkdir(parents=True)
    for name in ['BubbleNotes_runtime.json','BubbleNotes_runtime.bin']:
        shutil.copy2(root/bubble_path/name,assets/bubble_path/name)
    piano_path=Path('Art/AudioWorkstation/PianoKeyboard')
    (assets/piano_path).mkdir(parents=True)
    for name in ['PianoKeyboard_runtime.json','PianoKeyboard.glb']:
        shutil.copy2(root/piano_path/name,assets/piano_path/name)
    popout_path=Path('Art/AudioWorkstation/KeyboardPopout')
    (assets/popout_path).mkdir(parents=True)
    for name in ['manifest.json','chord.png','chord_down.png','white.png','white_down.png','black.png','black_down.png']:
        shutil.copy2(root/popout_path/name,assets/popout_path/name)
    timeline_path=Path('Art/AudioWorkstation/Timeline')
    (assets/timeline_path).mkdir(parents=True)
    for name in ['runtime.json','runtime.bin']:
        shutil.copy2(root/timeline_path/name,assets/timeline_path/name)
    (assets/'BaseSystem').mkdir()
    for name in ['registry.json','circuit_breaker.json']:shutil.copy2(root/'BaseSystem'/name,assets/'BaseSystem'/name)
    for name in ['THIRD_PARTY_NOTICES.md','Project.json']:shutil.copy2(root/name,assets/name)
    shutil.copytree(root/'BuildSupport/Licenses',assets/'ThirdPartyLicenses')
    stage_engine_licenses(root, assets)
    shutil.copytree(root/'Art/AudioWorkstation/BubbleNotes/Baked',assets/'Art/AudioWorkstation/BubbleNotes/Baked',ignore=shutil.ignore_patterns('frames'))
