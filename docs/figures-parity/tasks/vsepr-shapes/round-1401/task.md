# VSEPR wedge-and-dash drawing

Switch a methane model from ball-and-stick to wedge-and-dash for a worksheet.

## Reference

Start with methane in ball-and-stick mode. Open Look and choose Wedge-and-dash.
The methane model stays tetrahedral. Solid wedges, hashed wedges, and straight
lines show the bond directions.

## verSHion before

Methane opens in ball-and-stick. The Appearance section has a color/Print
choice and a lone-pair switch. It has no control for the bond drawing.

## verSHion after

On Framework under Xvfb, open Appearance and choose Wedge-and-dash in Bond
drawing. Methane has the same atoms and tetrahedral geometry. Two bonds point
toward the viewer, one points away, and one is close to the viewing plane in
the opening camera angle. Ball-and-stick restores the original drawing.

The SF6 render checks a crossing in the opening view. The foreground wedge
continues past the rear fluorine, and the fluorine symbol shifts clear of it.
The rotated PCl5 check confirms that the chlorine symbol uses the clearer side
of a crossing.
Rotated XeF4 and NH3 checks confirm that both dots in each visible lone pair
remain distinct from the neighboring bond marks.

## Result

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions to finish | 2 | — | 2 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 0 | 0 |

The opening ball-and-stick state is prepared on the reference before counting
the two actions.

Verdict: fewer-or-equal actions and finished.
