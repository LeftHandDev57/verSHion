# Interaction task — equilibrium-graphs round 1804

## The task

Replace the automatic words over a stress line with “Sample added,” then remove the caption while keeping the stress. Both sides started with A + B ⇌ C and an addition of 0.5 M A at time 8. The verSHion QA hook seeded the reaction and existing stress.

## Reference

The event starts with [automatic words](ref/01-automatic.png).

1. [Type “Sample added”](ref/02-custom.png) into Words on the graph.
2. [Clear the text field](ref/03-blank.png).

## verSHion before

I scrolled to [First disturbance](ours-before/01-find-first-stress.png) and opened [its settings](ours-before/02-inspect-first-stress.png). The graph displayed its generated event text, and the task stopped at the panel.

## verSHion after

1. Scroll to [First disturbance](ours-after/01-find-first-stress.png).
2. Open [the event settings](ours-after/02-open-caption.png).
3. Choose [Custom](ours-after/03-select-custom.png).
4. Scroll to [Caption text](ours-after/04-find-caption-text.png).
5. Focus [the field](ours-after/05-focus-caption.png).
6. Type [“Sample added”](ours-after/06-type-caption.png).
7. [Clear the field](ours-after/07-clear-caption.png).

The custom text appears above the dashed line. Clearing the caption keeps the line and concentration jump at time 8. The None choice also clears the space above the guide. Automatic restores the generated title and the answer key's Q comparison.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions | 2 | 2 | 7 |
| Finished | Yes | No | Yes |
