# Interaction task — equilibrium-graphs round 1802

## The task

Draw A + B ⇌ C with the first equilibrium established at time 2. Begin with 1 M A, 0.6 M B, 0 M C and K = 5.

## Reference

1. Enter 2 in [Equilibrium established at time](ref/01-set-first-equilibrium-time.png).

The time control changes the approach to the plateau. The equilibrium concentrations stay tied to the reaction, starting concentrations and K.

## verSHion before

The starting reaction and concentrations were seeded with the QA hook. I scrolled through the reaction settings. The figure's initial time scale is fixed at 5, so the task stopped at the panel. The editor screenshot timed out. The [headless preview](ours-before/fixed-time-preview.png) records the opening curve.

## Timing conflict

I also added 0.5 M A at time 8 and entered 10 for the first equilibrium. The reference preserves both times and displays a warning. It draws the 0.5 M jump from the concentration on the curve at time 8, while the initial reaction is still approaching equilibrium.
[Reference capture](ref/02-stress-before-equilibrium.png)

The old verSHion solver started each event with the preceding equilibrium concentrations. Its worked answer assumed Q = K immediately before a stress.

## verSHion after

1. Collapse [Graph and reaction](ours-after/01-collapse-reaction.png).
2. Open [Starting concentrations and K](ours-after/02-open-starting-values.png).
3. Scroll to [Time to first equilibrium](ours-after/03-find-time.png).
4. Focus [the time field](ours-after/04-focus-time.png).
5. Replace the value with [2](ours-after/05-type-time.png).

The curve reaches its plateau at the entered time and retains its equilibrium concentrations. In the overlap case, the stress stays at time 8 and increases A by 0.5 M from the plotted pre-stress concentration. B and C are continuous at the event. The working and ICE table label the undisturbed equilibrium separately.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Teacher actions | 1 | 1 | 5 |
| Finished | Yes | No | Yes |
