# Reaction Rate Graph · round 1306

Starting in first order, switch to second order and then zero order while holding the first half-life. Keep the rate constant and initial concentration fields directly available when the desktop figure opens in manual rate mode.

## Reference

Choose **Second** and then **Zero**. The reference recalculates k on each selection. The displayed first half-lives across the three states are 34.7 s, 34.6 s, and 34.7 s.

## verSHion before

Choose **First half-life** under **Set the rate by**, then **Second** and **Zero**. The graph holds the first half-life at 6.93 s. At the tested 1200×900 size the selector occupies the opening space previously used for the rate constant and initial concentration fields.

## verSHion after

Both manual input fields are visible in the opening view. Scroll within **Values** to **Set the rate by**, choose **First half-life**, then choose **Second** and **Zero**. The first half-life reads 6.93 s throughout. The target field displays 6.931 s and the key shows the recalculated rate constant for each order.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions for the order-change task | 2 | 3 | 4 |
| Preserves first half-life across orders | Yes, with rounding | Yes | Yes |
| Opening desktop view shows the two manual inputs | | No | Yes |

The desktop captures use isolated Xvfb displays on Framework. The temporary store acknowledged the first-run notice and used the figure’s default settings. The reference captures use the incognito T3 browser.
