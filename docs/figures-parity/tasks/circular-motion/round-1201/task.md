# Set a conical pendulum to 60°

From the opening figure, set the pendulum string 60° from vertical. Capability `cap-05a`.

## Physics Figures

1. Open Setup ([screenshot](ref/01-open-setup.png)).
2. Select Conical pendulum ([screenshot](ref/02-select-pendulum.png)).
3. Click the right end of the angle slider. The setup reads 60° and the string tilts farther from vertical ([screenshot](ref/03-set-angle.png)).

## verSHion before

1. Open Setup ([screenshot](ours-before/01-open-setup.png)).
2. Select Conical pendulum. The angle stays at 30° because the panel has no angle control ([screenshot](ours-before/02-inspect-pendulum.png)).

The Xvfb task excludes dismissal of the alpha notice from the action count.

## verSHion after

1. Open Setup ([screenshot](ours-after/01-open-setup.png)).
2. Select Conical pendulum. The slider starts at 30° ([screenshot](ours-after/02-select-pendulum.png)).
3. Click the right end of the string tilt slider. The tilt and the given angle now read 60° ([screenshot](ours-after/03-set-angle.png)).

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions taken | 3 | 2 | 3 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 0 | 0 |

Both figures put the slider below the setup choice. verSHion also recalculates the orbital speed and string tension as the angle changes. The student copy keeps the angle and leaves both calculations blank.

Verdict — fewer-or-equal actions and finished.
