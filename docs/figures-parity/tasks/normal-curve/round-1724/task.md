# Normal Curve interaction task, round 1724

Show the density scale for a standard normal curve.

On the reference, open Axis and enable Density axis. The vertical scale runs from 0 to 0.4 with ticks every 0.05.

In verSHion, start with mean 0, SD 1 and shading off. The QA run seeds those starting values to match the reference. Scroll to Labels and text and open it. The before version has controls for the horizontal axis. In the after version, turn on Show density axis. The graph adds the same 0–0.4 density scale at the left of the curve.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions | 2 | 2 | 3 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 1 | 0 |

The tick heights represent probability density per x unit. With SD 15, the peak is about 0.0266 and the axis goes to 0.03. Additional renders check SD 0.001 and 10000 with large type, and show the same scale on the student and Print copies.

The independent checker found that the density axis crossed a custom caption on a mark at −4 SD. This round leaves the capability open.
