# Phase Diagram · round 1102

Switch a custom diagram from a numbered grid to a schematic with the triple and critical values at the axes.

## Reference

Open Substance, select Your own, choose On a grid, then choose Not to scale. The last action replaces the grid and regular tick labels with the four triple and critical values.

As a separate check, change the critical temperature from 373.946 °C to 350 °C. Its axis label updates while the critical marker stays at the same location. The schematic locates its landmarks independently of their numeric values.

## verSHion before

The Custom render uses a numbered grid. The available pressure-axis choices are Logarithmic and Linear. The headless capture shows the starting diagram with the reference’s triple and critical values. The second desktop run used X11 in the Xvfb session. It shows the Custom diagram on logarithmic and linear numbered axes.

## Design decision

The owner chose fixed triple and critical markers in schematic mode. Edit the custom values in the side panel. The to-scale layouts retain drag handles for both markers.

## verSHion after

Start with Custom, Celsius and the four reference values. The final comparison captures seed those values and hide the optional isobar so the landmarks are easy to see. Collapse Values, open Axes and range, open Axis layout and choose Schematic (not to scale). The diagram removes the regular grid and puts the four key values at the axes. For the separate landmark check, enter 350 in the critical temperature field. The label changes and the marker stays in place.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions from Custom | 2 | 3 | 4 |
| Finished | Yes | Stopped | Yes |
| Dead ends | 0 | 0 | 0 |

Reference starts in its schematic view, so its two actions switch to the grid and then back. In the desktop sequence, opening the axis controls takes two panel actions before selecting the layout. The printed student copy can leave the numbers blank using the existing setting for the triple and critical values.

Verdict for the round — finished with two more actions in the desktop run.
