# Towers in the Alpine Valley

Status: all seven steps are built: 1 (the place's map), 2 (the draw), 3 (scouting), 4 (the
search), 5 (balance), 6 (height above the ground) and 7 (on screen). The owner's choices are from
2026-12-03.

Step 2 as built: a tower needs 60 m (65 m since step 6) of dry open ground round it, a base 40 m and level ground;
towers stand 300 m or more from each base and 250 m from each other, within 1.1 km of the centre.
The twins are two depots and two pairs of outposts, and the middle tower is the spire.

Step 3 as built:
- A tower or a base is seen as a low drone is.
- A drone in a radio shadow keeps what it finds and tells its team once back in contact. Without
  this, the enemy base (inside its home tower's radio shadow) and the enemy's towers could never
  be found.
- A team's view keeps every tower at its number in the game, with `found`. A tower not found
  has no name, place or holder.
- The server refuses an order to take a tower the team has not found.
- `Rules::season` is summer or winter. The ground is the same in both: the world's terrain does
  not ask the season, and 99 % of the trees near the field are conifers.

Step 4 as built (`search.rs`):
- The commander splits the ground that has room for a tower into parts of 150 m, but for what
  is within 300 m of its own base. A drone with no found tower to take flies high to the nearest
  part that no drone has looked at, and no other drone searches. The drones with the least
  battery choose first. Once every part is looked at, the search begins again.
- A drone goes on searching until the team has found every tower.
- With scouting, `Belief` knows only the towers the team has found. The enemy drones start
  anywhere a base can be, 1.2 km or more from the team's own base.
- 40 headless games (`towers games --place alpine --swap`): every game is won; towers are found
  and taken. Games end on the score in 185 to 260 s, about a third of the clock: step 5 tunes it.

Step 5 as built (`Rules::alpine()`, `Ground::draw`; `expectations/09-towers/alpine/06-scale.expect`):
- A game lasts 900 s, batteries last half as long again (225, 360 and 450 s), and 2400 points
  win. Measured over 200 games each, at 900 s and batteries x1.5, the median game against the
  win score: 600 points 202 s, 1200 335 s, 1600 429 s, 2000 512 s, 2400 606 s.
- 2000 games (`towers games --place alpine --games 2000`, the same commander in both seats,
  each game a new seed) on the first draw: the Blue seat won 45.9 %. Blue's base was drawn
  first and Red's had to be 1.2 km from it, so Red's was nearer the edge (819 m from the middle
  against 690 m). The team with more of the field on its side searched longer: with the gap
  largest, it won 34 % of its games, and 61 % the other way round.
- The draw now:
  - picks a pair of bases at a time and keeps it only if the line halfway between them splits
    the open ground for towers (`Ground::room_for_towers`, leaving out 300 m round each base)
    into halves even to within 5 % (`Ground::halves`). As far from the middle of the field
    was tried first. It balanced the seats (50.9 %), but the team with more ground for towers
    on its side still lost (40 % against 62 % between the extreme quarters). No pair meets
    both rules, as the open ground does not lie round the middle of the field;
  - tosses a coin for which base is Blue's, so neither colour has a side of the valley.
- Then, 2000 games: the Blue seat won 49.4 % (target 50 % +/- 2.2 %). The median game was 598 s
  (66 % of the clock), and none ran to the clock. Nothing in the draw predicts the winner: no
  correlation is above the noise (|r| < 0.045). Not for the towers' closeness to each base,
  weighted by points, nor for the spire's (the twin error), the halves, or the bases' distances
  from the middle.
- The cost is variety. Few pairs of fields split the ground fairly: a base lands in the same
  field as the game before about one game in four, and the big field in the west has a third
  of the bases. A 10 % tolerance hardly changes that.

Step 6 as built (`expectations/09-towers/arduplane/03-alpine.expect`):
- Heights have three frames. The game's height is above the ground. ArduPilot's plans,
  telemetry and the executor's `h` are above the drone's home, which is the ground at its base
  spot. SITL's frame has its origin in the middle of the field. The ground station converts
  each way (`towers_ground::above_home`, `above_ground`).
- The server puts each drone on the ground of its base, holds the trees on the ground they
  stand on, and sends a downward rangefinder (`rng_1`) with each sensor packet. The AGENT patch
  takes `agl` from that rangefinder when it reads Good, and falls back to the height above home.
- ArduPilot 4.7.2's JSON backend copied `rng_1..6` from the wrong bits of the message, so the
  rangefinder never had data and no drone armed ("PreArm: Rangefinder 1: No Data").
  `ardupilot/patches/0003-json-rangefinder.patch` fixes that. The `RNGFND` parameters go to
  the per-drone file only in the Alpine Valley, so an ArduPlane built before the patch still
  flies the valley of Towers. Rebuild ArduPlane with the patches
  (`AGENT_EXEC=1 ardupilot/build_native.sh`).
- The AGENT envelope's fence is the place's field (plus 20 m), and its ceiling is raised by
  the highest ground of the field above the drone's home.
- The first SITL game crashed light quads into trees 11 times. The low way ran cell to cell,
  hugging the edge of the woods, and a quad aiming 70 m ahead cut the corners into the crowns.
  Now:
  - A low way keeps 5 m from every tree's crown (`Ground::path`, `WAY_CLEAR`). It is checked
    against the trees themselves, not the cells.
  - A way that winds more than twice the straight line plus 400 m round is no way, and the
    drone flies over the trees. Over 12 draws, 91 of 168 trips from a base to a tower have a
    low way. The old open-ground ways gave 92 such trips, and the rest of them wound up to 5 km
    round. Some bases stand in meadows with no gap 10 m wide: their light drones climb out.
  - A drone aims at the point 70 m on along its way only if the straight line to it is clear
    of the trees; otherwise it aims nearer, 10 m at a time.
- The second and third SITL games crashed 3 and 2 drones. The fixes:
  - A drone below the treetops climbs on a circle round the nearest point with room for it
    (`Map::room_to_climb`, 18 m more than its radius), if that is within 100 m.
  - A winged drone hovers up to 10 m over the tallest tree within 120 m of its base spot before
    it flies on the wing (`Preflight::over`, `takeoff_over`).
  - The heavy drone flies a circle of about 57 m at 20 m/s. It takes a tower low only if the
    tower's meadow has room for that circle and 35 m more; otherwise it takes it from above
    the trees. (With 13 m more, the sixth game's heavy circled a spire in a meadow 72 m round
    and strayed 81 m out, into a tree. The other drones keep 13 m.)
  - A tower needs 65 m of open ground round it (was 60). 70 and 75 left no fair draw. A home
    tower now needs that room too; it had only 20 m.
  - In the Alpine Valley the server's batteries, and ArduPilot's `BATT_CAPACITY`, `BATT_LOW_MAH`
    and `BATT_CRT_MAH`, are half as big again, as the game's are (`Rules::battery_scale`).
    Before, ArduPilot's battery failsafe sent drones home in the middle of a game, and one flew
    home low into the trees.
- The fifth game had no crashes (0 refused orders, Red won 4 towers to 2). The SITL suite's
  valley games had none either.
- 2000 headless games after these changes: the Blue seat won 51.6 %. But the spire's closeness
  now predicted the winner (r = +0.073; 46 % in the quarter of draws worst for Blue, 56 % in
  the best): more trips fly straight over the trees, so the spire's 5 % slack showed. The spire
  is now as far from both bases to within 1.5 % (`SPIRE_TOLERANCE`). Then, 2000 games: the
  Blue seat won 51.0 % (+/- 2.2 %), and the spire predicts nothing (r = +0.038).
- Open: the team whose base is farther from the middle of the field won 58 % of the quarter
  of draws where its base was farthest out, and 47 % where it was nearest (2000 games).
  Requiring both bases to be as far from the middle, to within 10 %, leaves no fair draw
  together with the even halves.

Step 7 as built (`expectations/10-launcher/01-launch.expect`):
- The launcher's TOWERS shows three places: THE VALLEY OF TOWERS, ALPINE VALLEY and ALPINE
  WINTER. The place goes to the commander app as `--place` in every seat.
- The commander app takes `--place` and `--draw`. With no `--draw`, each game in the Alpine
  Valley is a new one. It passes the place to the game server, the cockpit and the hidden 3D
  view, and keeps a picture of each place for the map (`assets/alpine`, `assets/alpine-winter`).
- The commander map, its overview and its chips show only the towers the team has found; a
  chip of a tower not found yet reads "?".
- `towers_view --place` draws the Alpine Valley as the sim does, in summer or in winter, with
  no arena. It puts each drone its height over the ground under it. The cockpit's team map
  reaches the edge of the place's field and shows only the towers found.
- The 3D view still draws no towers (neither place has them in 3D).

Towers today is played in a valley made for it (`recreation_towers::map`). That valley is
point-symmetric, has five towers that stand in the same places every game, and has three lanes.
This plan moves the game to the sim's own Alpine Valley, in summer and in winter. That place has
a town, farms, a lake, a railway and ski runs. Every game puts the towers and the bases in new
places, and a team has to find them.

## 1. The owner's choices

| Question | Choice |
| --- | --- |
| What does a team know at the start? | **Nothing** about the towers. A tower can stand on any open ground, and the teams search the whole valley. |
| How is a random game fair? | **Twin towers by flight time.** Each tower has a twin. Blue's base is as far from one as Red's base is from the other. One tower can stand as far from both. Then about 2000 headless games check the result. |
| Where are the bases? | In **random open fields**, a new pair each game, far enough apart. |
| Is the enemy's base known? | **No.** A team scouts for it like a tower. |

## 2. What the place gives the game

The game's map is drawn from the place by `sim001 --export-map`. This is the picture and the heights
at 10 m that the ground station already uses. Within 1.2 km of the airfield:

- **Ground.** It goes from −1 m at the lake to 25 m on the hills; 5 % of it is above 15 m. It is
  52 m at 1.5 km, where the mountains begin. A 2.4 km field fits on the valley floor, about four
  times as wide as the Towers field.
- **Cover.** Patchy woods with meadows between them, not one forest cut by lanes. There are no
  lanes. A drone that flies low keeps to open ground: meadows, roads, farm tracks, ski runs, the
  railway and the lake.
- **Obstacles.** There are houses, barns, the station, the lift's pylons and cables, and the
  railway's wires.
- **Heights.** A low drone flies at 16 to 20 m, and a high one at 55 to 75 m. Over hills of 25 m
  and trees of 20 to 30 m, both heights have to be **above the ground** below the drone, not above
  home.

## 3. The rules that change

These are new rules. Each gets an expectation page under `expectations/09-towers/` before it is
built.

1. **Place.** A game is played in the valley of Towers, as today, or in the Alpine Valley, in
   summer or in winter. `Rules` names the place, and a seed draws the game in it.
2. **Bases.** The draw picks two open fields, each big enough for a drone to take off and climb:
   open ground of `BASE_CLEARING` radius, and not steep. They are at least 1.2 km apart in a
   straight line. Each base has its home tower.
3. **Towers.** The draw picks pairs of twins on open ground where a drone can circle low: open
   ground of `TOWER_CLEARING` radius. Write `b(x)` for the flight time from Blue's base to `x`,
   and `r(x)` for the flight time from Red's base. Twins `A` and `B` have `b(A) ≈ r(B)` and
   `r(A) ≈ b(B)`, within 5 %. There can also be one tower with `b ≈ r`. Flight time is the time
   for a high flight in a straight line. A second check uses the low path over open ground.
4. **Scouting.**
   - A team's map has its own base and home tower, and nothing else of the field.
   - A team finds a tower or the enemy base when one of its eyes sees it. An eye is a drone,
     a tower that the team holds, or the team's base. The same rule applies as for a drone
     (`sees_drone`): within range, from above the trees, or along open ground.
   - Once found, a tower's place stays on the map. Its holder is as it was last seen, like an
     enemy drone.
   - The advice, the filters and the computer commanders see only what their team's map has.
5. **Scale.** A bigger field needs other numbers, to be found in the arena: the game's length,
   batteries, recharge, and how many towers. As built: 900 s, batteries ×1.5, 2400 points to
   win, and three pairs of twins plus one middle tower, which makes nine towers with the homes.
   Radio is not a problem: the MAVLink network reaches 5 km.

## 4. Steps

Each step is a PR. Headless comes first: fairness is measured there.

1. **The place's map.**
   - A `Ground` grid in `recreation_towers`, at 10 m, serialisable. Each cell has its height, open
     or wooded, the canopy height, water, and buildings.
   - The grid is baked from `visualization_world` and cached under `logs/`. The baker sits in the
     server's crate or in a small crate of its own, so that the game crate keeps no dependency on
     the world.
   - `Map` from a grid gives: open ground, `line_open` over the grid, a low path by A\* on open
     ground (in place of the lane graph), ground height, and the trees for the server's forest.
   - Unit tests, and an SVG of the map from `svg.rs`.
2. **The draw.**
   - Bases and twin towers from a seed (rules 2 and 3).
   - Pictures of 12 draws for the owner to look at.
   - Expectations: twins within 5 %, bases at least 1.2 km apart, every tower and base on open
     ground, and the same seed gives the same game.
3. **Scouting.**
   - Hidden towers and bases in `TeamView` and the seat protocol (rule 4).
   - The filters and advice read only the team's map.
   - Expectations: found by sight, never forgotten, holder as last seen, and the enemy base
     hidden until seen.
4. **The computer commander on an unknown map.**
   - A search mode. The commander keeps a belief over the open ground it has not seen, gives the
     scouts sweeps across it, and gives the rest tasks as towers are found.
   - Today's tactics are generalised from five known towers and three lanes to N towers found
     during play.
   - The lookahead and the advisors are adapted to towers that appear during play.
5. **Balance.**
   - `towers games --place alpine` over fresh seeds, with the same commander in both seats and
     the seats swapped.
   - Target: Blue's seat wins 50 % ± 2.2 % of 2000 games, which is two standard errors.
   - Also check that a draw's twin error does not predict who wins. If it does, tighten the
     tolerance, or add low-path time to the twin test.
   - Tune the numbers of rule 5 until games last 60 % of the clock or more.
6. **Height above the ground.**
   - The server sends a downward rangefinder in its sensor packet (`rng_1` of the JSON backend).
   - The AGENT patch takes `agl` from the rangefinder when it has a reading. It falls back to
     height above home.
   - Rebuild ArduPlane.
   - The ground station sends heights above the ground: the plan's height plus the ground at the
     drone and ahead of it.
   - The server's ground, buildings and trees come from the place.
   - Then the SITL suite plays one game in the Alpine Valley.
7. **On screen.**
   - `towers_view` draws the Alpine Valley with the game's towers in it, which needs no arena.
   - The commander app's map uses the place's picture and shows only what the team has found.
   - The spectator sees everything.
   - The launcher gets a place choice under TOWERS: THE VALLEY OF TOWERS, ALPINE VALLEY or ALPINE
     WINTER.

## 5. Risks

- **The commander (step 4) is the biggest step.** A weak searcher makes the balance numbers
  measure the searcher, not the map. Measure the balance with the same commander in both seats.
  That is fair whatever its skill.
- **Twins by straight-line time can still be unfair.** Cover, hills, and how many towers lie near
  each base all matter. Step 5's check is the judge, and the twin test is a filter before it.
- **Obstacles.** Wires and cables are thin. The server's obstacle model has to have them, or SITL
  drones fly through what the 3D view shows.
- **Winter.** The ski runs and the town's piste are open ground in both seasons. Winter changes
  how it looks, not the game.
