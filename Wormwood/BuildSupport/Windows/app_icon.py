"""Package Ruby at Windows icon sizes. Use the central 884px of the 1024px Mac image to avoid double padding."""
from pathlib import Path
import struct
import subprocess
import sys

def build(output, windres='windres'):
    source = Path(__file__).resolve().parents[2] / 'Art/AppIcon/Windows'
    sizes = [16, 32, 64, 128, 256]
    images = []
    for size in sizes:
        name = 'icon_32x32@2x.png' if size == 64 else f'icon_{size}x{size}.png'
        data = (source / name).read_bytes()
        if struct.unpack_from('>II', data, 16) != (size, size):
            raise ValueError(name)
        images.append(data)
    directory = bytearray(struct.pack('<HHH', 0, 1, len(images)))
    offset = 6 + 16 * len(images)
    for size, data in zip(sizes, images):
        directory += struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    output.mkdir(parents=True, exist_ok=True)
    (output / 'Ruby.ico').write_bytes(directory + b''.join(images))
    # GLFW also looks up this exact resource name for the taskbar and Alt-Tab.
    (output / 'Mirror.rc').write_text('GLFW_ICON ICON "Ruby.ico"\n', encoding='ascii')
    subprocess.run([windres, 'Mirror.rc', '-O', 'coff', '-o', 'MirrorIcon.o'], cwd=output, check=True)

if __name__ == '__main__':
    build(Path(sys.argv[1]).resolve(),sys.argv[2] if len(sys.argv)>2 else 'windres')
