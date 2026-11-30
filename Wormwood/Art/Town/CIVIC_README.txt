CIVIC BUILDINGS — November 10, 2026

Blender sources: CivicBuildings.blend and commissary_goods.blend.
Offline builders: BuildSupport/Town/build_civic.py and build_goods.py.
Run each with Blender --background --python; goods must be built first.
Runtime: Procedures/Assets/Town/civic.json, installed by Theatre/Civic.rs.
The buildings use native metre coordinates, terrain-surveyed foundations,
physical stair/floor/wall envelopes, and the existing venue acoustic snapshot.
No Blender or asset generation runs at application startup.

Commissary: 304 x 240 m (72,960 square metres), approximately four times
pi * 76^2, the established theatre circular floor area. West food hall,
east outdoor/general store; 152 x 96 m greenhouse occupies the north-east.
Vegan stock only; no firearms or animal products. Starter modeled products:
trail pack, vegan boots, lantern, rope, rain jacket, wooden bird toy, oats,
tofu, tomato. Other produce is procedural faceted display stock.
commissary_catalog.json explicitly separates modeled and planned merchandise.
Buying, currency, ownership and stocked-item persistence remain unfinished.

Church: 104 x 184 m main shell, 101/119 m asymmetric organic needles,
branching ribs, colored lancets, faceted rose window, carpeted U gallery,
two 60-tread staircases, protected balcony edges, altar and suspended plain
cross without a figure. Progress Pride banner covers the sanctuary end wall.
CARPET uses runtime material 100, the theatre's existing red carpet shader.

Greenhouse glazing is deliberately represented by spaced colored roof louvers
and open bays in the existing opaque architecture renderer. It is not optical
transparent glass. Preview lighting is separate from game lighting.

Paths connect from the theatre/waterpark fork around the west side of the
theatre to a northern esplanade, avoiding the separate Wren Lane neighborhood.
Follow the west branch, then the north road; south-facing building entrances
are reached by the paths along each building's western side.

Validation: two civic tests pass, including physical balcony access and store
entry. Six final WebGPU captures were visually reviewed under
output/checks/civic-20261110. Intent inspection: zero structural mismatches.
Full-game manual traversal and installed-app packaging remain unverified.
Run render_civic_previews.py after build_civic.py for a lit sanctuary preview.
