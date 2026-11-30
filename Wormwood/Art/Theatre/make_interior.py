"""Author the complete venue shell and interior; called by make_theatre.py.
Metres, engine axes. Modeled interior detail, UV walnut and exterior limestone.
Collision/acoustic envelopes deliberately stay simple in Theatre/mod.rs.
"""
import math
import json
from mathutils import Vector


def build(h):
    bpy, box, mesh, mat = h.bpy, h.box, h.mesh, h.material
    col = bpy.data.collections.new('TheatreArchitecture')
    bpy.context.scene.collection.children.link(col)
    stone = mat('Honed warm limestone', (.48,.45,.39), .78)
    edge = mat('Limestone cut edges', (.63,.59,.5), .72)
    carpet = mat('Wine wool carpet', (.19,.035,.055), .98)
    wood = mat('Oiled walnut', (.25,.135,.075), .65)
    wood2 = mat('Walnut board variation', (.31,.18,.105), .65)
    brass = mat('Satin antique brass', (.55,.38,.17), .4, .65)
    dark = mat('Shadow reveals', (.025,.028,.03), .95)
    foam = mat('Graphite acoustic foam', (.115,.125,.14), .98)
    foam2 = mat('Graphite wedge face', (.16,.175,.19), .98)
    light = mat('Warm luminaire diffuser', (.95,.77,.46), .6, emission=.5)
    def b(name,p,s,m=stone,bevel=0):
        return box(col,name,p,s,m,bevel)
    def yawbox(name,p,s,m,yaw):
        o=b(name,p,s,m)
        # box() writes absolute coordinates; move its origin to the panel centre
        # before rotating, so the perimeter remains a connected round shell.
        pivot=Vector(h.e(p))
        for vertex in o.data.vertices:
            vertex.co -= pivot
        o.location=pivot
        o.rotation_euler.z=math.radians(yaw)
        return o
    def ramp(name,x,z,y,m):
        p=[(x[0],y[0],z[0]),(x[1],y[0],z[0]),(x[1],y[1],z[1]),(x[0],y[1],z[1])]
        p += [(a[0],-.1,a[2]) for a in p]
        return mesh(col,name,p,[(0,3,2,1),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7),(4,5,6,7)],m)
    # Full round shell, with the original six-metre-high entrance opening.
    for i in range(96):
        a=math.tau*i/96; c=math.tau*(i+1)/96;t=(a+c)/2
        p=(76*math.cos(a),0,76*math.sin(a));q=(76*math.cos(c),0,76*math.sin(c))
        mesh(col,'Radial foundation and roof',[(0,-.03,0),(q[0],-.03,q[2]),(p[0],-.03,p[2]),(0,18.1,0),(p[0],18.1,p[2]),(q[0],18.1,q[2])],[(0,1,2),(3,4,5)],carpet)
        entrance=math.sin(t)<0 and abs(76*math.cos(t))<5
        yawbox('Dressed perimeter wall',(76*math.cos(t),12 if entrance else 9,76*math.sin(t)),
               (math.dist(p,q)+.025,12 if entrance else 18,.55),stone,90-math.degrees(t))
    b('Continuous foundation',(0,-.3,0),(106,.6,106),carpet)
    b('Structural roof',(0,18.25,-3),(69,.5,111))
    for x in [-34,34]:b('Acoustic wall backing',(x,9,-3),(.6,18,110),dark)
    for x in [-19,19]:b('Rear acoustic backing',(x,9,-58),(30,18,.6),dark)
    # Broad stacked modules. Each cell is a physical four-face wedge, with gaps
    # exposing its recessed backing rather than a photographed pyramid pattern.
    def treatment(name,origin,horizontal,inward,columns,rows):
        def p(u,v,d):return tuple(origin[a]+horizontal[a]*u+(v if a==1 else 0)+inward[a]*d for a in range(3))
        points=[];faces=[]
        for row in range(rows):
            for column in range(columns):
                u=column*1.5;v=row*2.4
                for k in range(3):
                    left=u+k*.48+.025;right=left+.44;bottom=v+.045;top=v+2.31
                    n=len(points)
                    points += [p(left,bottom,0),p(right,bottom,0),p(right,top,0),p(left,top,0),p((left+right)/2,(bottom+top)/2,.24)]
                    faces += [(n,n+1,n+4),(n+1,n+2,n+4),(n+2,n+3,n+4),(n+3,n,n+4)]
        if sum(a*b for a,b in zip((-horizontal[2],0,horizontal[0]),inward)) < 0:
            faces=[tuple(reversed(f)) for f in faces]
        o=mesh(col,name,points,faces,foam);o.data.materials.append(foam2)
        for f in o.data.polygons:f.material_index=f.index%2
    for side in [-1,1]:
        treatment('Sidewall wedge absorbers',(side*33.68,1.3,-54),(0,0,1),(-side,0,0),48,6)
        for y in [.18,1.1,16.1]:b('Sidewall brass datum',(side*33.64,y,-3),(.08,.065,109),brass)
        for i in range(25):b('Absorber bay walnut mullion',(side*33.58,8.5,-54+i*3),(.18,15,.08),wood)
        for x in ([4.15+i*1.5 for i in range(19)] if side==1 else [-32.65+i*1.5 for i in range(19)]):
            treatment('Rearwall wedge absorbers',(x,1.3,-57.68),(1,0,0),(0,0,1),1,6)
        for y in [.18,1.1,16.1]:b('Rearwall brass datum',(side*19,y,-57.64),(29.8,.065,.08),brass)
    b('Stage foundation',(0,1.5,35),(48,3,30),wood)
    # Board joints have real depth. No wood photograph is baked onto the floor.
    for i in range(64):b('Stage individual walnut board',(-23.625+i*.75,3.018,35),(.738,.036,29.98),wood if i%3 else wood2)
    b('Stage rounded nosing',(0,3.025,19.99),(48,.09,.12),brass,.025)
    for x in [-25.5,25.5]:
        b('Proscenium pier',(x,10.5,23),(17,15,.6))
        for z in [22.63,23.36]:b('Pier stone reveal',(x,10.5,z),(16.8,14.8,.1),edge)
        for dx in [-8.1,8.1]:b('Pier brass border',(x+dx,10.5,22.54),(.065,14.7,.08),brass)
    b('Proscenium header',(0,16,23),(34,4,.6))
    b('Header lower moulding',(0,14.04,22.54),(34,.16,.18),edge,.03)
    b('Stage acoustic backing',(0,10.5,50),(68,15,.5),dark)
    for i in range(86):b('Stage walnut diffuser fin',(-33.5+i*.78,10.5,49.65),(.25,14.5,.32),wood if i%3 else wood2)
    for step in range(1,6):
        z0=max(-54,12-12*(step+1));z1=12-12*step
        for x in [-16.7,16.7]:
            b('Audience carpet terrace',(x,step*.5,(z0+z1)*.5),(28.6,step,z1-z0),carpet)
            b('Terrace brass nosing',(x,step+.012,z1-.035),(28.6,.024,.07),brass)
    ramp('Central carpet aisle',[-2.4,2.4],[-54,12],[5.5,0],carpet)
    b('FOH limestone platform',(0,3,-49.5),(14,6,11))
    ramp('FOH aisle transition',[-2.4,2.4],[-44,-40],[6,52/12],carpet)
    ramp('Lobby carpet approach',[-3.5,3.5],[-72,-55],[0,6],carpet)
    b('Rear landing support',(0,3,-54.5),(7,6,1))
    for x in [-7,7]:
        for z in [-54,-51,-48,-45]:b('FOH balustrade post',(x,6.5,z),(.09,1,.09),brass)
        b('FOH rounded handrail',(x,7,-49.5),(.15,.11,11),brass,.035)
        b('FOH lower rail',(x,6.25,-49.5),(.07,.07,11),brass)
    b('FOH solid walnut desktop',(0,7.35,-47),(8.5,.2,1.3),wood,.065)
    b('Desktop front brass inlay',(0,7.36,-47.64),(8.3,.025,.025),brass)
    for x in [-3.7,3.7]:
        b('Desk trestle',(x,6.65,-47),(.12,1.3,1.1),brass,.025)
        b('Desk foot',(x,6.055,-47),(.5,.11,1.15),dark,.025)
    b('Desk cable tray',(0,7.13,-46.65),(7.5,.15,.22),dark)
    for x in [-26.5,26.5]:
        ramp('Stage wing access',[x-1.5,x+1.5],[11,20],[0,3],stone)
        b('Stage wing landing',(x,1.5,21.5),(5,3,3))
    # Recessed ceiling grid, with physical cross-beams and diffuser fixtures.
    for x in [-30,-20,-10,0,10,20,30]:b('Ceiling longitudinal rib',(x,17.7,-3),(.18,.5,109),wood)
    for z in range(-54,52,12):b('Ceiling cross rib',(0,17.7,z),(68,.5,.18),wood)
    for x in [-32.8,32.8]:
        for i in range(9):
            z=-52+i*8
            b('Wall luminaire frame',(x,15.8,z),(.28,.32,1.15),brass,.025)
            b('Wall luminaire diffuser',(x,15.62,z),(.22,.04,1),light)
    b('Exterior entry landing',(0,-.2,-78),(10,.4,8))
    rig=json.loads((h.ROOT/'Procedures/theatre_line_array.json').read_text())
    for s in rig['ground_stacks']:
        p=s['position'];yawbox('Subwoofer support plinth',(p[0],.25,p[2]),(1.8,.5,1.6),dark,s['yaw'])
    for a in rig['arrays']:
        p=a['top_rear_pivot']
        b('Array suspension frame',(p[0],p[1]+.09,p[2]),(1.21,.12,.7),brass)
        for side in [-1,1]:b('Array suspension rod',(p[0]+side*.525,(17+p[1])/2,p[2]),(.035,17-p[1],.035),dark)
    # The active theatre camera shares this mount with Theatre/Cameras.rs.
    b('Security camera ceiling mount',(0,17.1,-44),(.12,1.8,.12),brass)
    yawbox('Security camera body',(0,16.2,-44),(.34,.24,.65),h.MATERIALS['Computer aluminium'],0)
    yawbox('Security camera lens',(0,16.2,-43.66),(.2,.17,.04),dark,0)
    import wood_material
    wood_material.author(col,h)
    import carpet_material
    carpet_material.author(col,h)
    carpet_material.bake_runtime()
    import exterior_material
    exterior_material.author(col,h)
    import acoustic_material
    acoustic_material.author(col,h)
    return col


def studio(h,col):
    """Saved in-room camera, so the actual authored surfaces can be reviewed."""
    bpy=h.bpy
    scene=bpy.context.scene
    data=bpy.data.cameras.new('Interior review camera');cam=bpy.data.objects.new(data.name,data)
    scene.collection.objects.link(cam);cam.location=h.e((1,9,-52))
    cam.rotation_euler=(Vector(h.e((0,7,24)))-cam.location).to_track_quat('-Z','Y').to_euler()
    data.lens=21;data.clip_end=250;scene.camera=cam
    for x in [-22,0,22]:
        for z in [-38,-8,30]:
            d=bpy.data.lights.new('Interior softbox','AREA');d.energy=6500;d.shape='DISK';d.size=12
            o=bpy.data.objects.new(d.name,d);scene.collection.objects.link(o);o.location=h.e((x,16,z))
    scene.render.engine='CYCLES';scene.cycles.samples=24
    scene.render.resolution_x=1400;scene.render.resolution_y=900;scene.render.resolution_percentage=100
    scene.render.image_settings.file_format='PNG';scene.render.filepath=str(h.ART/'TheatreInterior_preview.png')
    scene.world.color=(.1,.1,.1);scene.view_settings.view_transform='AgX'
