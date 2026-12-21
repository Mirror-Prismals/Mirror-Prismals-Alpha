"""Refresh carpet equations and dispatch; preserve explicit backend adapters."""
from pathlib import Path
import runpy
ROOT=Path(__file__).resolve().parents[2]
SH=ROOT/'Procedures/Shaders'
START='// BEGIN RED CARPET\n';END='// END RED CARPET\n'
for name in ['triangle.wgsl','triangle.frag','triangle.gl.frag','theatre_camera.wgsl','theatre_camera.glsl','theatre_camera.vulkan.glsl']:
    p=SH/name;s=p.read_text();wg=name.endswith('.wgsl');camera=name.startswith('theatre_camera')
    if START in s:s=s[:s.index(START)]+s[s.index(END)+len(END):]
    block=START+(SH/('carpet_material.wgsl' if wg else 'carpet_material.glsl')).read_text()+END
    if camera:s=s.rstrip()+'\n'+block
    else:
        pos=s.index('@fragment fn fs_main' if wg else 'vec4 surface(');s=s[:pos]+block+s[pos:]
        assert 'return carpetSurface(theatreData,' in s, name
    p.write_text(s)
runpy.run_path(str(SH/'generate_workstation.py'),run_name='__main__')
