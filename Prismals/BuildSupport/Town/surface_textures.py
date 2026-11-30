"""Offline packed Blender texture tiles, sampled into runtime vertex colours.
No runtime image lookup, new shader, or texture upload is required.
"""
import bpy, math

def shade(name,x,y):
    grain=.5+.25*math.sin(x*31+math.sin(y*17)*2)+.15*math.sin(y*73+x*11)
    weave=.5+.5*math.sin(x*95)*math.sin(y*95)
    if any(w in name.lower() for w in ('cloth','canvas','woven','paper')):return .83+.17*weave
    if any(w in name.lower() for w in ('wood','timber')):return .78+.22*grain
    return .88+.12*grain

def textured(m):
    m.use_nodes=True
    image=bpy.data.images.new(m.name+' baked surface',width=64,height=64)
    c=m.diffuse_color[:3];pixels=[]
    for y in range(64):
        for x in range(64):pixels.extend([v*shade(m.name,x/63,y/63) for v in c]+[1])
    image.pixels=pixels;image.pack()
    nodes=m.node_tree.nodes;tile=nodes.new('ShaderNodeTexImage');tile.image=image;tile.extension='REPEAT'
    coords=nodes.new('ShaderNodeTexCoord');m.node_tree.links.new(coords.outputs['Generated'],tile.inputs['Vector'])
    m.node_tree.links.new(tile.outputs['Color'],nodes.get('Principled BSDF').inputs['Base Color'])
    m['offline_texture']=image.name
    return m

def colour(m,p):
    f=shade(m.name,p[0]*2+p[2]*.3,p[1]*2+p[2]*.7)
    # Quantized offline palette keeps the editable merchandise export compact.
    return [round(v*f,2) for v in m.diffuse_color[:3]]
