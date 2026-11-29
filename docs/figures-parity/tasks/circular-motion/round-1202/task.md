# Change the surroundings in the top view

From the opening figure, show the same circular motion on a string, on a turntable, and on a road. Capability `cap-02a`.

## Physics Figures

1. Open Setup ([screenshot](ref/01-open-setup.png)).
2. Select String ([screenshot](ref/02-select-string.png)).
3. Select Turntable ([screenshot](ref/03-select-turntable.png)).
4. Select Road ([screenshot](ref/04-select-road.png)).

## verSHion before

Open Setup. It has no control for the surroundings ([screenshot](ours-before/01-inspect-setup.png)).

The Xvfb task excludes dismissal of the alpha notice from the action count.

## verSHion after

1. Open Setup ([screenshot](ours-after/01-open-setup.png)).
2. Select String ([screenshot](ours-after/02-select-string.png)).
3. Select Turntable ([screenshot](ours-after/03-select-turntable.png)).
4. Select Road ([screenshot](ours-after/04-select-road.png)).

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions taken | 4 | 1 | 4 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 0 | 0 |

Both Setup panels offer a single selection for each surrounding. Physics Figures also selects a block on the road. The ball and block choices are tracked under `cap-09a`.

Verdict — fewer-or-equal actions and finished.
