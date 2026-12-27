# Real-world maps

Besides the procedural Alpine Valley, the sim can fly real places built from free public data:

| Map | Place | Notes |
| --- | --- | --- |
| `cypress` | Cypress Island Airfield, Cypress Island, WA | Private gravel strip (about 690 m, 16/34) on a 290 m ridge in dense Douglas fir forest, with the San Juan Islands around it |
| `berkeley` | Park at the Berkeley Waterfront (formerly Cesar Chavez Park), Berkeley, CA | 90 acres of open dry grass on a peninsula in the bay, with the marina and the city beside it |

## Fly one

```bash
cd domains/teleoperation/console && cargo run --release -- --station --map cypress
```

The launcher downloads the map packs in the background when it starts, which takes a few minutes the first time. If you click LAUNCH before the place is there, it downloads that place first, with a progress bar, then starts. The station also downloads the place if the launcher has not. It starts ArduPilot SITL with its home at the place's pilot box, then opens the sim, the sensor feed and the console on that map. The sim can also fly a map on its own: `cargo run --release -- --map berkeley`.

## Where the data comes from

| Layer | Source | Resolution | License |
| --- | --- | --- | --- |
| Elevation | [USGS 3DEP](https://www.usgs.gov/3d-elevation-program), bare-earth lidar DEM | 1 m, resampled to 2 m | Public domain |
| Aerial photos | [USGS/USDA NAIP](https://naip-usdaonline.hub.arcgis.com/) | 0.3 m. The pack keeps 1 m over the whole map and 0.4 m within 800 m of home | Public domain |
| Near-infrared | NAIP band 4 | 1 m | Public domain |
| Runway, buildings, docks, land use | [OpenStreetMap](https://www.openstreetmap.org/) via Overpass | vector | © OpenStreetMap contributors, [ODbL](https://opendatacommons.org/licenses/odbl/) |

Trees, land cover and moored boats aren't downloaded. `domains/visualization/mapbuild` derives them from the photos:

- **Water:** near sea level and unvegetated, or very dark in near-infrared. Dark patches smaller than 0.5 ha are shadows and are dropped, which keeps inland lakes.
- **Trees:** a stronger vegetation signal (NDVI) than the image's typical land, darker than it, and textured like crowns where the signal is weak. The thresholds adapt to each region, because NAIP differs a lot between states and years: Berkeley's photos are far brighter than Washington's.
- **Paved:** neutral grey and unvegetated. Dry grass is just as unvegetated, but it's warm in hue. OSM runways and building footprints are drawn on top.
- **Tree placement:** trees are grown on a jittered grid inside the canopy mask. They're 5.5 m apart within 700 m of home, sparser further out (the photo carries the distant forest), and capped at 60,000. Heights and the conifer share come from `map.txt`.
- **Boats:** a slip along a floating dock has a boat if the photo is bright there, as long as the bright part is. Whether it sails is chance, the same on each build.

The buildings and docks come from OpenStreetMap:

- **Shape:** each outline is cut into a few boxes that follow it, so an L stays an L and a courtyard stays open. A building mapped in parts (`building:part`) is built from its parts, each with its own height.
- **Use:** house, apartments, hotel, office, shop, warehouse or shed, from the building's tags, else from the land use around it and its size. The use decides the look and the usual height.
- **Height:** `height` or `building:levels` if the map has them, which is rare (3% of Berkeley's buildings). The rest is a guess from the use and the size.
- **Docks:** piers and pontoons. In a marina they float, unless they're tagged otherwise.

## Add a place

1. Create `maps/<name>/map.txt`:

   ```
   title=My Field
   center_lat=...        # centre of the square to fetch
   center_lon=...
   size_m=5000           # side of the square (metres)
   home_lat=...          # the pilot box = ArduPilot home
   home_lon=...
   launch_heading=270    # degrees true
   tree_min_m=8          # tree heights grown from the canopy
   tree_max_m=20
   conifer_fraction=0.5
   ```

   Where OpenStreetMap is wrong or says too little, put it right with lines `osm.<way or relation id>=<key>=<value>`, such as `osm.32211451=building:levels=3`. Besides OSM's own tags, `mooring=alongside` on a dock puts big boats along it instead of in slips.

   `rocks.<number>=<lat>,<lon>,<radius>` makes the shore in that circle a wall of boulders, and `brush.<number>=...` grows low brush in its grass, where the aerial photo has dark patches. Nothing grows within 45 m of home.

2. Build it:

   ```bash
   cargo run --release -p visualization_mapbuild -- <name>
   ```

   This writes the pack in your data folder, with the ground station's map in its `console/`. Downloads are cached in your cache folder, so re-runs take seconds and a flaky server can't lose data. `--if-changed` leaves a pack that is up to date as it is. NAIP and 3DEP cover the US only.

   The USGS servers are often slow, and their gateway answers 504 to a picture that takes more than 40 s to draw. A tile that times out is fetched as four smaller ones (and those as four again). Any other failure is retried up to six times, with a longer wait each time. If it still stops, run it again: it goes on from what it has.

   | | Packs | Downloads |
   | --- | --- | --- |
   | macOS | `~/Library/Application Support/SIM001/maps/<name>/` | `~/Library/Caches/SIM001/maps/` |
   | Linux | `~/.local/share/sim001/maps/<name>/` | `~/.cache/sim001/maps/` |
   | Windows | `%LOCALAPPDATA%\SIM001\maps\<name>\` | `%LOCALAPPDATA%\SIM001\Cache\maps\` |

   All checkouts and the app share them. `SIM001_MAPS` puts them somewhere else. A pack is made again when its `map.txt` changes, or when the version of the packs does (`FORMAT` in `domains/visualization/mappack/src/lib.rs`: change it with what `mapbuild` makes).

3. Check the pack's `landcover_preview.png` against its `ortho_wide.jpg`. Brown is ground, green trees, blue water, grey paved, red buildings. If trees or water are off for the region, `MAPBUILD_PROBE="lat,lon;lat,lon"` prints the vegetation statistics around known spots to tune the thresholds in `classify()`.

## Beyond the square

A place can have scenery beyond its 5 km square: `berkeley` has San Francisco, the bridges and the hills round the bay. It is in `maps/<name>/far/`, small enough to be kept in git (1.3 MB), so nobody has to download it and it needs no new pack. A place without the folder ends at its square, as before.

| File | Contents |
| --- | --- |
| `far.txt` | Written by hand: two squares, a finer one (`near`, 32 km at 40 m) and a coarse one (`wide`, 80 km at 100 m) |
| `landmarks.txt` | Written by hand: the bridges and the towers you know the place by, with positions from OpenStreetMap and their published dimensions |
| `height_*.png` | Ground heights, 16 bit, in steps of 0.5 m from -10 m. [USGS 3DEP](https://www.usgs.gov/3d-elevation-program), public domain |
| `ground_*.jpg` | Aerial photos. USGS Imagery (NAIP), public domain |
| `cover_*.png` | Water, open, forest, park, and three densities of town. [NLCD 2021](https://www.mrlc.gov/), USGS/MRLC, public domain |
| `buildings.txt` | The buildings of 30 m and more, as oriented boxes. © OpenStreetMap contributors, ODbL |

`cargo run --release -p visualization_mapbuild --bin mapfar -- <name>` fetches all but the first two, after a change to `far.txt`.

The engine (`domains/visualization/engine/src/farland.rs`) puts it over the curve of the Earth, so the foot of a far shore is under the horizon as it really is. It grows houses and trees where the land cover has them (their places are not the real ones), and draws no cable thinner than about a pixel. Nothing there is solid.

## What's in a pack

| File | Contents |
| --- | --- |
| `pack.txt` | Home (lat, lon, ground altitude), the raster squares, credits. Written last: a pack with it is complete |
| `height.f32` | Ground elevation, metres above mean sea level, north-up |
| `ortho_wide.jpg`, `ortho_core.jpg` | The aerial photos (1 m and 0.4 m) |
| `landcover.png` | One class per pixel: ground, tree, water, paved, building |
| `trees.bin` | The trees grown from the canopy |
| `buildings.txt` | The buildings as oriented boxes, with their use, roof pitch and which boxes are one building |
| `docks.txt`, `boats.txt` | Stretches of dock and moored boats, as oriented boxes |
| `rocks.txt`, `brush.txt` | The boulders of the sea wall and the bushes: position and size |
| `runway.txt` | The runway, as an oriented box |
| `console/` | The ground station's map: the photo, a height grid and the georeference |

Beside `map.txt`, `preview.jpg` is a picture of the place from the air (16:9). The launcher shows it under Place, and the loading screen fills with it. It is tracked, unlike the pack. `domains/visualization/world/places/capture.sh` takes it; without one, the place has a plain tile and a plain loading screen.

Positions are metres north and east of home, the same origin ArduPilot uses, so the sim, SITL and the ground station all agree. The pack format is in `domains/visualization/mappack/src/lib.rs`.
