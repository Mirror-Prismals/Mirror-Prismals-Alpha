"""Keep the bounded, adaptive metric-ground UV decoder identical on native APIs.

The low 22 bits contain two unsigned 11-bit coordinates. Scale codes 0/1/2
select 128/32/8 endpoint units per metre; all encoded words remain exact f32.
This changes surface sampling only, never terrain positions or topology.
"""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1] / 'Procedures/Shaders'
START = '// BEGIN ADAPTIVE TERRAIN UV\n'
END = '// END ADAPTIVE TERRAIN UV\n'
GLSL = '''vec2 terrainMaterialUV(float encoded){
 float packed=max(encoded-4096.0,0.0);float level=min(floor(packed/4194304.0),2.0);
 float code=mod(packed,4194304.0);float scale=level<0.5?128.0:(level<1.5?32.0:8.0);
 return vec2(mod(code,2048.0),floor(code/2048.0))/scale;
}
'''
WGSL = '''fn terrainMaterialUV(encoded:f32)->vec2<f32>{
 let packed=max(encoded-4096.0,0.0);let level=min(floor(packed/4194304.0),2.0);
 let code=packed%4194304.0;let scale=select(select(8.0,32.0,level<1.5),128.0,level<0.5);
 return vec2<f32>(code%2048.0,floor(code/2048.0))/scale;
}
'''
for name in ['triangle.wgsl','triangle.vert','triangle.gl.vert','scene.ios.vert']:
    path=ROOT/name;source=path.read_text();wg=name.endswith('wgsl')
    if START in source:
        a=source.index(START);b=source.index(END,a)+len(END)
        source=source[:a]+source[b:]
    needle='@vertex fn vs_main' if wg else 'void main'
    i=source.index(needle)
    source=source[:i]+START+(WGSL if wg else GLSL)+END+source[i:]
    if wg:
        source=re.sub(r'let code=max\(o\.data\.w-4096\.0,0\.0\);o\.soilUV=vec2<f32>\(code%2048\.0,floor\(code/2048\.0\)\)/128\.0;', 'o.soilUV=terrainMaterialUV(o.data.w);', source)
    else:
        source=re.sub(r'float code=max\((vertex\.data\.w|vertexData\.w|data\.w)-4096\.0,0\.0\);soilUV=vec2\(mod\(code,2048\.0\),floor\(code/2048\.0\)\)/128\.0;', r'soilUV=terrainMaterialUV(\1);', source)
    path.write_text(source)
print('Generated adaptive metric terrain UV decoders.')
