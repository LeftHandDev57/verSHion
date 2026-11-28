# Reaction Rate Graph · round 1303

Show five first-order samples per panel across the three rate-law plots, then add the curves. In verSHion, keep the enabled half-life annotations visible throughout.

## Reference

Open **Curve and data**, enable **Data points**, choose **5** in **Number of points**, then turn **Draw the curve** off and back on. The reference opens in the three-plot layout. The two chart states were captured in the incognito T3 browser on Framework.

## verSHion before

Open **Graph** and choose **Compare rate-law plots**. Scroll to **Plot marks**, choose **Data points**, and press the minus button three times to set **Data point count** to 5. Choose **Curve and data points** in **Plot marks**. This version draws the samples and curves, but removes the circular dots from the existing half-life guides as soon as samples are enabled.

## verSHion after

Repeat the same sequence. The five samples appear as diamonds in each panel. The concentration panel also shows its circular half-life markers. Selecting **Curve and data points** adds the curves over the same sample times and keeps the half-life annotations visible.

Both desktop runs used the launch hooks and mouse input in an isolated Xvfb display on Framework. The temporary store acknowledged the first-run notice and used the figure’s default values.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions taken | 6 | 10 | 10 |
| Sample task finished with annotations preserved | Yes | No | Yes |
| Dead ends | 0 | 0 | 0 |

A supplemental concentration render enables the tangent in points-only mode. The tangent and its worked rate at 10 s remain visible.

## Independent check

The first-order task passed. In the zero-order concentration plot with **Data points** and both tangents enabled, the graph showed only the chosen-time marker. The key still referred to the straight line as the initial-rate tangent. This round received no parity credit.
