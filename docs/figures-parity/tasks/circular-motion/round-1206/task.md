# Compare the vertical-motion surfaces

From the opening figure, draw vertical circular motion in a loop, over a hill, and through a dip. Capability `cap-04a`.

## Physics Figures

1. Open Setup ([screenshot](ref/01-open-setup.png)).
2. Select Vertical circle. The string is selected initially ([screenshot](ref/02-select-vertical.png)).
3. Select Loop. The body is inside a full circular track ([screenshot](ref/03-select-loop.png)).
4. Select Hill. The body is at the crest, and the diagram shows an upward normal force ([screenshot](ref/04-select-hill.png)).
5. Select Dip. The body is at the bottom of the track ([screenshot](ref/05-select-dip.png)).

## verSHion before

1. Open Setup ([screenshot](ours-before/01-open-setup.png)).
2. Select Vertical circle. It only draws bodies on a string ([screenshot](ours-before/02-inspect-vertical.png)).

The Xvfb task excludes dismissal of the alpha notice from the action count.

## Speed and contact

Hill starts at 3 m/s and has a separate crest-speed control. The normal force is calculated from the selected crest speed, radius, and mass. When the required inward acceleration exceeds gravity, the answer copy reports loss of contact.

## verSHion after

1. Open Setup ([screenshot](ours-after/01-open-setup.png)).
2. Select Vertical circle. String is selected initially ([screenshot](ours-after/02-select-vertical.png)).
3. Select Loop ([screenshot](ours-after/03-select-loop.png)).
4. Select Hill ([screenshot](ours-after/04-select-hill.png)).
5. Select Dip ([screenshot](ours-after/05-select-dip.png)).

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions taken | 5 | 2 | 5 |
| Finished | Yes | No | Yes |

Verdict — fewer-or-equal actions and finished.
