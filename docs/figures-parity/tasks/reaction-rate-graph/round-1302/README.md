# Reaction Rate Graph · round 1302

Show five first-order data points per panel across the three rate-law plots. Start with the points alone, then show the same points with the curves.

## Reference

1. Expand **Curve and data**. The reference opens with the comparison plots selected.
2. Enable **Data points**.
3. Open **Number of points** and choose **5**.
4. Turn **Draw the curve** off to show five points per panel.
5. Turn **Draw the curve** on to show the same points with the curves.

The incognito T3 browser on Framework recorded the two chart states. Each dropdown opening and option selection counts as one action.

## verSHion before

1. Open **Graph** and select **Compare rate-law plots**.
2. Scroll through the remaining controls. There is no time data series or data point count.

The desktop run used the QA input and screenshot hooks under Xvfb with the default figure values.

## verSHion after

1. Open **Graph** and choose **Compare rate-law plots**.
2. Scroll to **Plot marks**. Open it and choose **Data points**.
3. Press the minus button three times to change **Data point count** from 8 to 5.
4. Open **Plot marks** and choose **Curve and data points**.

The after run used the desktop launch hooks and mouse input in an isolated Xvfb display on Framework. Its temporary store acknowledged the first-run notice and used the figure’s default values. The existing half-life guides are visible in the concentration panel as dashed lines.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions taken | 6 | 3 | 10 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 1 | 0 |

verSHion opens on one graph, and its point count uses a stepper. The reference opens with all three plots and offers the point count in a menu.
