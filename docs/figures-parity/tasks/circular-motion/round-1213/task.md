# Check how gravity visibility works

Show the hill's gravity arrow and identify which controls hide the arrow or its label. Capability `cap-06d`.

## Physics Figures

1. Open Setup, choose Vertical circle, and select Hill.
2. Open Vectors. Forces on the object is selected, and Gravity and Normal force have separate label choices ([screenshot](ref/01-open-forces.png)).
3. Clear Forces on the object. Both arrows disappear. Velocity and centripetal acceleration remain ([screenshot](ref/02-hide-forces.png)).
4. In a fresh Hill view with forces visible, choose None under Gravity. Only its label disappears ([screenshot](ref/03-hide-gravity-label.png)).

The same shared visibility checkbox appears for String and Conical pendulum.

## verSHion before

With Hill selected, Vectors controls velocity and acceleration. Gravity has no visibility or label control ([screenshot](ours-before/01-inspect-hill.png)).

## Scoring decision

Use the reference's shared checkbox for the applicable force arrows. Credit the shared visibility behavior in each force's own round, after its separate label control passes.

## verSHion after

1. Open Setup, choose Vertical circle, and select Hill. Collapse Setup, open Vectors, and scroll to the force controls ([screenshot](ours-after/01-open-forces.png)).
2. Clear Forces on the object. Both forces disappear while the velocity and acceleration remain ([screenshot](ours-after/02-hide-forces.png)).
3. In a fresh Hill view, choose None for the gravity label. Both arrows stay visible, and only the gravity label disappears ([screenshot](ours-after/03-hide-gravity-label.png)).

The desktop path takes seven actions to hide the forces at this window size, including collapse and scroll. The reference takes six, including scroll.
