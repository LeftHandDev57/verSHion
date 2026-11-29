# Interaction task — scatterplot round 1512

Count by 2.5 on the horizontal axis and by 25 on the vertical axis, keeping the current ranges and observations.

## Reference

Open the page with the twelve observations and 0–10 and 50–100 ranges seeded in its URL. Expand the x-axis controls and type 2.5 in **Count by**. The vertical axis still counts by 5. Expand the y-axis controls and type 25 in **Count by**. The labels now read 0, 2.5, 5, 7.5, 10 and 50, 75, 100. The observations and both ranges stay in place.

## verSHion before

Open Scatterplot with the example data and scroll to the axis sections. Each section has From and To fields. The count-by fields in More options are available in Manual mode, which switches both axes to their separate manual ranges. The independent count-by task stops at the axis sections.

## verSHion after

Scroll to **Horizontal axis**, expand it, and type 2.5 in **Count by**. The vertical labels still count by 10. The second recording reopens the example with the horizontal count-by seeded through the QA hook. Scroll to **Vertical axis**, expand it, and enter 25 in **Count by**. Both intervals now match the task. The student copy keeps the axes and observations and hides the fit. Print keeps the chosen intervals.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions to finish | 4 | — | 6 |
| Finished? | Yes | No | Yes |
| Dead ends | 0 | 2 | 0 |

Each field entry includes focusing and committing the value. The two desktop recordings each include a scroll to the axis sections.

The first independent review found a slight blue tint in the inherited Print palette. The updated Print render uses neutral shades for the axis ink and grid, with identical red, green, and blue channels throughout the PNG.

The follow-up checks use a horizontal range typed as 0 to 10. A count-by of 3 extends the plotted range to 12 in both apps. A count-by of 0.1 would require more than 50 intervals. Both apps flag the entry in the editor and restore the automatic interval. The rendered copies stay free of editor warnings. For a permitted dense grid, verSHion spaces the printed numbers out where needed and keeps every grid step. The 3.333333 case also checks that the label 13.333332 fits within the plotted image.

The decimal-range check counts by 0.0001 from 2024 through 2024.0004, including the final tick. The fine-interval check counts by 0.0000001 from 0 to 0.0000002 and labels the two positive ticks in scientific notation. On an offset range of 0.0000015–0.0000045, counting by 0.000001 gives four distinct labels. Counting by 0.001 from 1000000000000 to 1000000000000.0022 gives three equal intervals and ends at 1000000000000.003. Counting by 0.1 from −0.3 to 0.3 labels the midpoint 0. With no data or typed bounds, both apps use 0–2.5 on the horizontal axis after a count-by of 2.5. The vertical axis keeps its 0–10 range.

The explicit-grid check keeps the 0.3 boundary line and tick when counting by 0.1 from 0.1 and clipping the grid to 0.3. It also retains the 2024.001 boundary when counting by 0.0001 from 2024.0005. Counting by 0.000001 from 10.000001 to 10.000002 gives one interval.

The task finished in both apps. The two desktop recordings add a scroll each.
