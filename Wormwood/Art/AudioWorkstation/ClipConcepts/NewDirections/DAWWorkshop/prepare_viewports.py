"""Pack the final views into the camera viewport and check the native surround."""
import bpy, json
from pathlib import Path
OUT=Path(__file__).resolve().parent
bpy.ops.wm.open_mainfile(filepath=str(OUT/'DAWClipWorkshop.blend'))
reference=bpy.data.images.load(str(OUT/'daw-layout.png'),check_existing=False)
reference.colorspace_settings.name='Non-Color'
points=[(100,100),(700,100),(1400,100),(700,220),(750,580),(500,275),(300,400),(100,700),(1400,700)]
def pixel(image,x,y):
    p=((image.size[1]-1-y)*image.size[0]+x)*4
    return [round(image.pixels[p+i]*255)for i in range(3)]
checks=[]
for scene in bpy.data.scenes:
    if not scene.name.startswith('View / '):continue
    path=Path(scene.render.filepath)
    rendered=bpy.data.images.load(str(path),check_existing=False)
    rendered.colorspace_settings.name='Non-Color'
    error=max(abs(a-b)for x,y in points for a,b in zip(pixel(reference,x,y),pixel(rendered,x,y)))
    assert error<=1,(scene.name,error)
    checks.append({'scene':scene.name,'surround_max_channel_error':error,'render':path.name})
    bpy.data.images.remove(rendered)
    preview=bpy.data.images.load(str(path),check_existing=False);preview.pack()
    camera=scene.camera.data;camera.show_background_images=True
    for item in list(camera.background_images):camera.background_images.remove(item)
    item=camera.background_images.new();item.image=preview;item.alpha=1
    item.display_depth='BACK';item.frame_method='FIT'
bpy.data.images.remove(reference)
bpy.context.window.scene=bpy.data.scenes['View / 00 Compare in the DAW']
for area in bpy.context.screen.areas:
    if area.type=='VIEW_3D':
        area.spaces.active.camera=bpy.context.scene.camera
        area.spaces.active.region_3d.view_perspective='CAMERA'
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'DAWClipWorkshop.blend'))
(OUT/'verification.json').write_text(json.dumps({'views':checks,'runtime_source_changed':False},indent=2)+'\n')
print('WORKSHOP_VERIFIED',len(checks),flush=True)
