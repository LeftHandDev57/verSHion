# Normal Curve interaction task, round 1722

Mark the point half a standard deviation above the mean and label it with its percentile rank.

On the reference, open Marked values, add a mark, enter 0.5, then select Percentile as its label. The guide reads 69th.

In verSHion, scroll down, open Marked values, focus Value 1, and enter 107.5, the equivalent x value for mean 100 and SD 15. The before version offers Value and z-score. In the after version, choose Percentile in Mark label. The same dotted guide reads 69th because about 69.15% of the distribution lies below it.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions | 4 | 4 | 5 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 1 | 0 |

The app uses a separate choice for each filled value. The ranks round to the nearest whole percentile. The two tails use `<1st` and `>99th` when the rank would round to 0 or 100. The annotation remains visible on the student copy and is gray in Print.
