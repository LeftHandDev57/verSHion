# Normal Curve interaction task, round 1703

Extend axis ticks to four standard deviations and keep the outer labels readable.

1. On the reference, open Axis and select ±4σ. The two outer ticks are −4 and 4.
2. In each app build, collapse Distribution, open Labels and text, then choose 4 SD. At mean 100 and standard deviation 15, the two new ticks are 40 and 160.
3. Compare seeded renders for a cutoff of −4.1 in z-scores and for large tick labels with mean −1000.12 and standard deviation 2500.015.

The reference takes two actions and both app builds take three at 1280 × 800. The before build adds the ticks but can clip a cutoff or a long outer tick label. The after build fits both cases. It also places close cutoff labels on opposite sides where there is room. Student and Print renders use the same axis extent as Colour.

The before panel screenshots use the same starting code as the prior round's after captures. The final action was replayed on both builds. The seeded edge examples supplement the interaction captures.
