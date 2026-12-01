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
