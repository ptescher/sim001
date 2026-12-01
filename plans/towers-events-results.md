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

## The whole-team planner (2026-11-30)

Built: `recreation_towers::Planner`. The default commander (lookahead off, blind to taskings)
gives the base orders (recharging, landing, defence, a GPS-faulted drone home); every 5 s the
planner asks the lookahead's model (`change_gains`) for the best change of one free drone's order,
applies it, asks again with that drone held, up to three changes a decision, each kept only if it
gains more than the margin; a change stands 30 s unless the commander takes the drone back. The
model now scores a tasked tower at its factor while the tasking runs, and values progress on a
bar at the tower's worth when the horizon ends. A front is not in it (the model has no sight).
`Planner::blind` plans without the taskings. "planner" and "planner, blind" are in the v4
population.

Tuning (valley, v4, all events, both sides of 60 seeds, the planner over the default commander):
margin 3 at 90 s −0.39; 20 at 45 s +0.39; 40 at 45 s +0.15; 40 at 90 s −0.05; 80 at 90 s +0.13;
10, 15, 20, 25 at 45 s: +0.44, +0.38, +0.39, +0.29; 20 at 30 s +0.15, at 60 s +0.36. Chosen: 15
points at 45 s.

Judged on 100 seeds the tuning never saw (2,000,000 and up), both sides:

| Planner over | Valley | Chain |
| --- | --- | --- |
| the default commander | **+0.24 ± 0.10** | +0.13 ± 0.09 |
| itself, blind to taskings | +0.03 ± 0.11 | +0.01 ± 0.09 |
| the tactician | +0.69 ± 0.10 | −0.39 ± 0.08 |

Its exploiter (valley, 120 tries on 40 seeds, judged on 40 new): **+0.66 ± 0.13**, against +0.89
for the default commander; the answer is again a quiet spread with a heavy drone at the centre.

- **Planning the team as a whole is the best captain so far on the valley** (+0.24 over the
  commander, and harder to exploit), and level-to-better on the chain, where the tactician is
  still ahead of it.
- **It gains nothing from heeding taskings.** With no margin it does send more weight to a tasked
  tower than its blind twin (a unit test); at the margin that wins games, the model judges a
  second drone there not worth 15 points. Whether that is the model's limit (no sight, no
  batteries, one change at a time even when held) or taskings at ×3 being too small a prize for a
  good captain is the open question.

## Sight in the planner's model: tag risk (2026-12-01)

The model had no hunters: a drone in a clearing beside an enemy tagger was as safe as one under
cloud. Built: tag risk in the lookahead's model (`Model::tags`, off by default, so the default
commander and today's game do not change). Measured hazard (60 seeds, three pairs, v4 with all
events): with an enemy tagger within 150 m, an exposed drone is tagged at 0.018 a second (323 tags
in 18,415 drone-seconds), one hidden (in the forest or a front's cloud) at 0.001 (5 in 4,149). In
the model a drone near a likely hunter loses its chance of being alive at that rate, 15 times less
under a forecast front; its weight in a circle counts at that chance, and a lost drone may cost
points (`loss`). An enemy drone that has shown its tagger is a hunter; one that has not is one by
its airframe's odds (light 0.5, standard 0.15, heavy 0). `Planner::with_tags(loss)`;
`Planner::blind_to_fronts()`.

The planner with tag risk against the planner without, against opponents that hunt (the
difference of their margins, both sides of each seed):

| Against | Revealed taggers only, 60 seeds | Odds for unseen, loss 0, 60 seeds | Odds, loss 30, 60 seeds | Odds, loss 0, 100 new seeds |
| --- | --- | --- | --- | --- |
| two hunters | −0.02 | +0.02 | −0.14 | +0.02 |
| raid, hunter | −0.02 | +0.03 | −0.10 | +0.04 |
| balanced, hunter | −0.00 | −0.00 | −0.05 | −0.05 |
| tactician | +0.04 | +0.13 | −0.19 | +0.02 |

- **No gain**: the model's sight changes what the planner chooses too little to matter (+0.01 on
  average on new seeds); a price for a lost drone makes it worse. The planner only chooses towers:
  it cannot route round a hunter or hide, and a front seldom covers the tower that matters while a
  hunter is near. Kept as an option of the model, off; the planner does not use it.
- What sight would need to pay: a captain that also chooses *how* a drone flies (low through the
  forest, high, through a front, hunting the hunter), not only where.
