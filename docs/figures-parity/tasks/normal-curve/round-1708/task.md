# Normal Curve interaction task, round 1708

Add ticks half and one-and-a-half standard deviations above the mean by typing their x values.

On the reference, open Axis and enter `0.5, 1.5` under More ticks at. With the starting mean 0 and standard deviation 1, the new marks sit halfway between 0 and 1 and between 1 and 2. The reference also accepts fractions, moves the plotted boundary for ticks outside it, and stacks nearby labels. A repeated value shares the same mark.

In verSHion, collapse Distribution, open Labels and text, and scroll to the axis options. The before build has no field for more ticks. In the after build focus Additional ticks and enter `107.5, 122.5`, using the default mean 100 and standard deviation 15. Two labelled marks appear at the same relative positions. Seeded renders verify an out-of-range tick, fractions, and closely spaced labels.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions | 2 | 3 | 5 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 1 | 0 |

The checker confirmed the extra positions and found that an outside tick shifted the app's mean off center. The reference extends the axis symmetrically and shows ten decimal places for an example fraction. This round leaves the capability open.
