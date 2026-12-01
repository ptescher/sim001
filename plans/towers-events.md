# Towers: events that make a captain react

Status: being built (2026-11-30). After the v4 rules (`plans/towers-rules-v4.md`), every table's
best strategy was a fixed plan: the weather is drawn once and told before the game, so a captain
can choose for the forecast and never look again. These three events change *during* the game,
can be found out, and have no single right answer. Each is off in today's game and on in
`Rules::v4()`; the arena draws them from the game's seed, so a seed is still one game.

| Event | What happens | How a team finds out | The decision it makes |
| --- | --- | --- | --- |
| **Tasking** | Higher command makes one tower worth three times its points for 2 minutes, two such taskings a game, at random towers and times | Both teams are told 60 s before it starts (`TeamView::taskings`) | Move drones now or keep what is held; keep a reserve for the next tasking or commit all |
| **Weather front** | Low cloud and poor visibility over one half of the valley (west or east) for a time | A forecast at the start, its start and end ±30 s; drones that look see it | Go low through it, rely on DF, or wait; hunters lose their tracks in it |
| **Fault** | A drone's battery loses a cell (30 % of a full battery), its GPS degrades (it cannot hold an orbit: it counts in no circle), or its link drops (out of contact for 30 s) | Its telemetry, only while it is loud and in contact (`OwnDrone::fault`) | Bring it home for repair (a battery swap clears a fault) or use it as it is |

**The test of each event** (the same yardsticks as v4): the same captain reacting against one told
to ignore it ("blind"), and `nash` and the exploiters with and without it. An event that does not
make reaction pay, or that only adds variance, is cut.

Specs: `09-towers/rules/25-taskings.expect`, `26-fronts.expect`, `27-faults.expect`. Results:
`plans/towers-events-results.md`.
