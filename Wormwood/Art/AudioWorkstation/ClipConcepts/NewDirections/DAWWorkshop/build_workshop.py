"""Offline Blender UI studies. Does not write any runtime assets or engine source.

The background is a native DAW capture. Every signal contour and FFT RGB value
comes from the exported native display packets in native-waveforms.json.
"""
import bpy, json, math
from pathlib import Path
from mathutils import Vector

OUT = Path(__file__).resolve().parent
SOURCE = OUT.parent / 'NewClipDirections.blend'
DATA = json.loads((OUT / 'native-waveforms.json').read_text())
bpy.ops.wm.open_mainfile(filepath=str(SOURCE))
SOURCE_COLLECTIONS = [bpy.data.collections[n] for n in
    ['01 Liquid Ink', '02 Woven Signal', '03 Ember Cut', '04 Paper Current']]
NAMES = ['Liquid Ink', 'Woven Signal', 'Ember Cut', 'Paper Current']
SLUGS = ['liquid-ink', 'woven-signal', 'ember-cut', 'paper-current']
COL = None

def linear(v):
    return v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4

def emission(name, color):
    m = bpy.data.materials.new(name); m.use_nodes = True
    n = m.node_tree.nodes; n.clear()
    e = n.new('ShaderNodeEmission'); e.inputs['Color'].default_value = (*color, 1)
    o = n.new('ShaderNodeOutputMaterial'); m.node_tree.links.new(e.outputs[0], o.inputs['Surface'])
    return m

def signal_material(source, name, gain=1, white=0):
    m = bpy.data.materials[source].copy(); m.name = name
    n = m.node_tree.nodes; l = m.node_tree.links; p = n.get('Principled BSDF')
    for link in list(p.inputs['Base Color'].links): l.remove(link)
    a = n.new('ShaderNodeAttribute'); a.attribute_name = 'native_fft_rgb'
    mix = n.new('ShaderNodeVectorMath'); mix.operation = 'MULTIPLY_ADD'
    mix.inputs[1].default_value = (gain,) * 3; mix.inputs[2].default_value = (white,) * 3
    l.new(a.outputs['Color'], mix.inputs[0]); l.new(mix.outputs[0], p.inputs['Base Color'])
    for socket in ['Emission Color']:
        for link in list(p.inputs[socket].links): l.remove(link)
    p.inputs['Emission Strength'].default_value = 0
    return m

SIGNALS = [
    signal_material('Ferrofluid black chrome', 'Native FFT / liquid metal', .055, .008),
    signal_material('Copper gold and olive signal yarn', 'Native FFT / embroidered yarn', .72, .02),
    signal_material('Hot copper to citron', 'Native FFT / recessed metal', .82, .01),
    signal_material('Dyed paper contour 00', 'Native FFT / dyed cotton', .38, .015),
]
stone=bpy.data.materials['Satin volcanic stone'].node_tree.nodes.get('Principled BSDF')
stone.inputs['Base Color'].default_value=(.004,.005,.007,1)
stone.inputs['Metallic'].default_value=.08
stone.inputs['Roughness'].default_value=.60
TEXT = emission('Workshop captions', tuple(linear(x) for x in (.16,.15,.18)))

def mesh(name, vertices, faces, material, colors=None, bevel=0):
    d = bpy.data.meshes.new(name); d.from_pydata(vertices, [], faces); d.update()
    o = bpy.data.objects.new(name, d); COL.objects.link(o); d.materials.append(material)
    if colors:
        a = d.color_attributes.new(name='native_fft_rgb', type='FLOAT_COLOR', domain='POINT')
        for p, c in zip(a.data, colors): p.color = (*[linear(v) for v in c[:3]], 1)
    if bevel:
        b = o.modifiers.new('Subpixel physical edge', 'BEVEL'); b.width = bevel; b.segments = 2
        b.affect = 'EDGES'; o.modifiers.new('Surface normals', 'WEIGHTED_NORMAL')
    return o

def solid(name, xy, bottom, top, material, colors=None, bevel=0):
    n = len(xy)
    return mesh(name, [(x,y,z) for z in [bottom,top] for x,y in xy],
        [tuple(reversed(range(n))), tuple(range(n,2*n))] +
        [(i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n)], material,
        colors * 2 if colors else None, bevel)

def dup(source):
    o = source.copy(); o.data = source.data.copy(); o.hide_render = False
    COL.objects.link(o); return o

def curve(name, points, radius, material):
    d = bpy.data.curves.new(name, 'CURVE'); d.dimensions = '3D'
    d.bevel_depth = radius; d.bevel_resolution = 2
    p = d.splines.new('POLY'); p.points.add(len(points)-1)
    for v, co in zip(p.points, points): v.co = (*co, 1)
    o = bpy.data.objects.new(name,d); COL.objects.link(o); d.materials.append(material)
    return o

def native_contours(zoom, width, height):
    """Same extrema, monotone interpolation and minimum pixel width as native."""
    source = DATA[zoom]; cols = source['columns']; count = len(cols)
    rounded = max(0, min(1, (width/count-1)/2)); rounded = rounded*rounded*(3-2*rounded)
    samples = max(512, int(width))
    result = []
    for ch in range(2):
        low=[]; high=[]; colors=[]
        for i in range(samples+1):
            t = i/samples; x = t*9.0-4.5
            position = max(0, min(count-1, t*count-.5))
            b = int(position); c = min(b+1,count-1); f = position-b
            column = min(int(t*count),count-1)
            v=[]
            for channel in [ch*2,ch*2+1]:
                a0 = cols[max(0,b-1)][0][channel]; a = cols[b][0][channel]
                z = cols[c][0][channel]; d = cols[min(c+1,count-1)][0][channel]
                slope = lambda u,v: 2*u*v/(u+v) if u*v>0 else 0
                m=slope(a-a0,z-a); n=slope(z-a,d-z)
                h=(2*f**3-3*f*f+1)*a+(f**3-2*f*f+f)*m+(-2*f**3+3*f*f)*z+(f**3-f*f)*n
                h=max(min(a,z),min(max(a,z),h))
                v.append(cols[column][0][channel]*(1-rounded)+h*rounded)
            # Original 36 mm carrier, 5.5 mm channel amplitude, ±6.5 mm centers.
            cy=(.0065 if ch==0 else -.0065)-.002
            scale=2.5/.036
            thickness=max(.0125, .036/height/.0055)
            low.append((x,(cy+(v[0]-thickness)*.0055)*scale))
            high.append((x,(cy+(v[1]+thickness)*.0055)*scale))
            rgb=[cols[b][1][j]*(1-f)+cols[c][1][j]*f for j in range(3)]
            colors.append(rgb)
        result.append((low, high, colors))
    return result

def tube(name, points, colors, radius, material):
    vertices=[]; shades=[]; faces=[]; sides=6
    for (x,y,z),c in zip(points, colors):
        for j in range(sides):
            a=math.tau*j/sides; vertices.append((x,y+math.cos(a)*radius,z+math.sin(a)*radius)); shades.append(c)
    for i in range(len(points)-1):
        for j in range(sides):
            a=i*sides+j; b=i*sides+(j+1)%sides; faces.append((a,b,b+sides,a+sides))
    return mesh(name,vertices,faces,material,shades)

def make_clip(scene, style, zoom, left, top, width, height):
    global COL
    COL = bpy.data.collections.new(f'{NAMES[style]} / {zoom}'); scene.collection.children.link(COL)
    source=SOURCE_COLLECTIONS[style]
    if style==0:
        for o in source.objects:
            if o.name.startswith(('Porcelain capsule','Glazed basin','Spectral datum')): dup(o)
    elif style==1:
        for o in source.objects:
            if not o.name.startswith('Woven signal thread'): dup(o)
    elif style==2:
        xy=[(-5,-.94),(-4.72,-1.20),(4.60,-1.20),(5.06,-.84),(4.96,.95),(4.68,1.17),(-4.82,1.17),(-5.08,.80)]
        slab=solid('Volcanic stone carrier',xy,.04,.42,bpy.data.materials['Satin volcanic stone'],bevel=.045)
        bpy.context.view_layer.objects.active=slab; slab.select_set(True)
        bpy.ops.object.modifier_apply(modifier=slab.modifiers[0].name)
    else:
        for o in source.objects: 
            if o.name.startswith(('Curled archival paper','Paper registration dash')): dup(o)
    for ch,(low,high,colors) in enumerate(native_contours(zoom,width*.9,height)):
        outline=low+list(reversed(high)); shades=colors+list(reversed(colors))
        if style==0:
            solid('Native signal / polished ink',outline,.43,.56,SIGNALS[style],shades,.009)
        elif style==1:
            # The same signed band is woven; no arbitrary redrawn envelope.
            for j in range(13):
                u=j/12
                pts=[]
                for i,((x,a),(_,b)) in enumerate(zip(low,high)):
                    y=a*(1-u)+b*u
                    z=.2+.035*math.sin(x*.85+y*2)+.10*(abs(x)/5)**7+.08+.003*math.sin(i*2.4+j)
                    pts.append((x,y,z))
                tube('Native signal / silk filament',pts,colors,.006,SIGNALS[style])
        elif style==2:
            cut=solid('Native waveform opening',outline,-.4,1,bpy.data.materials['Satin volcanic stone'])
            bpy.context.view_layer.objects.active=slab
            m=slab.modifiers.new('Actual signal aperture','BOOLEAN');m.operation='DIFFERENCE';m.solver='EXACT';m.object=cut
            bpy.ops.object.modifier_apply(modifier=m.name);bpy.data.objects.remove(cut,do_unlink=True)
            solid('Native signal / recessed metal',outline,.10,.13,SIGNALS[style],shades,.003)
        else:
            for layer in range(7):
                q=1-layer*.085
                a=[(x,(lo+hi)/2+(lo-hi)/2*q) for (x,lo),(_,hi) in zip(low,high)]
                b=[(x,(lo+hi)/2+(hi-lo)/2*q) for (x,lo),(_,hi) in zip(low,high)]
                solid('Native signal / cotton contour',a+list(reversed(b)),.14+layer*.024,.159+layer*.024,SIGNALS[style],shades,.002)
    if style==2:
        b=slab.modifiers.new('Chiselled lip','BEVEL');b.width=.008;b.segments=2
    root=bpy.data.objects.new(f'{NAMES[style]} at actual UI scale',None);COL.objects.link(root)
    for o in list(COL.objects):
        if o != root: o.parent=root
    root.location=((left+width/2-756)/100,(400-top-height/2)/100,.025)
    root.scale=(width/100/10.15,height/100/2.55,.22)

LAYOUT=bpy.data.images.load(str(OUT/'daw-layout.png'),check_existing=True);LAYOUT.pack()
def new_scene(name):
    global COL
    s=bpy.data.scenes.new(name);bpy.context.window.scene=s;COL=s.collection
    s.render.engine='CYCLES';s.cycles.samples=32;s.cycles.use_denoising=True
    s.render.resolution_x=1512;s.render.resolution_y=800;s.render.resolution_percentage=100
    s.render.image_settings.file_format='PNG';s.render.image_settings.color_mode='RGBA'
    s.view_settings.view_transform='AgX'
    s.world=bpy.data.worlds.new(name+' world');s.world.use_nodes=True
    s.world.node_tree.nodes.get('Background').inputs['Color'].default_value=(.32,.35,.40,1)
    s.world.node_tree.nodes.get('Background').inputs['Strength'].default_value=.35
    # Render the physically lit clip layer through AgX, then composite its PNG
    # through Standard. This avoids applying AgX again to the native DAW capture.
    s.render.film_transparent=True;s.use_nodes=False
    camera=bpy.data.cameras.new('DAW orthographic view');o=bpy.data.objects.new('DAW camera',camera);s.collection.objects.link(o)
    o.location=(0,0,20);camera.type='ORTHO';camera.ortho_scale=15.12;s.camera=o
    for name,loc,power,size in [('Softbox',(-4,-3,8),1600,7),('Long reflection',(2,6,5),2000,6),('Front fill',(0,-2,6),500,5)]:
        d=bpy.data.lights.new(name,'AREA');d.energy=power;d.shape='RECTANGLE';d.size=size;d.size_y=size*.35
        o=bpy.data.objects.new(name,d);s.collection.objects.link(o);o.location=loc
        o.rotation_euler=(Vector((0,0,.1))-o.location).to_track_quat('-Z','Y').to_euler()
    return s

def label(scene,text,x,y,size=12):
    d=bpy.data.curves.new(text,'FONT');d.body=text;d.size=size/100;d.align_y='CENTER'
    o=bpy.data.objects.new(text,d);scene.collection.objects.link(o);d.materials.append(TEXT)
    o.location=((x-756)/100,(400-y)/100,.45)

scenes=[]
s=new_scene('00 Compare in the DAW')
for i in range(4):
    y=316+i*61
    label(s,NAMES[i].upper(),310,y+26,10)
    make_clip(s,i,'overview',432,y,732,51)
label(s,'CLIP MATERIAL STUDIES  /  SAME NATIVE FFT SIGNAL',310,303,10)
scenes.append((s,'00-daw-comparison.png'))
for i in range(4):
    s=new_scene(f'{i+1:02d} {NAMES[i]} / three zoom levels')
    for zoom,caption,y in [('overview','OVERVIEW',326),('close','CLOSE ZOOM',410),('samples','INDIVIDUAL SAMPLES',494)]:
        label(s,f'{NAMES[i].upper()}  /  {caption}',329,y-11,10)
        make_clip(s,i,zoom,350,y,807,58)
    scenes.append((s,f'{i+1:02d}-{SLUGS[i]}-in-daw.png'))

# Keep only workshop scenes, not the earlier isolated presentation scene.
for s in list(bpy.data.scenes):
    if s not in [a for a,_ in scenes]: bpy.data.scenes.remove(s)
layers=OUT/'layers';layers.mkdir(exist_ok=True)
views=[]
for s,name in scenes:
    bpy.context.window.scene=s;s.render.filepath=str(layers/name)
    bpy.ops.render.render(write_still=True)
    overlay=bpy.data.images.load(str(layers/name),check_existing=False);overlay.pack()
    view=new_scene('View / '+s.name);s.name='Edit geometry / '+s.name
    view.view_settings.view_transform='Standard';view.use_nodes=True
    tree=bpy.data.node_groups.new(view.name+' compositing','CompositorNodeTree');view.compositing_node_group=tree
    tree.interface.new_socket(name='Image',in_out='OUTPUT',socket_type='NodeSocketColor')
    bg=tree.nodes.new('CompositorNodeImage');bg.image=LAYOUT
    fg=tree.nodes.new('CompositorNodeImage');fg.image=overlay
    over=tree.nodes.new('CompositorNodeAlphaOver');over.inputs['Factor'].default_value=1
    tree.links.new(bg.outputs['Image'],over.inputs['Background']);tree.links.new(fg.outputs['Image'],over.inputs['Foreground'])
    output=tree.nodes.new('NodeGroupOutput');tree.links.new(over.outputs[0],output.inputs['Image'])
    bpy.context.window.scene=view;view.render.filepath=str(OUT/name)
    bpy.ops.render.render(write_still=True)
    preview=bpy.data.images.load(str(OUT/name),check_existing=False);preview.pack()
    view.camera.data.show_background_images=True
    background=view.camera.data.background_images.new();background.image=preview
    background.alpha=1; background.display_depth='BACK';background.frame_method='FIT'
    views.append(view)
    print('WORKSHOP_RENDERED',name,flush=True)
bpy.context.window.scene=views[0]
for area in bpy.context.screen.areas:
    if area.type=='VIEW_3D':area.spaces.active.region_3d.view_perspective='CAMERA'
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'DAWClipWorkshop.blend'))
print('DAW_CLIP_WORKSHOP_COMPLETE',flush=True)
