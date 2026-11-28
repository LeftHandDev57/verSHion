# Reverse the direction seen from above

From the opening figure, reverse the motion while keeping the body at the same position. Capability `cap-02d`.

## Physics Figures

1. Open Setup. The initial direction is Counterclockwise ([screenshot](ref/01-open-setup.png)).
2. Select Clockwise. The velocity arrow reverses along the tangent ([screenshot](ref/02-reverse.png)).

## verSHion before

Open Setup. The top view has no direction control ([screenshot](ours-before/01-inspect-setup.png)).

The Xvfb task excludes dismissal of the alpha notice from the action count.

## verSHion after

1. Open Setup. The initial direction is Clockwise, matching the arrows in older saved top views ([screenshot](ours-after/01-open-setup.png)).
2. Select Counterclockwise. The velocity arrow reverses along the tangent and the acceleration still points inward ([screenshot](ours-after/02-reverse.png)).

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions taken | 2 | 1 | 2 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 0 | 0 |

Both panels reverse the direction with one selection. The opening directions differ because verSHion uses the existing top-view direction for saved figures that lack this setting.

Verdict — fewer-or-equal actions and finished.
