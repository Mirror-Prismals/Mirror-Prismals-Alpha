"""Original straight spade, metric x-right/y-up/z-forward; standard-library exporter.

Run with Python to export the runtime mesh/collision and an editable OBJ source.
The preceding round-point Shovel.blend and its authoring script are preserved.
No external models, Blender state, installations, or build tools are required.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path


def spade_rigid_body(parts):
    """Coarse full-spade inertia; assumed component masses, not a calibrated model."""
    def shift(inertia, mass, delta):
        square = sum(v*v for v in delta)
        return [[inertia[i][j]+mass*((square if i == j else 0.)-delta[i]*delta[j])
                 for j in range(3)] for i in range(3)]

    # Integrate signed origin-based tetrahedra over the actual closed beveled blade.
    # Normalize to the assumed 1.8 kg mass; no density/calibration claim is implied.
    _,points,faces,_ = parts[0]
    volume = 0.
    first = [0.]*3
    second = [[0.]*3 for _ in range(3)]
    for face in faces:
        for k in range(1,len(face)-1):
            a,b,c = [points[j] for j in (face[0],face[k],face[k+1])]
            cross = [b[1]*c[2]-b[2]*c[1],b[2]*c[0]-b[0]*c[2],b[0]*c[1]-b[1]*c[0]]
            dv = sum(a[i]*cross[i] for i in range(3))/6.
            volume += dv
            total = [a[i]+b[i]+c[i] for i in range(3)]
            for i in range(3):
                first[i] += dv*total[i]/4.
                for j in range(3):
                    second[i][j] += dv*(total[i]*total[j]+a[i]*a[j]+b[i]*b[j]+c[i]*c[j])/20.
    if not math.isfinite(volume) or volume <= 0.:
        raise ValueError('Rigid metadata requires the existing outward, closed blade shell')
    blade_center = [v/volume for v in first]
    mass = 1.8
    trace = sum(second[i][i] for i in range(3))
    inertia_origin = [[mass/volume*((trace if i == j else 0.)-second[i][j]) for j in range(3)] for i in range(3)]
    blade_inertia = shift(inertia_origin,-mass,blade_center)
    components = [{'name':'existing beveled steel blade','mass_kg':mass,'center':blade_center,
                   'inertia_about_component_com':blade_inertia,'method':'closed-mesh volume integrals normalized to assumed mass',
                   'mesh_volume_m3':volume}]

    def cylinder(name, mass, start, end, radius, method):
        direction = [end[i]-start[i] for i in range(3)]
        length = math.sqrt(sum(v*v for v in direction))
        axis = [v/length for v in direction]
        parallel = .5*mass*radius*radius
        perpendicular = mass*(3*radius*radius+length*length)/12.
        inertia = [[(perpendicular if i == j else 0.)+(parallel-perpendicular)*axis[i]*axis[j]
                    for j in range(3)] for i in range(3)]
        components.append({'name':name,'mass_kg':mass,'center':[(start[i]+end[i])/2 for i in range(3)],
                           'inertia_about_component_com':inertia,'method':method,
                           'equivalent_radius_m':radius,'axis_endpoints':[start,end]})

    # The actual socket and shaft overlap. Represent their combined mass once,
    # as a uniform equivalent cylinder over their combined authored axial extent.
    shaft_points = parts[1][1]+parts[2][1]
    low,high = min(p[1] for p in shaft_points),max(p[1] for p in shaft_points)
    cylinder('shaft and socket',1.2,[0.,low,0.],[0.,high,0.],.025,
             'coarse uniform equivalent cylinder; actual axial bounds; assumed 25 mm effective radius')

    # Handle lump: 0.25 kg crossbar plus 0.125 kg per fork, each using its exact
    # authored cylinder axis/radius. This preserves the real full-spade lever arm.
    for index,mass in ((3,.125),(4,.125),(5,.25)):
        name,points,_,_ = parts[index]
        half = len(points)//2
        start = [sum(p[i] for p in points[:half])/half for i in range(3)]
        end = [sum(p[i] for p in points[half:])/half for i in range(3)]
        radius = math.sqrt(sum((points[0][i]-start[i])**2 for i in range(3)))
        cylinder(name,mass,start,end,radius,'analytic cylinder using authored axis and radius; assumed handle mass split')

    mass = sum(c['mass_kg'] for c in components)
    center = [sum(c['mass_kg']*c['center'][i] for c in components)/mass for i in range(3)]
    inertia = [[0.]*3 for _ in range(3)]
    for component in components:
        local = shift(component['inertia_about_component_com'],component['mass_kg'],
                      [component['center'][i]-center[i] for i in range(3)])
        for i in range(3):
            for j in range(3):
                inertia[i][j] += local[i][j]
    # Remove only roundoff from the authored bilateral symmetry, not physical products of inertia.
    center = [0. if abs(v)<1e-14 else v for v in center]
    inertia = [[0. if abs(v)<1e-14 else v for v in row] for row in inertia]
    determinant = (inertia[0][0]*(inertia[1][1]*inertia[2][2]-inertia[1][2]*inertia[2][1])
                   -inertia[0][1]*(inertia[1][0]*inertia[2][2]-inertia[1][2]*inertia[2][0])
                   +inertia[0][2]*(inertia[1][0]*inertia[2][1]-inertia[1][1]*inertia[2][0]))
    if inertia[0][0]<=0. or inertia[0][0]*inertia[1][1]-inertia[0][1]*inertia[1][0]<=0. or determinant<=0.:
        raise ValueError('Authored full-spade mass properties must be positive definite')
    body = {'mass_kg':mass,'center':center,'inertia':inertia,
            'max_hand_force_n':600.,'max_hand_torque_nm':90.}
    explanation = {'classification':'coarse analytic engineering approximation; not measured or calibrated',
                   'axes':'model x-right/y-up/z-forward; inertia kg*m^2 about full-body center of mass',
                   'method':'closed blade mesh integration, equivalent shaft/socket cylinder, authored handle cylinders, parallel-axis sum',
                   'assumptions':'component masses 1.8/1.2/0.5 kg; handle split 0.25 kg crossbar + 0.125 kg per fork; force/torque caps are uncalibrated control limits',
                   'components':components,'body':body}
    return body,explanation


def geometry():
    parts = []

    def mesh(name, points, faces, color):
        parts.append((name, points, faces, color))

    def rod(name, start, end, radius, color, sides=12):
        direction = [end[i] - start[i] for i in range(3)]
        length = math.sqrt(sum(n*n for n in direction))
        direction = [n/length for n in direction]
        side = [direction[1], -direction[0], 0.]
        size = math.sqrt(sum(n*n for n in side))
        if size < 1e-8:
            side = [1., 0., 0.]
        else:
            side = [n/size for n in side]
        other = [direction[1]*side[2]-direction[2]*side[1], direction[2]*side[0]-direction[0]*side[2], direction[0]*side[1]-direction[1]*side[0]]
        points = [[center[i] + radius * (math.cos(j*math.tau/sides)*side[i] + math.sin(j*math.tau/sides)*other[i]) for i in range(3)] for center in (start,end) for j in range(sides)]
        faces = [(j,(j+1)%sides,(j+1)%sides+sides,j+sides) for j in range(sides)]
        faces += [tuple(reversed(range(sides))),tuple(range(sides,sides*2))]
        mesh(name,points,faces,color)

    # Preserve the regular squared x/y outline. Both broad faces meet a finite,
    # straight 1.2 mm edge and taper over 35 mm into the 6 mm blade body.
    # The inserted side vertices lie on the preceding outline's straight edges.
    edge_half = .0006
    body_half = .003
    bevel_height = .035
    bevel_width = .115 + (.13-.115)*bevel_height/.265
    outline = [(-.115,0.),(.115,0.),(bevel_width,bevel_height),(.13,.265),
               (.055,.30),(-.055,.30),(-.13,.265),(-bevel_width,bevel_height)]
    blade = [[x,y,sign*(edge_half+(body_half-edge_half)*min(y/bevel_height,1.))]
             for sign in (-1.,1.) for x,y in outline]
    n = len(outline)
    # CCW viewed from +Z. Split at the seam: each polygon is planar, so neither
    # the appearance fan nor the collision fan bridges across the bevel.
    lower = (0,1,2,7)
    upper = (7,2,3,4,5,6)
    faces = [tuple(reversed(lower)),tuple(reversed(upper)),
             tuple(n+i for i in lower),tuple(n+i for i in upper)]
    faces += [(j,(j+1)%n,(j+1)%n+n,j+n) for j in range(n)]
    mesh('Squared forged steel blade with straight beveled edge',blade,faces,(.28,.33,.36))
    rod('Straight socket',(0.,.20,0.),(0.,.42,0.),.029,(.25,.30,.33))
    rod('Straight ash shaft',(0.,.35,0.),(0.,1.35,0.),.022,(.44,.27,.12),16)
    rod('Left D grip fork',(0.,1.30,0.),(-.082,1.45,0.),.015,(.25,.30,.33))
    rod('Right D grip fork',(0.,1.30,0.),(.082,1.45,0.),.015,(.25,.30,.33))
    rod('D grip crossbar',(-.09,1.45,0.),(.09,1.45,0.),.024,(.065,.075,.065),16)
    for y in (.26,.36):
        rod('Socket rivet '+str(y),(-.031,y,0.),(.031,y,0.),.006,(.52,.36,.15),8)

    def triangulate(face):
        return [(face[0],face[i],face[i+1]) for i in range(1,len(face)-1)]

    vertices = []
    for _,points,polygons,color in parts:
        for polygon in polygons:
            for triangle in triangulate(polygon):
                a,b,c = (points[i] for i in triangle)
                u = [b[i]-a[i] for i in range(3)]
                w = [c[i]-a[i] for i in range(3)]
                normal = [u[1]*w[2]-u[2]*w[1],u[2]*w[0]-u[0]*w[2],u[0]*w[1]-u[1]*w[0]]
                length = math.sqrt(sum(n*n for n in normal))
                shade = .55 + .45 * abs(sum(normal[i]*(-.42,.84,.34)[i] for i in range(3))/max(length,1e-12))
                for index in triangle:
                    vertices.append([round(n,7) for n in points[index]]+[round(min(1.,n*shade),7) for n in color])
    asset = {'schema_version':1,'coordinate_system':'x_right_y_up_z_forward','vertices':vertices,
             'blade_collision':{'vertices':blade,'triangles':[list(t) for f in faces for t in triangulate(f)]},
             'grip_positions':{'left':[0.,1.10,0.],'right':[0.,1.45,0.]},'support_grip_range':[.85,1.295],
             'blade_profile':{'edge_thickness_m':2*edge_half,'body_thickness_m':2*body_half,'bevel_height_m':bevel_height,'outline_preserved':True}}
    body,_ = spade_rigid_body(parts)
    asset['blade_collision']['rigid_body'] = body
    return parts,asset


def export(root):
    art = root/'Art/Tools'
    destination = root/'Procedures/Assets/shovel.json'
    art.mkdir(parents=True,exist_ok=True)
    destination.parent.mkdir(parents=True,exist_ok=True)
    parts,asset = geometry()
    destination.write_text(json.dumps(asset,separators=(',',':'))+'\n')
    obj = ['# Original Mirror straight spade. Units metres; x-right y-up z-forward.']
    first = 1
    for name,points,faces,_ in parts:
        obj.append('o '+name.replace(' ','_'))
        obj += ['v '+' '.join(str(round(n,7)) for n in point) for point in points]
        obj += ['f '+' '.join(str(first+i) for i in face) for face in faces]
        first += len(points)
    (art/'StraightSpade.obj').write_text('\n'.join(obj)+'\n')
    provenance = {'authoring':'Original procedural metric straight-spade geometry; editable OBJ with deterministic Python source.',
                  'source':'Art/Tools/StraightSpade.obj','generator':'Art/Tools/make_spade.py',
                  'geometry':'Procedures/Assets/shovel.json','sha256':hashlib.sha256(destination.read_bytes()).hexdigest(),
                  'license':'Apache-2.0','triangles':len(asset['vertices'])//3,
                  'collision_triangles':len(asset['blade_collision']['triangles']),
                  'preserved_previous_source':'Art/Tools/Shovel.blend','blade_profile':asset['blade_profile'],
                  'preserved_shipped_release':'output/releases/2490.4.1',
                  'rigid_body_approximation':spade_rigid_body(parts)[1]}
    destination.with_suffix('.provenance.json').write_text(json.dumps(provenance,indent=2)+'\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output-root',type=Path,default=Path(__file__).resolve().parents[2])
    export(parser.parse_args().output_root)
