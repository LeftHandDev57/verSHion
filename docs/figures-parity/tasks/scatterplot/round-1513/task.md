# Interaction task — scatterplot round 1513

Number every second horizontal-axis gridline and every fifth vertical-axis gridline. Keep all gridlines, tick marks and observations.

## Reference

Open the reference with the twelve observations, horizontal range 0–10 by 1 and vertical range 50–100 by 5 seeded through its URL. Expand the x-axis and select **Every 2nd line**. Expand the y-axis and select **Every 5th line**. The horizontal labels read 0, 2, 4, 6, 8, 10 and the vertical ones read 50, 75, 100. The grid spacing stays at 1 and 5.

## verSHion before

Open Scatterplot with the same ranges, intervals and both directions of gridlines seeded through the QA hook. Scroll to the axis sections and inspect their inputs. The teacher can enter individual positions via the explicit tick lists in **More options**. That workaround removes the ticks at unlisted positions, and editing the scales requires typing new lists. The baseline headless render shows the effect of those two lists.

## verSHion after

Scroll to **Horizontal axis**, expand it, and choose **Every 2nd line** in **Number labels**. Reopen with that choice seeded and scroll to **Vertical axis**, expand it, then scroll to its control and choose **Every 5th line**. The numbers match the reference. The grid, tick marks, fit and observations stay in place. The numbered positions are preserved in the Student and Print copies. The default **Automatic** mode preserves the existing layout and uses explicit tick lists when supplied.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions to finish | 4 | — | 7 |
| Finished with all tick marks? | Yes | No | Yes |
| Dead ends | 0 | 2 | 0 |

Opening a dropdown and choosing its value count as one selection. The desktop recordings include three scroll actions.

The dense-axis check counts by 1 from 100000 through 100050. **Every 2nd line** shows all 26 requested numbers, and **Every line** shows all 51. The desktop turns the numbers vertically where the horizontal labels would overlap. **Automatic** preserves the earlier label spacing.
