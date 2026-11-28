# Reaction Rate Graph · round 1300

Show concentration, its natural logarithm, and its reciprocal side by side for a second-order reaction.

## Reference

Select **Second**. The comparison is already the opening layout, so it stays on screen after the order changes. The reciprocal plot is straight.

## verSHion before

1. Select **Second**. The concentration plot updates.
2. Open **Graph**. The menu contains concentration, the straight-line plot for the selected order, and rate against concentration. The comparison task stops here.

The desktop run used the QA input hook under Xvfb with the default starting parameters. The reference used the Playwright session `parity-reaction-rate-graph`.

## verSHion after

1. Select **Second**.
2. Open **Graph**.
3. Select **Compare rate-law plots**. The three panels show the same 0–80 s interval, with a straight reciprocal plot.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions taken | 1 | 2 | 3 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 1 | 0 |

The reference opens in the comparison layout. In verSHion the teacher selects it in the Graph menu. With **Curve given** on the student copy, the comparison curves remain and the order, rate constant, and first half-life are blanks.
