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
- **The tests:** CI's nextest log (each test's time), and macOS `sample` on the slowest suite.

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
