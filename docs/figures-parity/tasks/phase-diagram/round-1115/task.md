# Phase Diagram · round 1115

On the to-scale grid for a custom substance with water-like landmarks, enter −150 to 500 °C in intervals of 100 °C and 10 to 260 atm in intervals of 50 atm. Check which landmarks remain on the grid.

## Reference

With the grid already on, open the x-axis and y-axis controls. Fill From, To, and Count by for each axis. The temperature grid ends at 550 °C to complete its last interval. The pressure grid starts at 10 atm, so the triple point is outside the plotted area. The critical point stays visible.

## verSHion before

Open Axes and range with Linear selected. The chart fits temperature and pressure automatically. There are no range or interval fields.

## verSHion after

Open Axes and range with Linear selected. Type the temperature limits and interval, then scroll to the pressure limits and interval. The grid starts at the two entered lower limits. It ends at 550 °C and 260 atm. The triple point is outside the plot and the critical point remains visible. The worksheet still lists the given landmark coordinates.

Blank fields use automatic values. Typed bounds and intervals use the selected display units. The application reports invalid input and fits the affected axis or interval automatically. Worksheet questions use the features visible in the plot, including when only part of an isobar is visible.

The export checks include seven distinct pressure tick labels from 0.000001 to 0.00000106 atm.

Both runs start with the grid on and a custom substance selected. The desktop run seeds those settings and the custom landmarks. The action count treats entering and committing each field as one action.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions to finish or stop | 8 | 2 | 9 |
| Finished | Yes | Stopped | Yes |
| Dead ends | 0 | 0 | 0 |

The desktop task finishes with one additional action because the six fields span two views of the side panel.
