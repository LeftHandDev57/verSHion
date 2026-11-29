# Interaction task — equilibrium-graphs round 1803

## The task

Heat a mixture at time 24, after adding 0.5 M A at time 8 and halving the volume at time 16. Begin with A + B ⇌ C, 1 M A, 0.6 M B, and K = 5.

## Reference

The reference prepared the first two stresses with [the first](ref/01-add-stress.png) and [second](ref/02-add-stress.png) clicks of Add a stress. With those events in place, click [Add a stress once more](ref/03-add-stress.png). The third event defaults to heating at time 24. It acts on the mixture after the compression.

## verSHion before

The QA hook seeded the reaction and two events. The [sidebar](ours-before/01-find-third-stress.png) ended its disturbance controls at the second event. The task stopped there.

## verSHion after

1. Scroll to [Third disturbance](ours-after/01-find-third.png).
2. Open [its section](ours-after/02-open-third.png).
3. Open [the event menu](ours-after/03-open-kind.png).
4. Choose [Change the temperature](ours-after/04-select-heat.png).

The curve retains the events at 8 and 16 and adds heating at 24. Compression doubles all three concentrations at 16. At 24 the concentrations are continuous and then relax toward the new equilibrium. With the model's heating temperatures and enthalpy, the C plateau is 0.465 M.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions with the first two events prepared | 1 | 1 | 4 |
| Finished | Yes | No | Yes |
