"""Author continuous Backrooms materials from the original Cardinal design.

Run only inside Blender as part of build_backrooms.py. No image model, atlas
enlargement, or imported replacement artwork participates. The original 24px
references supply palette measurements, pattern periods and small defect
locations. Analytic stripes, pile cells, pores and the framed diffuser are
rebuilt at 1024px, with separate physical surface data and bounded fine detail.
"""
from pathlib import Path
import hashlib
import json
import math

import bpy
import numpy as np

from build_backrooms_materials import read_png_rgba


MASTER_SIZE = 1024
REFERENCE_FILES = {
    'carpet': 'cardinal-original-carpet-52.png',
    'wallpaper': 'cardinal-original-wallpaper-684.png',
    'ceiling': 'cardinal-original-ceiling-56.png',
    'fluorescent': 'cardinal-original-fluorescent-54.png',
    'acoustic': 'cardinal-original-acoustic-50.png',
}
DESIGNS = {
    'carpet': '24 by 24 alternating olive pile cells per metre; small worn pile marks',
    'wallpaper': 'Four vertical gold/brown stripe cycles per metre, with a restrained four-cycle cross-thread undertone',
    'ceiling': '24 by 24 fine cream stipple/check cells per metre with small recessed pores',
    'fluorescent': 'Cool mint/cyan frosted pane, three horizontal phosphor bands, two-source-pixel gray inset frame',
    'acoustic': 'Optional four by four cream tile grid with one-source-pixel gray joints',
}


def reference(art, name):
    path = art / 'References' / REFERENCE_FILES[name]
    width, height, pixels = read_png_rgba(path)
    if (width, height) != (24, 24):
        raise ValueError(f'Original Cardinal reference must be its exact 24px crop: {path}')
    return np.frombuffer(pixels, dtype=np.uint8).reshape(height, width, 4)[..., :3].astype(np.float32), path


def coordinates(size):
    axis = (np.arange(size, dtype=np.float32)+.5)/size
    return axis[None, :], axis[:, None]


def smooth_square(value, cycles, softness=.065):
    return np.tanh(np.sin(value*(2.*math.pi*cycles))/softness)


def periodic_noise(size, seed, lower, upper, terms=8):
    """Band-limited, periodic physical variation, without a sampled noise image."""
    u, v = coordinates(size)
    rng = np.random.default_rng(seed)
    field = np.zeros((size, size), dtype=np.float32)
    for _ in range(terms):
        fx = int(rng.integers(lower, upper+1))
        fy = int(rng.integers(lower, upper+1))
        if rng.random() < .5:
            fy = -fy
        phase = float(rng.uniform(-math.pi, math.pi))
        field += np.sin(2.*math.pi*(fx*u+fy*v)+phase)
    field /= max(float(field.std()), .001)*3.
    return np.clip(field, -1., 1.)


def palette_axis(original):
    """Follow the original pigment's principal color variation, not white noise."""
    colors=original.reshape(-1,3)
    _,vectors=np.linalg.eigh(np.cov(colors.T))
    axis=vectors[:,-1]
    if axis.sum() < 0.:
        axis=-axis
    return (axis/max(abs(axis))).astype(np.float32)


def staple_fibers(size):
    """Continuous yarn ridges with adjacent micro-shadows and broken staples.

    Each layer has its own curvature and staple length. The fields are color
    micro-shading as well as height, so the runtime's albedo has actual fiber
    structure even though it does not sample the Blender normal map.
    """
    u,v=coordinates(size)

    def layer(across,along,frequency,phase):
        strand=frequency*across+.17*np.sin(2.*math.pi*11.*along+phase)+.055*np.sin(2.*math.pi*31.*along-phase)
        ridge=np.exp(-8.*np.sin(math.pi*strand)**2)
        shadow=np.exp(-7.*np.sin(math.pi*(strand-.19))**2)
        staple=.68+.32*np.sin(2.*math.pi*(37.*along+.13*np.sin(2.*math.pi*5.*across))+phase)
        fiber=(ridge-.86*shadow)*staple
        fiber-=fiber.mean()
        return np.clip(fiber/(float(fiber.std())*2.15),-1.,1.).astype(np.float32)

    return layer(u,v,146.,.7),layer(v,u,173.,2.1)


def robust_fit(features, colors):
    """Fit low-dimensional design parameters; do not interpolate source pixels."""
    design = np.stack([np.broadcast_to(field, colors.shape[:2]).ravel() for field in features], axis=1)
    target = colors.reshape(-1, 3)
    coefficients, *_ = np.linalg.lstsq(design, target, rcond=None)
    # Ignore the sparse decorative/wear flecks while fitting the main material.
    residual = np.linalg.norm(target-design@coefficients, axis=1)
    keep = residual <= np.quantile(residual, .84)
    coefficients, *_ = np.linalg.lstsq(design[keep], target[keep], rcond=None)
    return coefficients.astype(np.float32)


def evaluate(features, coefficients, size):
    result = np.zeros((size, size, 3), dtype=np.float32)
    for field, coefficient in zip(features, coefficients):
        result += np.broadcast_to(field, (size, size))[..., None]*coefficient
    return result


def defect_field(colors, fitted, size, *, dark=True, threshold=14., width=.46):
    """Reconstruct isolated source marks as rounded continuous depressions."""
    residual = (colors-fitted).mean(axis=2)
    selected = residual < -threshold if dark else residual > threshold
    u, v = coordinates(size)
    amount = np.zeros((size, size), dtype=np.float32)
    rgb = np.zeros((size, size, 3), dtype=np.float32)
    marks = []
    for y, x in np.argwhere(selected):
        # Wrapped analytic ellipses preserve tile continuity at all boundaries.
        cx, cy = (x+.5)/24., (y+.5)/24.
        dx = np.abs(u-cx)
        dy = np.abs(v-cy)
        dx, dy = np.minimum(dx, 1.-dx), np.minimum(dy, 1.-dy)
        radius_x = width/24.*(1.+.12*math.sin(x*7.+y*3.))
        radius_y = width/24.*(1.+.12*math.cos(x*3.-y*11.))
        distance = (dx/radius_x)**2+(dy/radius_y)**2
        mask = np.exp(-distance*1.3).astype(np.float32)
        rgb += mask[..., None]*(colors[y, x]-fitted[y, x])
        amount = np.maximum(amount, mask)
        marks.append([int(x), int(y)])
    return rgb, amount, marks


def matched_mean(colors, original):
    # The design uses source colors throughout. Match their mean after adding
    # the tiny continuous surface variation, not a new art-direction palette.
    return np.clip(colors + (original.mean(axis=(0, 1))-colors.mean(axis=(0, 1))), 0., 255.)


def striped_wall(original, size):
    ou, ov = coordinates(24)
    source_u = np.sign(np.sin(8.*math.pi*ou))
    source_v = np.sign(np.sin(8.*math.pi*ov))
    source_features = [np.ones((24,24)), source_u, source_v, source_u*source_v]
    coefficients = robust_fit(source_features, original)
    u, v = coordinates(size)
    stripe, cross_thread = smooth_square(u, 4., .035), smooth_square(v, 4., .07)
    colors = evaluate([1., stripe, cross_thread, stripe*cross_thread], coefficients, size)
    fitted = evaluate(source_features, coefficients, 24)
    flecks, mark_height, marks = defect_field(original, fitted, size, dark=False, threshold=12., width=.43)
    warp,weft=staple_fibers(size)
    colors += flecks*np.clip(.85+.40*warp,0.,1.25)[...,None]
    fiber = periodic_noise(size, 6841, 130, 260)
    colors += (3.8*warp+1.15*weft+.65*fiber)[...,None]*palette_axis(original)
    height = .47+.07*stripe+.025*cross_thread+.10*fiber+.10*warp+.04*weft+.04*mark_height
    roughness = .84+.025*fiber+.012*cross_thread
    return matched_mean(colors, original), height, roughness, .00065, {'fitted_design_coefficients': coefficients.tolist(), 'bright_fleck_cells': marks}


def pile_or_ceiling(original, size, name):
    ou, ov = coordinates(24)
    source_check = np.sign(np.sin(24.*math.pi*ou))*np.sign(np.sin(24.*math.pi*ov))
    # The slowly changing tone is measured, then fitted with periodic basis
    # functions so the continuous material tiles without a top/bottom seam.
    source_features = [np.ones((24,24)), source_check]
    if name == 'ceiling':
        source_features += [np.sin(2.*math.pi*ov), np.cos(2.*math.pi*ov)]
    coefficients = robust_fit(source_features, original)
    u, v = coordinates(size)
    check = smooth_square(u,12.,.08)*smooth_square(v,12.,.08)
    features = [1., check]
    if name == 'ceiling':
        features += [np.sin(2.*math.pi*v), np.cos(2.*math.pi*v)]
    colors = evaluate(features, coefficients, size)
    fitted = evaluate(source_features, coefficients, 24)
    marks_rgb, marks_height, marks = defect_field(original, fitted, size, threshold=13. if name == 'carpet' else 16., width=.45)
    mottle = periodic_noise(size, 521 if name=='carpet' else 561, 2, 8)
    fine = periodic_noise(size, 522 if name=='carpet' else 562, 155, 350)
    if name == 'carpet':
        warp,weft=staple_fibers(size)
        # Original alternating cells describe the lay of the nap. Continuous
        # fibers swap their dominant direction there instead of leaving flat
        # checker squares. Wear breaks into the same individual yarn structure.
        nap=.5+.5*check
        pile=nap*(.80*warp+.20*weft)+(1.-nap)*(.20*warp+.80*weft)
        wear=np.clip(.75+.60*pile,0.,1.35)
        colors += marks_rgb*wear[...,None]
        colors += (5.8*pile+1.35*fine+1.15*mottle)[...,None]*palette_axis(original)
        tuft = np.cos(2.*math.pi*24.*u)*np.cos(2.*math.pi*24.*v)
        height = .51+.10*fine+.14*pile+.035*tuft-.085*marks_height*wear
        roughness = .95+.018*fine+.014*pile-.018*marks_height
        depth = .0014
    else:
        # Fine paint/mineral pores have visible albedo micro-shading too; the
        # quiet source check remains a subtle substrate modulation underneath.
        pores=periodic_noise(size,563,70,180)
        colors += marks_rgb*np.clip(.9+.3*pores,.6,1.2)[...,None]
        colors += (1.15*mottle+2.4*fine+.85*pores)[...,None]*palette_axis(original)
        height = .54+.10*fine+.025*check-.14*marks_height
        roughness = .92+.027*fine+.018*marks_height
        depth = .00035
    return matched_mean(colors, original), height, roughness, depth, {'fitted_design_coefficients': coefficients.tolist(), 'recessed_mark_cells': marks}


def diffuser(original, size):
    ou, ov = coordinates(24)
    # The three bands and softly brightened center are visible design features
    # of the original cyan pane, independent of the 24-pixel storage format.
    def pane_features(u,v):
        center_x = np.exp(-((u-.5)/.29)**2)
        center_y = np.exp(-((v-.5)/.30)**2)
        bands = sum(np.exp(-((v-center)/.052)**2) for center in (5.5/24.,11.5/24.,17.5/24.))
        return [np.ones(np.broadcast_shapes(u.shape,v.shape)), center_x, center_y, center_x*center_y, bands]
    source_features = pane_features(ou,ov)
    design = np.stack([np.broadcast_to(field,(24,24)).ravel() for field in source_features],axis=1)
    inside = np.zeros((24,24),dtype=bool)
    inside[2:22,2:22] = True
    coefficients, *_ = np.linalg.lstsq(design[inside.ravel()],original[inside].reshape(-1,3),rcond=None)
    u,v = coordinates(size)
    colors = evaluate(pane_features(u,v),coefficients,size)
    distance = np.minimum(np.minimum(u,1.-u),np.minimum(v,1.-v))
    outer_mean = original[np.minimum(np.minimum(ou,1.-ou),np.minimum(ov,1.-ov)) < 1./24.].mean(axis=0)
    inner_mask = (np.minimum(np.minimum(ou,1.-ou),np.minimum(ov,1.-ov)) >= 1./24.) & ~inside
    inner_mean = original[inner_mask].mean(axis=0)
    bevel = np.clip((distance-1./24.)/(1./24.),0.,1.)
    frame_color = outer_mean[None,None,:]*(1.-bevel[...,None])+inner_mean[None,None,:]*bevel[...,None]
    edge = .5+.5*np.tanh((distance-2./24.)/.0012)
    colors = frame_color*(1.-edge[...,None])+colors*edge[...,None]
    fine = periodic_noise(size, 541, 160, 350)
    brushed = np.sin(2.*math.pi*(390.*v+.15*np.sin(2.*math.pi*11.*u)))
    colors += (.33*fine*edge+.40*brushed*(1.-edge))[...,None]
    # Rebuild the two visible inner pane marks as continuous frosted inclusions.
    fitted = evaluate(source_features,coefficients,24)
    fitted[~inside] = original[~inside]
    flecks, fleck_height, marks = defect_field(original,fitted,size,threshold=17.,width=.42)
    colors += flecks*edge[...,None]
    height = .30+.18*np.clip(distance*24.,0.,1.)-.11*edge+.025*fine-.03*fleck_height
    roughness = (.48+.045*fine)*edge+(.42+.03*fine)*(1.-edge)
    return matched_mean(colors,original),height,roughness,.00008,{'fitted_pane_coefficients':coefficients.tolist(),'frame_mean_srgb':original[~inside].mean(axis=0).tolist(),'frosted_mark_cells':marks}


def acoustic(original,size):
    ou,ov=coordinates(24)
    joint = ((np.floor(ou*24).astype(int)%6)==0)|((np.floor(ov*24).astype(int)%6)==0)
    joint_rgb=original[joint].mean(axis=0)
    tile_rgb=original[~joint].mean(axis=0)
    u,v=coordinates(size)
    # Source joints occupy one cell in a six-cell period, centered at that
    # source cell. Analytic wrapped distances retain the exact grid rhythm.
    du=np.abs(np.mod(u-.5/24.+.125,.25)-.125)
    dv=np.abs(np.mod(v-.5/24.+.125,.25)-.125)
    seam=.5-.5*np.tanh((np.minimum(du,dv)-.5/24.)/.0012)
    colors=tile_rgb[None,None,:]*(1.-seam[...,None])+joint_rgb[None,None,:]*seam[...,None]
    fine=periodic_noise(size,501,100,320)
    mottle=periodic_noise(size,502,3,9)
    colors+=(1.2*mottle+.50*fine)[...,None]
    height=.53-.20*seam+.05*fine
    roughness=.91+.025*fine
    return matched_mean(colors,original),height,roughness,.00014,{'joint_mean_srgb':joint_rgb.tolist(),'tile_mean_srgb':tile_rgb.tolist()}


def surface_normals(height, depth_metres):
    size=height.shape[0]
    dx=(np.roll(height,-1,axis=1)-np.roll(height,1,axis=1))*(size*.5*depth_metres)
    # Array rows point down; tangent-space V points up in Blender.
    dy=(np.roll(height,-1,axis=0)-np.roll(height,1,axis=0))*(size*.5*depth_metres)
    normal=np.stack((-dx,dy,np.ones_like(height)),axis=2)
    normal/=np.linalg.norm(normal,axis=2,keepdims=True)
    return normal*.5+.5


def save_image(path, rgb, *, data=False):
    """Blender owns image creation and PNG encoding, including row orientation."""
    height,width=rgb.shape[:2]
    if rgb.ndim == 2:
        rgb=np.repeat(rgb[...,None],3,axis=2)
    rgb=np.clip(rgb,0.,1.)
    rgba=np.concatenate((rgb,np.ones((height,width,1),dtype=np.float32)),axis=2)
    image=bpy.data.images.new(path.stem,width=width,height=height,alpha=True,float_buffer=False)
    image.colorspace_settings.name='Non-Color' if data else 'sRGB'
    image.alpha_mode='STRAIGHT'
    image.pixels.foreach_set(np.flipud(rgba).astype(np.float32).ravel())
    image.file_format='PNG'
    image.filepath_raw=str(path)
    image.save()
    bpy.data.images.remove(image)
    width_saved,height_saved,raw=read_png_rgba(path)
    saved=np.frombuffer(raw,dtype=np.uint8).reshape(height_saved,width_saved,4)[...,:3]
    target=np.round(rgb*255.).astype(np.uint8)
    encoding_error=int(np.abs(saved.astype(np.int16)-target.astype(np.int16)).max())
    if encoding_error > 1:
        raise ValueError(f'Blender PNG encoding changed {path.name} by {encoding_error} RGB levels')
    return saved


def palette_metrics(original, output):
    palette=np.unique(original.reshape(-1,3).astype(np.int16),axis=0)
    pixels=output.reshape(-1,3).astype(np.int16)
    nearest=np.full(len(pixels),32767,dtype=np.int16)
    # Full-pixel audit in bounded blocks, against every exact original color.
    for start in range(0,len(pixels),8192):
        block=pixels[start:start+8192]
        distance=np.abs(block[:,None,:]-palette[None,:,:]).max(axis=2).min(axis=1)
        nearest[start:start+len(block)]=distance
    mean=output.mean(axis=(0,1))
    source_mean=original.mean(axis=(0,1))
    size=output.shape[0]
    # Region-average comparison is for the continuous reconstructed design,
    # not a promise that invented microfibers are original Cardinal pixels.
    bins=np.minimum((np.arange(size)*24//size),23)
    reduced=np.zeros((24,24,3),dtype=np.float64)
    counts=np.zeros((24,24),dtype=np.float64)
    for y in range(size):
        np.add.at(reduced[bins[y]],bins,output[y])
        np.add.at(counts[bins[y]],bins,1.)
    reduced/=counts[...,None]
    source_luma=original.mean(axis=2).ravel()
    output_luma=reduced.mean(axis=2).ravel()
    correlation=float(np.corrcoef(source_luma,output_luma)[0,1])
    return {
        'evaluated_pixels':len(pixels),
        'source_mean_srgb':np.round(source_mean,4).tolist(),
        'saved_png_mean_srgb':np.round(mean,4).tolist(),
        'mean_delta_rgb':np.round(mean-source_mean,4).tolist(),
        'within_5_rgb_of_exact_original_palette_percent':round(float((nearest<=5).mean()*100.),4),
        'within_3_rgb_of_exact_original_palette_percent':round(float((nearest<=3).mean()*100.),4),
        'nearest_palette_rgb_distance_p95':float(np.quantile(nearest,.95)),
        'source_scale_luminance_correlation':round(correlation,5),
        'source_scale_rgb_rmse':round(float(np.sqrt(np.mean((original-reduced)**2))),5),
        'metric_note':'Palette distance is maximum absolute RGB-channel difference to the nearest exact source color; correlation compares 24x24 region averages.',
    }


def author(root,art):
    directory=art/'Materials'
    directory.mkdir(parents=True,exist_ok=True)
    report={
        'format':1,
        'authoring':'Deterministic analytic material fields in Blender with numpy; no image-generation model or source-image upscaling',
        'reference_authority':'References/cardinal-original-manifest.json; atlas_v15_original.png; the later atlas_v15.png comparison is excluded',
        'master_size':[MASTER_SIZE,MASTER_SIZE],
        'repeat_world_metres':1.,
        'added_detail':'Continuous interlaced staple ridges and pore micro-shading along the original palette axis; separate tangent normals, roughness and height. Runtime receives detailed albedo plus neutral baked scalar illumination only.',
        'surfaces':{},
    }
    results={}
    for name in REFERENCE_FILES:
        original,source_path=reference(art,name)
        if name=='wallpaper':
            color,height,roughness,depth,design=striped_wall(original,MASTER_SIZE)
        elif name in ('carpet','ceiling'):
            color,height,roughness,depth,design=pile_or_ceiling(original,MASTER_SIZE,name)
        elif name=='fluorescent':
            color,height,roughness,depth,design=diffuser(original,MASTER_SIZE)
        else:
            color,height,roughness,depth,design=acoustic(original,MASTER_SIZE)
        paths={kind:directory/(name+suffix+'.png') for kind,suffix in (('albedo',''),('normal','-normal'),('roughness','-roughness'),('height','-height'))}
        saved=save_image(paths['albedo'],color/255.)
        save_image(paths['normal'],surface_normals(height,depth),data=True)
        save_image(paths['roughness'],roughness,data=True)
        save_image(paths['height'],height,data=True)
        metrics=palette_metrics(original,saved)
        if metrics['within_5_rgb_of_exact_original_palette_percent'] < 90.:
            raise ValueError(f'{name} leaves the original Cardinal palette: {metrics}')
        source_bytes=source_path.read_bytes()
        record={
            'design':DESIGNS[name],
            'reference':str(source_path.relative_to(root)),
            'reference_png_sha256':hashlib.sha256(source_bytes).hexdigest(),
            'maps':{key:str(value.relative_to(root)) for key,value in paths.items()},
            'normal_height_range_metres':depth,
            'procedural_parameters':design,
            'master_png_audit':metrics,
        }
        report['surfaces'][name]=record
        results[name]={'paths':paths,'mean_srgb':original.mean(axis=(0,1)).tolist(),'parameters':design}
        print('PRISMALS_PROCEDURAL_MATERIAL',name,metrics['within_5_rgb_of_exact_original_palette_percent'],'percent within5RGB;',metrics['source_scale_luminance_correlation'],'source correlation',flush=True)
    (directory/'palette-report.json').write_text(json.dumps(report,indent=2)+'\n')
    return results


def audit_runtime(art,runtime_paths):
    report_path=art/'Materials/palette-report.json'
    report=json.loads(report_path.read_text())
    slots={'carpet':0,'wallpaper':1,'ceiling':2,'fluorescent':3,'acoustic':4}
    for name,slot in slots.items():
        original,_=reference(art,name)
        width,height,rgba=read_png_rgba(runtime_paths[slot])
        output=np.frombuffer(rgba,dtype=np.uint8).reshape(height,width,4)[...,:3]
        metrics=palette_metrics(original,output)
        if metrics['within_5_rgb_of_exact_original_palette_percent'] < 90.:
            raise ValueError(f'Runtime {name} leaves the original Cardinal palette: {metrics}')
        report['surfaces'][name]['runtime_png_audit']=metrics
    report_path.write_text(json.dumps(report,indent=2)+'\n')


def contact_sheet(art,runtime_paths):
    # Top: exact original reference crops at integer 11x. Bottom: the rebuilt
    # continuous materials, scaled by Blender from the actual runtime PNGs.
    cell,pad=264,12
    sheet=np.full((cell*2+pad*3,cell*5+pad*6,3),.12,dtype=np.float32)
    for column,name in enumerate(REFERENCE_FILES):
        original,_=reference(art,name)
        x=pad+column*(cell+pad)
        sheet[pad:pad+cell,x:x+cell]=np.repeat(np.repeat(original,11,axis=0),11,axis=1)/255.
        image=bpy.data.images.load(str(runtime_paths[column]),check_existing=False)
        image.scale(cell,cell)
        pixels=np.array(image.pixels[:],dtype=np.float32).reshape(cell,cell,4)
        sheet[pad*2+cell:pad*2+cell*2,x:x+cell]=np.flipud(pixels)[...,:3]
        bpy.data.images.remove(image)
    save_image(art/'Materials/original-vs-procedural-contact-sheet.png',sheet)
