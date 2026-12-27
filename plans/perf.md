# Plan: performance, with room to spare

The owner's aim (2026-11-29): the engine should run with plenty of headroom. A game engine such as
Unreal draws more with less. This plan says where the time goes today, measured, and what to change,
biggest first.

## How it was measured

- **The sim:** `sim001 --aircraft t1s-ranger --shots DIR`, the scripted 27 s demo flight (it logs the
  frame rate each second), release build, Apple M4, a 3200×1800 window on a 5K display. The CPU by
  Instruments' Time Profiler and by Bevy's own spans (`--features bevy/trace_chrome`, a separate
  target dir); the GPU by Instruments' Metal System Trace (GPU busy time and each encoder's time).
  A/B runs pin the render scale with `SIM001_SCALE=0.5` (1600×900) so that each run draws as many
  pixels.
- **The tests:** `RUSTC_BOOTSTRAP=1 cargo test -- -Zunstable-options --report-time` (each test's time), and macOS `sample` on the slowest suite.

## The sim: 28 fps in flight, bound by the GPU and by the CPU

As shipped, the demo flight runs at **20 to 38 fps** (27.7 on average at scale 0.5). The GPU is busy
**95 %** of the flight, and the main thread spends about 30 ms a frame as well: either alone would
keep it under 60.

### The GPU: about 33 ms a frame at 1600×900

| Pass | ms a frame | |
| --- | --- | --- |
| main opaque pass | 10.8 | the scene: terrain, forest, grass |
| `clouds_march` | 10.4 | the volumetric clouds, ray-marched for every pixel |
| early prepass | 6.2 | the scene a second time (depth and motion vectors for TAA) |
| shadow cascades | 3.3 | the sun's four cascades |
| light probes (radiance and irradiance maps) | 2.9 | the sky's lighting, rebuilt every frame |
| TAA, bloom, tonemapping, sky, auto exposure, the rest | ~3 | post-processing |

A/B at the same resolution:

| Run | fps | ms a frame |
| --- | --- | --- |
| as shipped | 27.7 | 36 |
| no clouds (`SIM001_CLOUDS=0`) | 39.9 | 25 |
| a tenth of the trees and plants (`SIM001_TREE_FRAC=0.1`, `SIM001_PLANT_FRAC=0.1`) | 37.1 | 27 |
| both | 55.4 | 18 |

### The CPU: the forest is 280 000 entities

The valley has **39 131 trees and 8 274 saplings and shrubs**, and each tree is about six entities
(near wood and cards, mid wood and cards, a far solid, a distant one, each with its visibility range).
Bevy checks each of them against each view every frame (the camera and the shadow cascades):

| Main world, PostUpdate | ms a frame |
| --- | --- |
| frustum and inherited-visibility checks (`check_visibility_cpu_culling` and its parallel loops) | ~21 |
| material specialization and change checks (`check_entities_needing_specialization`, `mark_meshes_as_changed...`) | ~8 |
| visibility ranges | 4.3 |
| the sun's mesh visibility (`check_dir_light_mesh_visibility`) | 4.0 |
| bounds (`calculate_bounds`) | 3.4 |

(Over the four worker threads; the main thread waits about 25 ms a frame for them.) The flight
model is under 1 ms. On the render thread, recording the shadow passes costs about 21 ms a frame
across its threads, again mostly the forest.

## What to change, biggest first

1. **The clouds (about 11 ms of GPU).** March them at a quarter of the resolution (half each way) and
   rebuild the full picture over frames with the motion vectors, as game engines do; a sixteenth of
   the pixels each frame (checkerboard) is the next step. They are 1700 to 3300 m up and change
   slowly. Measure: `clouds_march` under 2 ms.
2. **The forest (about 9 ms of GPU, most of 30 ms of CPU).** Draw it by tile, not by tree: one entity
   per tile, LOD and material, with an instance buffer (or a merged mesh for the far and distant LODs),
   and the near LOD only in the tiles round the camera, streamed as the grass already is. The CPU then
   culls hundreds of tiles, not 280 000 entities, and the shadow passes record hundreds of draws.
   Measure: PostUpdate under 3 ms, the shadow encoding under 3 ms. The ray tracer (Solari) keeps its
   own instances (`RaytracingMesh3d`), which this must not change.
3. **The light probes (about 3 ms of GPU).** The sun does not move: build the sky's radiance and
   irradiance maps once (and again when the sun or the weather changes), not every frame.
4. **The foliage drawn twice (part of the 6 ms prepass).** The alpha-tested cards are shaded in the
   prepass and again in the main pass. Leave the far LODs out of the prepass, or let the main pass test
   against the prepass's depth (equal) with no alpha test.
5. **Shadows.** The far cascades change little: update them every few frames, and draw only the
   proxies in them.

With 1 to 3, the demo flight should hold 60 fps at today's scale with a few ms to spare; 4 and 5 are
the headroom, and the way to a higher scale.

## The tests: the spec framework plans more than the tests run

CI's 1020 tests take 414 s on a 4-core runner. The slowest are the acceptance suites (44 to 145 s).
In the Towers suite **89 % of the time is the expectation framework planning the tests**
(`expectation_story::plan`, its flow `Explorer`: `Condition::implies`, `is_satisfiable`, cloning
`BTreeMap`s of constraints); the games take the other 11 %. Each suite test plans again (nextest
runs each test in a process of its own), and several tests in a crate run the same suite.

6. **In the expectation framework** (its own repository): make the planner cheaper (no clones of the
   constraint maps in `implies`; memoize what a condition implies), and cache a plan on disk by the
   hash of the specs, so that the second test of a suite does not plan again.

**Done here (2026-12-26, branch fast-tests)**, without the framework: each suite plans only its own
section (`tools/section_suite`; the tests are the same, which its ignored tests compare), a suite runs
once for its results and its pictures, and CI runs `cargo test`, not nextest, so the tests of a crate
share one Alpine Valley. Left: the Towers section still takes ~30 s of CPU to plan. `coverage_plans`
searches 5000 states from the start of each page, and could stop when it has a route to each of the
page's own expectations.

## Not measured yet

- The ray-traced mode (`--raytrace`, Solari), where the upscaler and the ray tracer are the cost.
- The Towers server with its ten SITLs, the commander app, and the ground station (whose battlefield
  latency has its own plan, `plans/battlefield-latency.md`).

## Done (2026-11-29, branch perf-engine)

Measured the same way as above (the GPU per frame from Metal System Trace, filtered to the sim's
own passes; both runs with the automatic scale):

| | Before | After 1, 2, 3 and 5 |
| --- | --- | --- |
| GPU a frame | 36.1 ms | 20.0 ms |
| frame rate (traced runs) | 26.4 fps | 47.5 fps |
| main thread a frame | ~30 ms | 12.4 ms |
| `clouds_march` | 11.4 ms | 3.3 ms |
| light probes | 3.2 ms | 0 |
| main pass / prepass | 11.9 / 6.8 ms | 8.3 / 4.3 ms |

1. **Clouds** (`clouds.rs`): each frame marches one half-size pixel in four, in turn; a resolve pass
   reprojects the others from the frame before (the cloud's distance, the camera's and the wind's
   move), clamped to the marched pixels round them.
2. **The forest** (`scatter.rs`, a module of its own for the village and other scenes): a tile grid;
   streamed layers spawn a tile's entities only near a camera; far tiles are one merged mesh each.
   The forest's 280 000 entities are about 70 000 now (it is compact: 39 000 trees in 172 tiles).
3. **The sky's light** (`skylight.rs`): built for two seconds after loading, then kept;
   `SkyLight::rebuild` builds it again.
5. **Shadows:** what is beyond the full trees (outside the 150 m cascades) casts no shadow, so it is
   not checked against the cascades. Caching the far cascades is not possible in Bevy as it is.

**4, the foliage drawn twice, is not done.** A `StandardMaterial` extension whose main pass (after a
depth prepass) tests depth `Equal` and drops `MAY_DISCARD` turned the whole frame black on Metal,
though each half alone renders (Equal alone: no gain; no discard alone: solid cards). wgpu warns that
Bevy's vertex position is not `@invariant`, which `Equal` needs. Next: find out why the two together
blacken the frame (a NaN into the auto exposure is the first suspect), or make the full trees lighter
(19 000 triangles each, drawn in the prepass, the main pass and the shadows).

## The three scenes (2026-11-29, branch scenes)

`--scene valley|village|winter` (the sim and `sim001_view`). The benchmark holds five views for
8 s each and logs their frame times (`capture`):

```
SIM001_SCALE=1.0 SIM001_SETTLE=8 sim001_view --scene SCENE --capture DIR \
  --at overview=280,140,330,650,5,760,55 --at street=540,2,660,700,4,740,65 \
  --at lift=640,60,680,1080,90,1150,55 --at field=-20,2,-150,60,20,300,60 \
  --at forest=-300,3,300,-500,10,520,60
```

At half scale (1600×900) every view holds the display's 60 fps but the forest (56 fps) and the
empty valley's overview (55 fps); the window is paced by the display (macOS's compositor, even with
vsync off), so the headroom shows at full scale (3200×1800), mean ms a frame:

| View | valley | village | winter |
| --- | --- | --- | --- |
| overview of the town | 32.9 | 24.0 | 23.8 |
| street | 33.9 | 23.6 | 19.0 |
| lift | 26.3 | 24.5 | 24.3 |
| field | 27.6 | 27.1 | 26.1 |
| forest | 34.0 | 33.7 | 32.6 |

The town costs little (its 60-odd buildings are cheaper than the meadow and trees they replace).
The cost is foliage: the forest view is the dearest everywhere, and the meadow's grass is most of the
difference between the summer and the winter street (33.9 or 23.6 against 19.0 ms). So the next
work is 4 above (foliage shaded twice) and the grass.

## The tool, and the foliage lit once (2026-11-29, branch perf-foliage)

`tasks bench` (`tools/tasks/src/bench.rs`) runs the benchmark above for each scene and puts the
views side by side; `tasks bench --gpu` runs it under Instruments and splits each view's GPU time by
pass (Bevy's own pass timers time only the CPU on Apple's GPUs, and Instruments cannot attach to a
running viewer here, so it launches it; about nine minutes a scene). See
`domains/visualization/README.md`.

**4 is done** (`cards.rs`): the needles', leaves' and grass's cards are a `CardMaterial`, whose main
pass draws where its depth equals the prepass's, with no cut, so each leaf is lit once and the GPU's
hidden-surface removal works. The black frame of the first try was the depth test failing: the two
passes put a vertex at slightly different depths. Bevy's vertex position is now `@invariant` (the
shader sources are patched as they load), and the picture looks the same as before, even
close up. `SIM001_CARDS=cut` draws them as before.

Full scale, mean ms a frame, before (`SIM001_CARDS=cut`) and after:

| View | valley | village | winter |
| --- | --- | --- | --- |
| overview | 31.8 → 26.9 | 23.5 → 21.5 | 23.4 → 21.4 |
| street | 32.2 → 27.5 | 22.9 → 21.9 | 19.0 → 18.9 |
| lift | 25.6 → 23.9 | 24.1 → 22.8 | 24.0 → 22.9 |
| field | 27.6 → 25.6 | 26.8 → 24.9 | 26.0 → 24.4 |
| forest | 32.3 → 29.2 | 33.0 → 29.3 | 32.1 → 28.6 |

### Where the GPU goes now, and the clouds capped (same branch)

`tasks bench --gpu`, with the cards lit once, ms a frame at full scale: the main pass 6 to 12.6, the
prepass 2.5 to 9.4 (the forest view 9.3 in every scene, the valley's meadow 8.9: the cards' cut is
still in the prepass), and `clouds_march` 7 to 9 in every view with much sky in it. The meadow is
about 5 ms of the main pass and 6 of the prepass (the valley's street against the winter one).

The clouds were marched on a grid half the view's size each way, so a bigger view marched more of
them: 1600 by 900 at full scale, four times what the sim's usual half scale needs. They are soft, so
the grid is now at most 960 wide (`clouds::divisor`): the same as before at half scale, a quarter of
the work at full scale, and the picture is the same but for a slightly softer wisp. Full scale, mean
ms a frame (cards lit once, then also the clouds capped):

| View | valley | village | winter |
| --- | --- | --- | --- |
| overview | 29.2 → 26.0 | 22.4 → 20.3 | 22.3 → 20.1 |
| street | 28.0 → 26.5 | 22.7 → 19.1 | 19.7 → 16.7 |
| lift | 24.3 → 18.2 | 23.3 → 17.2 | 23.5 → 16.7 |
| field | 26.1 → 21.2 | 25.8 → 20.8 | 25.3 → 19.2 |
| forest | 29.5 → 24.8 | 29.5 → 24.9 | 29.5 → 24.6 |

## Impostors for the middle distance (2026-11-29, branch perf-impostors)

The clouds' cap above missed #175 (it was merged before that commit was pushed); it is in this
branch.

From 90 to 700 m a tree is now an impostor (`impostor.rs`, `impostor.wesl`): each of the 16 spruce
and aspen variants is drawn beforehand, on the CPU while the loading screen shows (about a second on
all cores), from 8 directions round it at 0°, 20° and 40° above it, into a layer of a texture array:
its colour, and its normals in its own frame. In the view the tree is one quad that turns about the
vertical to face the camera and shows the picture taken from nearest the camera's direction, lit by
those normals and drawn lit-once like the cards. A picture from above is the oblique projection of
the tree onto the upright plane through its axis, so the upright quad covers what the tree would.
The pictures are taken of the full trees, so the treeline is fuller than the reduced trees' (which
had a tenth of the branches). The ray-traced view and the snags keep the reduced trees.
`SIM001_IMPOSTORS=0` draws the reduced trees, to compare.

With the impostors the full trees hand over at 90 m, not 140: the forest view went 22.3 → 16.7 ms
and the pictures look the same. Trees between 90 and 150 m no longer cast into the sun's shadow
maps (a few pixels each, under their neighbours' crowns).

The meadow was not what it looked like: with the solid meadow off the valley street is unchanged,
and the grass cards cut back to 7 m save under 1 ms. The valley's "street" is in the woods (there is
no town in that scene), and its cost is the full trees round the camera.

Full scale, mean ms a frame, master (no clouds cap, no impostors) and this branch. 16.7 is the
display's 60 Hz: those views are now paced, not drawn, at that.

| View | valley | village | winter |
| --- | --- | --- | --- |
| overview | 27.1 → 17.3 | 21.6 → 16.8 | 21.4 → 16.7 |
| street | 27.5 → 22.1 | 22.0 → 17.9 | 18.8 → 16.7 |
| lift | 24.0 → 16.7 | 23.0 → 16.7 | 22.7 → 16.7 |
| field | 25.4 → 18.4 | 25.0 → 18.0 | 24.3 → 16.7 |
| forest | 29.5 → 16.7 | 29.5 → 16.8 | 28.6 → 16.7 |

Next: the benchmark should report GPU time as well as frame time, now that most views are held at
the display's rate (`--gpu` does, slowly); the full trees round a camera in the woods (valley street,
22 ms) are the dearest left.

## The winter town back under budget (2026-12-01, branch town-perf)

The ski town grew to 184 houses with chimneys, smoke, icicles, bulbs, furniture, people and traffic,
and the winter views slipped under 60 Hz. Every view is now at the display's rate even at full
scale, so the views were timed at `SIM001_SCALE=2` (`capture` takes up to 2 now: it supersamples,
loading the GPU past 60 Hz), and `capture` logs what each view draws: the camera's mesh entities,
their batches and triangles, and the same for each of the sun's cascades
(`SIM001_DRAWS_BY_NAME=1` names the dearest parts).

Where the time went, winter, at the aerial view over the square: the sun's two cascades drew 3 400
entities and 2.2 M triangles (switching the shadows off saved about 2-3 ms), the smoke was 1 100
alpha-blended quads, each its own draw (about 1 ms), and the town-wide merged meshes (furniture,
fences, bulbs, icicles) were drawn whole wherever a corner of them was seen. People and traffic
cost almost nothing (hidden past 700 m, they are a few hundred entities).

What changed:

- **The mountain's shade** (`shade.rs`). On a December afternoon the sun is 6° up behind the ridge
  and the town is in its shadow. A thing standing wholly in that shade can only throw its shadow
  onto ground the mountain already shades, so it is taken out of the shadow maps
  (`NotShadowCaster`); what moves out of the shade (a walker, a car, a plane) is put back. The
  shade is a grid built with the coarse sun terrain (how high the shade reaches at each spot,
  swept from the sun's side), and the coarse terrain itself keeps only the ground the sun reaches:
  540 k → 119 k triangles. Cascade 1 went from 2 762 entities and 1.3 M triangles to 83 and 0.2 M.
- **Town-wide meshes in 128 m tiles** (`mesh_util::tiles`, `model::spawn_tiled`): furniture,
  fences, snow banks, bulbs, chimneys, icicles, lakeside, mountainside. The camera skips the tiles it
  does not see, and the shade takes whole tiles out of the shadow maps.
- **The smoke in a dozen meshes** (`rooftops.rs`): the puffs are written each frame into one mesh a
  step of alpha (blended puffs of one colour look the same in any order), not a thousand entities.
- **The terrain bake** (`terrain::gradient_noise`): the lattice gradients' sines and cosines were
  most of it; each thread keeps the last 16 k (the same numbers). Bake 24.4 → 18.4 s, ready
  30.5 → 23.7 s.

Mean ms a frame at `SIM001_SCALE=2` (before → after, two runs each, back to back):

| View | winter | valley |
| --- | --- | --- |
| aerial (over the square) | 18.6 → 17.0 | 16.8 → 16.7 |
| high (the whole town) | 20.1 → 19.1 | 18.1 → 17.4 |
| low (the square) | 18.9 → 17.1 | 17.5 → 17.1 |
| street | 19.2 → 18.0 | 20.2 → 20.9 (noise: one run had a build beside it) |

At `SIM001_SCALE=0.5` every view is at the display's 60 Hz before and after; the winter 95th
percentiles went from 18.2-18.4 ms to 16.9-17.1 ms. What the winter views draw, before → after:

| | aerial | high | low | street |
| --- | --- | --- | --- | --- |
| camera entities | 4 449 → 3 767 | 5 989 → 5 098 | 3 145 → 2 745 | 4 658 → 4 056 |
| camera triangles | 2.02 → 1.81 M | 2.41 → 2.36 M | 1.82 → 1.48 M | 2.17 → 2.14 M |
| alpha-blended draws | 1 091 → 11 | 1 423 → 11 | 740 → 11 | 1 025 → 11 |
| cascade 0 entities / triangles | 594 / 0.85 M → 9 / 0.13 M | 28 / 0.59 M → 9 / 0.13 M | 755 / 1.01 M → 10 / 0.13 M | 826 / 1.07 M → 9 / 0.13 M |
| cascade 1 entities / triangles | 2 762 / 1.32 M → 83 / 0.20 M | 2 706 / 1.36 M → 106 / 0.23 M | 2 713 / 1.51 M → 57 / 0.19 M | 3 069 / 1.64 M → 115 / 0.26 M |

The tiles add draws to the camera (a few hundred: 128 m tiles were a little faster than 256 m), and
the pictures are the same, the smoke included (its quads keep the normals they had).

Next: the camera's own draws in the high view (the houses, a mesh a size, and the bulbs, 330 k
triangles of spheres), and the summer valley's street in the woods.

## The houses and the bulbs (2026-12-01, branch town-perf-2)

The views (`--at`, as in the winter-town section): `aerial=470,90,560,700,0,760,50`
`high=300,300,400,700,0,800,55` `low=590,35,640,640,0,720,55` `street=480,6,600,640,2,690,60`.

First, what each part could save at most, at `SIM001_SCALE=2` with them left out (winter, alternating
runs): without the houses the high view drew 400 fewer batches, without any bulbs 330 k fewer
triangles, and each was worth well under a millisecond (about 0.5 ms for the bulbs; the runs swung
by 4 ms with another session's load, so no closer than that). The houses have almost no
triangles (a dozen thousand for the whole town), so a distance LOD of their detail has nothing to
take: their windows and frames are in the textures, and only the lodges' balconies are geometry.
What they cost is draws: one entity a wall, a roof and a balcony, each of its own size, about 450.

What changed:

- **Houses merged by material into the town's tiles** (`mesh_util::ByMaterial`, `field`): every
  house is placed into one world-frame mesh a material (walls of each look and tint, the roofs, the
  balconies), cut into the 128 m tiles of #204. About 450 entities → about 100 (93 at the aerial
  view, 117 at the high), the same triangles. The shade takes whole tiles out of the shadow maps
  as before.
- **Far bulbs as tetrahedra** (`festive::far_bulb_mesh`): the bulbs are tiled by the bulb, each
  tile drawn twice with an abrupt `VisibilityRange` on its box's middle: octahedra (8 triangles)
  nearer than 320 m, tetrahedra (4) beyond. Past 320 m from a tile's middle every bulb of it is
  under a pixel at full scale (a test checks it, gold bulbs included), so only how much of the
  screen a bulb covers shows: the tetrahedra reach `sqrt(3/2)` further, which makes their surface
  (four times their mean shadow) the octahedra's. The far ones are not ray traced. Holiday-light
  triangles at the high view: 328 k → 164 k.

Rejected: fewer bulbs far off (a string's gaps show at 1 px), points (Metal draws them one pixel
whatever the scale), and impostor billboards (a shader for half of 0.5 ms).

Mean ms a frame at `SIM001_SCALE=2`, winter, four alternating pairs (before → after; another
session's simulator shared the GPU, and its runs swing the means by 3-5 ms, so only the quiet runs
are worth comparing):

| View | mean of 4 | pair by pair |
| --- | --- | --- |
| aerial | 17.2 → 17.1 | 18.0/17.8, 17.4/17.2, 16.6/16.7, 16.7/16.7 (at the 60 Hz cap in quiet runs) |
| high | 19.4 → 19.3 | 20.4/20.1, 19.2/19.2, 19.0/18.9, 19.1/18.8 |
| low | 17.5 → 17.4 | 18.2/18.1, 17.7/17.1, 17.1/17.1, 17.1/17.1 |
| street | 18.4 → 18.1 | 19.2/19.1, 18.8/17.8, 17.8/17.7, 17.9/17.7 |

The gain is small, about 0.1-0.3 ms, at the edge of the noise. The valley's three pairs moved with
the load (its street 17.9 → 21.7 over the runs, before and after alike); its high and aerial views
stay at the 60 Hz cap. What the views draw, before → after:

| | aerial | high | low | street |
| --- | --- | --- | --- | --- |
| winter camera entities | 3 760 → 3 544 | 5 103 → 4 802 | 2 743 → 2 592 | 4 076 → 3 871 |
| winter batches | 1 720 → 1 505 | 2 231 → 1 939 | 1 443 → 1 294 | 1 866 → 1 669 |
| winter triangles | 1.81 → 1.78 M | 2.36 → 2.20 M | 1.48 → 1.48 M | 2.14 → 2.12 M |
| valley batches | 1 479 → 1 283 | 1 938 → 1 672 | 1 228 → 1 095 | 1 690 → 1 512 |

The pictures at `SIM001_SCALE=0.5` are the same, the lights at dusk included: the differences are
the moving cars, walkers and smoke, as between two runs of the same build (0.01-0.1 % of pixels
off by more than 48 levels, either way), and the count of bright pixels in the high and aerial
views is the same within a run's noise.

So the houses and the bulbs were not where the high view's time goes. What is left there is the
unnamed 1.4 M triangles (terrain, trees, impostors) and the town furniture (190 tiles, 0.36 M).

## Shops on the main street (town-shops)

The ground floors round the square and along the main street became shops (`village::Shopfront`,
`furniture/shops.rs`): fronts, names, awnings, hanging signs, café tables, racks and tubs. They are
built with the rest of the furniture, one mesh a material cut into the 128 m tiles. Every small
part goes into a second mesh of its material that casts no shadow (`Parts::quiet`). Only the
awnings, the name boards and the parasols cast shadows. These are the batches and triangles each
view adds, at `SIM001_SCALE=0.5` (`capture`'s draw stats, camera only):

| View | winter batches | winter tris | summer batches | summer tris |
| --- | --- | --- | --- | --- |
| street `480,6,600,640,2,690,60` | 1 664 → 1 729 | 2 116k → 2 127k | 1 508 → 1 565 | 1 685k → 1 701k |
| east_row `698,1.7,754,735,1.6,744,60` | 1 681 → 1 721 | 1 438k → 1 445k | 1 676 → 1 700 | 1 360k → 1 369k |
| konditorei `675,1.7,742,691,1.4,733,55` | 1 603 → 1 624 | 1 611k → 1 620k | 1 574 → 1 590 | 1 460k → 1 468k |
| west `576,1.7,703,545,1.6,692,60` | 2 235 → 2 270 | 3 594k → 3 599k | 2 176 → 2 201 | 3 485k → 3 486k |

The sun's cascades change by a few batches at most. Frame times stayed at the 60 Hz cap while the
machine was quiet. Builds from other sessions made the later timing runs noisy, for both builds.

## House facades (house-facades)

The houses' walls are cut into cells a bay wide and a storey high (`building::house_dressed`),
each laid from one cell of its look's atlas (`facade`): a column per palette (timber, frame and
shutter colours, the cut of the windows) and a row per kind of cell (blank wall, a window with its
room dark, lit, curtained or lamp-lit, shutters open or shut), for the ground floor and the floors
above. So each look has one wall material instead of three, and the lodges' balustrades are one
more (alpha-masked sawn boards). The atlases are 1536 texels wide (chalets 4320 high, lodges 2160),
the light atlases half that, made on every core at start (about 0.3 s more). Houses no longer share
meshes (each has its own cells), which costs a few thousand vertices. `capture`'s draw stats at
`SIM001_SCALE=0.5`, camera only, before → after:

| View | winter batches | winter tris | summer batches | summer tris |
| --- | --- | --- | --- | --- |
| street `480,6,600,640,2,690,60` | 1 815 → 1 802 | 2 190k → 2 221k | 1 643 → 1 617 | 1 766k → 1 793k |
| aerial `470,90,560,700,0,760,50` | 1 612 → 1 598 | 1 834k → 1 862k | 1 383 → 1 357 | 1 391k → 1 418k |
| lane `585,1.7,962,640,4,982,60` | 1 302 → 1 294 | 1 324k → 1 327k | 1 231 → 1 229 | 1 233k → 1 239k |
| close `618,1.7,978,630,5,967,50` | 1 556 → 1 537 | 2 366k → 2 378k | 1 441 → 1 428 | 2 090k → 2 105k |

Every view stayed at the 60 Hz cap.
