# Reaction Rate Graph · round 1301

Keep the reaction at second order while showing ln [A], 1/[A], and [A] against time, one plot at a time.

## Reference

1. Select **Second**.
2. Open **Graphs** and select **ln[A] against time**. The logarithm plot is curved.
3. Open **Graphs** and select **1/[A] against time**. The reciprocal plot is straight.
4. Open **Graphs** and select **[A] against time**. The concentration plot is curved.

The first shot is from the restored Playwright run. The standalone selections are from the incognito T3 browser on Framework. Each dropdown opening and option selection counts as one action.

## verSHion before

1. Select **Second**.
2. Open **Graph**. The menu offers concentration and the order-dependent linearised graph, which can show the reciprocal for this reaction. The task stops at the missing standalone logarithm plot.

The restored desktop captures used the QA input hook under Xvfb with the default starting parameters.

## verSHion after

1. Select **Second**.
2. Open **Graph** and select **ln [A] vs time**. The logarithm plot is curved.
3. Open **Graph**, scroll down, and select **1/[A] vs time**. The reciprocal plot is straight.
4. Open **Graph**, scroll up, and select **Concentration vs time**. The concentration plot is curved.

All three plots cover the same 0–80 s interval. The desktop run used the QA input and screenshot hooks under Xvfb on Framework. The temporary store recorded the app’s first-run notice as acknowledged and started with the figure’s default values.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions taken | 7 | 2 | 9 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 1 | 0 |

The task finishes with two more scroll actions in verSHion’s Graph menu.
