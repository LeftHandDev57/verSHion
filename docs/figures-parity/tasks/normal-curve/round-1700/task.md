# Normal Curve interaction task, round 1700

Find the cutoff above which 10% of observations lie.

## Reference

1. Open Shaded regions.
2. Add a region. The new region starts as a right tail.
3. Set the region input to Area.
4. Enter `0.1`. The curve shades the right tail from `1.28` for the starting mean of 0 and standard deviation of 1.

The same input also accepts `10%` and `1/10`. Switching the 10% area to left, middle and outer regions produced `−1.28`, `±0.13` and `±1.64` respectively. An input of `1` was rejected.

## verSHion before

At 1280 × 800, collapse Distribution, expand Shaded region and choose Above. The available inputs are x values and z-scores. The figure uses the current bound (85) and reads `P(X > 85) = 0.8413`. It has no input for the target area. The opening mean is 100 and the standard deviation is 15, so the expected cutoff for this task is about 119.223.

## verSHion after

1. Collapse Distribution to expose more of the next section.
2. Expand Shaded region.
3. Choose Above.
4. Choose Area under Find bounds from.
5. Scroll to the Shaded area field.
6. Focus the field.
7. Enter `0.1`. The right tail is shaded and the readout is `P(X > 119.223) = 0.1000`.

The app updated as the value was entered. Its student copy shows the given area and the shading. The key shows the computed cutoff and its guide line. Dismissing the first-use alpha notice is setup and is excluded from both app counts.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions performed | 4 | 3 | 7 |
| Cutoff calculated from entered area | Yes | No | Yes |
| Dead ends | 0 | 1 | 0 |

Finished, with more actions. verSHion starts with a middle region and needs panel navigation and field focus at this window size.

The independent checker verified the four cutoffs and rejected the round because Print uses blue-tinted curve, axis, and text ink. This also occurs with the legacy bound input. The existing Print region uses a solid grey first fill. Round 1700 keeps the implementation but takes no parity credit pending a decision on the already credited Print capability.
