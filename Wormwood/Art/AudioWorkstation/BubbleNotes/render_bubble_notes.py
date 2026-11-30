"""Render the optical study and a six-second placement/idle film animation."""
from pathlib import Path
import json
import subprocess
import bpy
import numpy as np

ROOT = Path(__file__).resolve().parent
scene = bpy.context.scene
assert scene.name == 'Soap Bubble Piano Notes'
assert len(bpy.data.collections['01_Bubble_Note_Assets'].objects) == 4
try:
    prefs = bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type = 'METAL'
    prefs.get_devices()
    if any(d.type == 'METAL' for d in prefs.devices):
        for d in prefs.devices:
            d.use = d.type == 'METAL'
        scene.cycles.device = 'GPU'
except Exception as error:
    print('Using default Cycles device:', error)
scene.render.use_persistent_data = True
scene.cycles.use_animated_seed = False
scene.cycles.seed = 17
scene.frame_set(120)
scene.render.filepath = str(ROOT/'BubbleNotes_preview.png')
bpy.ops.render.render(write_still=True)

frames = ROOT/'preview_frames'
frames.mkdir(exist_ok=True)
scene.render.resolution_x, scene.render.resolution_y = 768,512
scene.cycles.samples = 16
for frame in range(1,145):
    scene.frame_set(frame)
    scene.render.filepath = str(frames/f'note_{frame:04}.png')
    bpy.ops.render.render(write_still=True)
    if frame%12 == 0:
        print(f'BUBBLE_ANIMATION_FRAME {frame}/144',flush=True)

# Both are after geometric settling, with identical camera and random seed.
images = []
for frame in (96,144):
    image = bpy.data.images.load(str(frames/f'note_{frame:04}.png'),check_existing=False)
    pixels = np.empty(len(image.pixels),dtype=np.float32)
    image.pixels.foreach_get(pixels)
    images.append(pixels.reshape(-1,4)[:,:3])
delta = np.abs(images[1]-images[0])
changed_fraction = float(np.mean(np.max(delta,axis=1)>.012))
assert changed_fraction>.001, 'Idle frames failed to show moving optical film'
report = {'frames':144,'fps':24,'duration_seconds':6,
          'render_engine':'Cycles','device':scene.cycles.device,
          'idle_comparison_frames':[96,144],
          'idle_changed_pixel_fraction':changed_fraction,
          'idle_mean_absolute_rgb_change':float(delta.mean()),
          'geometry_settled_during_idle_comparison':True,
          'note':'Rendered optical study; real-time engine integration remains separate'}
(ROOT/'BubbleNotes_render_report.json').write_text(json.dumps(report,indent=2)+'\n')
subprocess.run(['/opt/homebrew/bin/ffmpeg','-y','-loglevel','warning','-framerate','24',
    '-i',str(frames/'note_%04d.png'),'-c:v','libx264','-preset','fast','-crf','18',
    '-pix_fmt','yuv420p','-movflags','+faststart',str(ROOT/'BubbleNotes_motion.mp4')],check=True)
print('BUBBLE_NOTES_RENDER_OK '+json.dumps(report),flush=True)
