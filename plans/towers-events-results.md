# Towers events: what the arena says

## Taskings (2026-11-30)

Built: `Tasking` (a tower's points times a factor from `from` to `until`, told to both teams at
`told`, a minute before), `Game::points_now`, `TeamView::taskings`; `Rules::taskings` (on in
`Rules::v4()`) makes the arena draw two a game, on towers both teams can fight for (not a home
tower), from 2 minutes in, ×3 (`tasking_factor` to try others). Spec: `25-taskings.expect`.

The commander's reaction: a tower is valued at its tasked points; a tasking on a tower the team
does not hold pulls the nearest drones, up to a weight of 2, that can be there before it ends;
the lookahead's model scores a tasked tower at its factor only while the tasking runs; and advice
does not move a drone off a tasked tower. `Commander::blind_to_taskings` sees no taskings at all
(nor do its advisors), for measuring.

**What heeding is worth**, the heeding commander against the blind one, both sides of 100 seeds
(v4 rules):

| Reaction | Valley ×3 | Valley ×5 | Chain ×3 |
| --- | --- | --- | --- |
| None (first version: no drone was ever free, so a tasking changed nothing) | +0.00 | | |
| One drone at the tasked tower | +0.07 ± 0.10 | | +0.00 |
| Weight 2 in time, lookahead **off** | **+0.24 ± 0.10** | **+0.36 ± 0.10** | −0.02 |
| The same with the lookahead on | −0.12 ± 0.10 | −0.05 ± 0.10 | −0.02 |
| The lookahead alone (knowing when taskings run) | +0.01 | +0.02 | +0.00 |

Held time of the tasked tower during its tasking (50 games, heeding against blind): lookahead on
39 % against 10 %; off, 67 % against 7 %.

- **Taskings make reaction pay**, by +0.24 to +0.36 on the valley, for a commander whose reaction
  is one plan. On the chain one tower of eleven is too small a share to matter.
- **The default commander's two planners undercut each other**: the reaction moves drones, the
  lookahead plans the rest of the team as if nothing changed, and together they lose a little. A
  model that reasons about the whole team at once has an edge here that the baseline does not: the
  test the event is for.
- Kept in v4 at ×3 on contestable towers; today's game has none.

## Weather fronts (2026-11-30)

Built: `Front`, a storm cell (radius 150 to 250 m, cloud base 30 to 50 m, visibility 80 to 150 m)
that drifts with the game's wind for two to four minutes from 2 minutes in; `Game::weather_at`
gives the worse of the game's weather and any front over a point, and sight uses it at the eye and
at the drone. Both teams get the forecast at the start (`TeamView::fronts`: the place, and the
start and end off by up to 30 s). `Rules::fronts`, on in v4; the arena draws one a game. Spec:
`26-fronts.expect`. No captain reacts to a front yet: it is for the models under test.

## Faults (2026-11-30)

Built: `FaultKind` (battery: 30 % of a full battery at once; GPS: counts in no circle; link: cut
for 30 s, no relay), `Game::fail`, a plan of faults that come due, `OwnDrone::fault` (what the team
last heard: a quiet or cut-off drone does not tell); a swap or a new airframe repairs it.
`Rules::faults`, on in v4; the arena gives three drones in ten one fault a game, at a time and of a
kind drawn. The commander brings home (lands, where there is a swap) a drone that reports a GPS
fault; `Commander::blind_to_faults` does not. Spec: `27-faults.expect`.

## The three together (valley, v4, 40 seeds, the v4 population and 24 mixes)

| | No events | Taskings, a front, faults |
| --- | --- | --- |
| Equilibrium | two hunters 50 %, raid, hunter 47 %, commander 3 % | raid, hunter 100 % |
| Within 0.05 of the best | 6 | 2 |
| Cycle share | 27 % | 22 % |

What the exploiters gain (120 tries on 12 seeds, judged on 40 new seeds), and on their own seeds:

| Target | No events | All three |
| --- | --- | --- |
| raid, hunter | +0.93 (own +1.21) | +0.80 (own +1.38) |
| two hunters | +0.69 (own +0.91) | **+0.28** (own +0.55) |
| balanced, hunter | +0.75 (own +0.86) | **+0.00** (own +0.58) |
| commander | +0.83 (own +1.24) | **+0.34** (own +0.76) |
| tactician | +1.18 (own +1.46) | +1.22 (own +1.30) |

Heeding against blind, the default commander (lookahead on), both sides of 100 seeds, all events
on: faults −0.01 (valley) and −0.00 (chain); taskings −0.02 and −0.01.

- **A plan fitted to some games holds up worse on new ones** with the events: the gap between an
  exploiter's own seeds and new seeds widens (balanced, hunter: +0.58 on its own, 0.00 on new),
  and three of five targets lose most of their exploitability. That is the property wanted (a
  fixed answer cannot count on the game it was fitted to), but part of it is variance: a noisier
  game is harder to fit on 12 seeds. More training seeds would tell the two apart.
- **The fixed population's equilibrium narrows** (one formation, not three), so the events do not
  widen the table of fixed strategies.
- **The default commander gains nothing from heeding** taskings or faults with its lookahead on;
  without it, taskings were worth +0.24 to +0.36 (above). A GPS fault touches about one drone a
  game, and the commander would bring a faulty drone home soon anyway.
- What the events test is a captain that reasons about the game as it changes, which neither the
  formations nor the default commander do. Next: train the exploiters on more seeds (to separate
  robustness from noise), and a captain that plans the whole team with the events (the lookahead
  with the tasking in its model, the front in its sight, the fault in its drones).

## Robustness or noise: exploiters trained on 40 seeds (2026-11-30)

The same search, 120 tries, trained on 40 seeds instead of 12, judged on 40 new seeds (valley, v4):

| Target | No events | All three events |
| --- | --- | --- |
| raid, hunter | +0.55 | +0.73 |
| two hunters | +0.92 | **+0.41** |
| balanced, hunter | +0.90 | **+0.23** |
| commander | +0.86 | +0.89 |
| tactician | +1.22 | +1.22 |

- With enough training seeds, **two of the formations are still much harder to exploit with the
  events on** (two hunters and balanced with a hunter): that part is robustness, not noise. The
  commander's drop with 12 training seeds (+0.83 to +0.34) was noise: with 40 it is +0.89.

## The commander's two planners (valley, v4, all events, both sides of 100 seeds)

| | Margin |
| --- | --- |
| No lookahead, heeding taskings, over no lookahead, blind | **+0.36 ± 0.10** |
| No lookahead, heeding, over the default commander (lookahead on) | −0.17 ± 0.10 |
| The default commander heeding, over the default blind | −0.02 ± 0.10 |
| The same, the lookahead doing the reacting (no pull, a lower bar for tasked proposals, 0 or 10) | +0.03 to +0.04 |

- Reacting to a tasking is worth +0.36; the lookahead is worth more than that (+0.17 on top); but
  the two do not add up: the lookahead plans one drone's change at a time and the reaction moves
  several, and each undoes the other. **The captain these events call for plans the whole team
  with them in its model** (several drones at once, a tasking's timing, a front's cloud, a drone's
  fault): a new captain to build, and the kind of reasoning the test is for.
