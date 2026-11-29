# Interaction task — equilibrium-graphs round 1810

## The task

Split each major grid block into halves, quarters, and fifths, then return to the major grid.

## Reference

1. Open [Grid](ref/01-open-grid.png).
2. Choose [2 per block](ref/02-add-halves.png).
3. Choose [4 per block](ref/03-add-quarters.png).
4. Choose [5 per block](ref/04-add-fifths.png).
5. Choose [None](ref/05-remove-minor-grid.png).

The opening plot has 32 major intervals across its two axes. The three choices add 32, 96, and 128 SVG lines. The options divide each block into 2, 4, or 5 equal parts.

## verSHion before

I [scrolled to Appearance](ours-before/01-find-appearance.png) and [opened it](ours-before/02-check-grid.png). The grid could be shown or hidden, and the task stopped at that checkbox. Both editor runs used the ammonia reaction with (K = 0.5).

## verSHion after

1. Scroll to [Appearance](ours-after/01-find-appearance.png).
2. [Open the panel](ours-after/02-open-appearance.png).
3. Select [2 per block](ours-after/03-add-halves.png).
4. Select [4 per block](ours-after/04-add-quarters.png).
5. Select [5 per block](ours-after/05-add-fifths.png).
6. Select [None](ours-after/06-remove-minor-grid.png). The chart matches the opening chart pixel for pixel.

Each choice divides both axes' major intervals, with the original scale and curves still visible.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions | 5 | 2 | 6 |
| Finished | Yes | No | Yes |
