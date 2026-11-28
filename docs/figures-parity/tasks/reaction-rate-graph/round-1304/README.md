# Reaction Rate Graph · round 1304

Show five first-order samples on each of the three time plots, then add the curves. Keep the half-life annotations in verSHion. Check the zero-order concentration plot with five samples and both tangent controls enabled at 2.5 s.

## Reference

Open **Curve and data**, enable **Data points**, select **5** in **Number of points**, and turn **Draw the curve** off and back on. The reference opens in the three-plot layout. The two chart states were captured in the incognito T3 browser on Framework.

## verSHion before

Open **Graph** and choose **Compare rate-law plots**. Scroll to **Plot marks** and choose **Data points**. Press minus three times to set **Data point count** to 5, then choose **Curve and data points**. This version completes the first-order task and keeps the half-life markers. With zero order and only data points displayed, the supplemental render shows the chosen-time marker and no tangent line.

The desktop run used the launch hooks and mouse input in an isolated Xvfb display on Framework. The temporary store acknowledged the first-run notice and used the figure’s default values.

## verSHion after

The same sequence displays five samples per plot and adds the curves while keeping the half-life annotations. The zero-order supplemental render shows a single dashed tangent through the samples before depletion, the marker at 2.5 s, and a legend naming both enabled tangents. The tangent ends at depletion.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions for the sample task | 6 | 10 | 10 |
| Five samples with and without curves | Yes | Yes | Yes |
| Enabled tangents in the zero-order supplemental render | | Missing | Visible |

The desktop captures used an isolated Xvfb display on Framework. The supplemental tangent figures use identical parameters in the before and after renders.
