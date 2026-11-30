Zen monastery — November 12, 2026

Theatre/Monastery.rs is the editable metric source for this code-authored site.
It stands at theatre-local X=130, Z=-470, west of the residential lane. The
surveyed foundation supports a meditation hall, veranda, cushions, altar,
ceramic incense tray, gate, stone lanterns and dry landscape garden. A graded
stone path joins the existing town lane. The garden contains raked gravel,
moss islands and grouped stones. This source does not change TownPlan.blend.

At the altar, aim at the green lighter and press F to pick it up. Aim at the
incense tip and hold F for two seconds. Release before ignition to cancel;
after ignition the glowing ember burns independently. Aim at the lighter's
place on the altar and press F to return it. A spent stick can be replaced
with F. Interactions require clear line of sight within 2.2 metres. Prompts
use the existing window caption, with no new gameplay HUD.

A 14 cm stick consumes over 1800 actual elapsed seconds, independently of
frame rate. The clock includes time elsewhere in the game, paused, suspended,
or in the embedded workstation. The workstation's retained game image stays
paused; returning to gameplay updates the actual remaining incense. A small
ash deposit remains and smoke clears five seconds after consumption. This is
session-local; closing the game resets the altar.

Timing reference: Nippon Kodo Mainichikoh Sandalwood, approximately 30 minutes
https://nipponkodo.my/product/mainichikoh-sandalwood/

MonasterySystem owns the ignition/burn Audicle and its completion/cancellation.
MonasteryRenderSystem draws the lighter, stick, ember and bounded analytic
smoke puffs. Material 121 is reserved for soft radial smoke coverage using
back-to-front translucent coverage with ordinary scene depth, on WebGPU, Vulkan and
OpenGL. This is a combustion-state and fuel-consumption model with visual
smoke, not chemical combustion or a fluid simulation. Native iPhone review
is outside this change's macOS validation scope. Small props are converted to
camera-relative coordinates before f32 packing to preserve millimetre detail.

Native review command:
WORMWOOD_CHECK_MONASTERY=1 WORMWOOD_OUTPUT_ROOT=output/monastery-20261112 \
  target/debug/wormwood --check-theatre-exterior WebGPU

Focused checks: RUST_MIN_STACK=16777216 cargo test --offline --locked monastery -- --nocapture
