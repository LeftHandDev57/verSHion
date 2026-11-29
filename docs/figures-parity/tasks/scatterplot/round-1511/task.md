# Interaction task — scatterplot round 1511

Set the horizontal range to −2 through 12 while the vertical range still follows the observations. Then set the vertical range to 60 through 80.

## Reference

The page opened with two observations seeded in its URL. Expand the x-axis controls and enter From −2 and To 12. The y-axis keeps its automatic 71–81 range. For the vertical check, reopen the resulting x-range URL, expand y-axis, and enter From 60 and To 80. The two ranges are now −2–12 and 60–80.

An initial 40–110 attempt exceeded the reference's limit for the automatic count-by of 1. The y screenshots use the narrower range so they isolate the range fields.

## verSHion before

Open Scatterplot with its example data. Scroll to **More options**, expand it, and choose **Manual** in **Axis ranges**. This activates the existing bounds for both axes at once. Both switch to 0–10, so the vertical scale and the visible observations disappear before either horizontal endpoint is typed. A teacher can supply both ranges in Manual mode, while the independent automatic-axis task is unavailable.

The desktop task uses a temporary Xvfb profile with the alpha welcome marked as read.

## verSHion after

Scroll to **Horizontal axis** and expand it. Type −2 in **From** and 12 in **To**. The vertical axis still follows the example data at 50–100.

The vertical check reopens the same scatterplot with the completed horizontal range seeded through the QA parameter hook. Scroll to **Vertical axis**, expand it, and enter 60 and 80. The two ranges are now −2–12 and 60–80. Observations outside the chosen range leave the preview. The student copy and Print keep the chosen ranges.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions across the two range checks | 6 | — | 8 |
| Independent range task finished? | Yes | No | Yes |
| Dead ends in the final recorded paths | 0 | 1 | 0 |

Each field entry includes focusing and committing the input. The two desktop paths each include a scroll to the corresponding section.

An independent check found that a narrow 2.1–3.1 range needed a shorter automatic interval. The updated check shows both typed endpoints and labels between them. The 60–80 Student and Print images match the earlier wide-range renders byte for byte.

Endpoint spacing was also checked at −2–12.01. The 12.01 label replaces the otherwise adjacent 12 label. A wider override, −2–112, uses a larger automatic interval.
