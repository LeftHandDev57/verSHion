# Reaction Rate Graph · round 1315

Keep the three time plots visible. Enter a simple formula, a name, a hydrate formula, and a charged ion. Check the reactant labels and the rate-law working.

## Reference

Open **Species and units** and enter **H2O2**, **hydrogen peroxide**, **CuSO4·5H2O**, and **Fe3+** in **Reactant**. The graphs show H₂O₂, hydrogen peroxide, CuSO₄·5H₂O, and Fe³⁺.

## verSHion before

Choose **Compare rate-law plots**, collapse **Values**, and expand **Labels and text**. The simple formula and name work. The hydrate's 5 is drawn below the baseline, and the iron charge is also formatted incorrectly.

## verSHion after

Repeat those actions. The hydrate uses a baseline 5 and the iron ion uses a superscript charge. In the desktop task, the keyboard-friendly input **CuSO4.5H2O** displays the same hydrate label as **CuSO4·5H2O**. Names and ordinary element subscripts display as before, and the concentration and time values agree throughout.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Recorded actions through the four inputs | 5 | 12 | 12 |
| Hydrate coefficient and iron charge display correctly | Yes | No | Yes |

The desktop captures use isolated Xvfb displays on Framework. The live reference captures use the `parity-reaction-rate-graph` Playwright session.

## Independent review

The four task inputs matched the reference. The checker found that the element-symbol validation rejects D, the conventional symbol for deuterium. The fallback then displays D2O on the baseline where the prior formatter displayed D₂O. The capability remains open.
