Town expansion — November 11, 2026

Editable Blender sources:
  CivicBuildings.blend — courthouse, pawn/thrift shops, mall, original civic buildings.
  commissary_goods.blend — 21 separate metric merchandise models.
  WrenLane.blend — original neighborhood with packed surface tiles.
  TownPlan.blend — 20 additional homes, village green, soccer field,
                   nine-hole pitch-and-putt, growing farm and farmhouse.
  MarshNatureCenter.blend — connected trails, crossing routes and roofed bird hides.
  ../Waterpark/Waterpark.blend — lazy river and Sunspin funnel, original deep slides.
  ../Waterpark/InnerTube.blend — the actual seated riding tube.

Generators are under BuildSupport/Town and BuildSupport/Waterpark. Run from
Wormwood with /Applications/Blender.app/Contents/MacOS/Blender -b --python SCRIPT.
Goods must be built before civic buildings. Packed Blender texture tiles are
sampled offline into the engine's existing vertex-colour representation; there
is no runtime Blender process or extra per-frame material bake. These are
low-resolution baked surface colours, not a newly added UV-image shader.

Procedures/Assets/Town/plan.json contains metric site meshes and an explicit
connected road graph. Theatre/Plan.rs samples real terrain, surveys foundations,
solves shared road-junction elevations, builds continuous curved asphalt surfaces,
adds site entrances and earth shoulders, and installs contact triangles in the
existing spatial broadphase. road-plan.svg is a diagram of authored road controls;
runtime uses smoothed curves and actual surveyed grades.

Controls: ordinary movement is unchanged. At the waterpark, Z sits/stands,
WASD steers and O toggles a nearby slide's water supply. Sitting in the new
funnel/lazy-river area displays the tube with wider contact and buoyancy in pools.
The funnel uses an enclosed discharge into its independent receiving pool.

The farm plants, sports grounds and shop stock are scenery. Purchase/ownership,
football/golf scoring and crop-growing/harvesting simulation are not implemented.
Native performance and verification evidence is under output/town-expansion.
