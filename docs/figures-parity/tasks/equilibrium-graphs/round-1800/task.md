# Interaction task — equilibrium-graphs round 1800

## The task

Choose the reversible dissociation of dinitrogen tetroxide and show the concentration curves for N₂O₄ and NO₂.

## Reference

1. Choose N₂O₄ ⇌ 2NO₂ in the Reaction select.
   [Screenshot](ref/01-select-reaction.png)

The graph has two curves and the concentration inputs are specific to those two species. Selecting the reaction also loads illustrative givens. With [N₂O₄] initially 1 mol/L and K = 0.2, the displayed plateau is 0.8 mol/L N₂O₄ and 0.4 mol/L NO₂. The reaction extent is 0.2 mol/L, so the equilibrium ratio is 0.4² / 0.8 = 0.2.

## verSHion before

1. Open [Start from an example](ours-before/01-open-examples.png).
2. Choose [Edit on the N₂O₄ and NO₂ ICE example](ours-before/02-use-ice-example.png).
3. Open the [Graph menu](ours-before/03-open-graph.png).
4. Select [Concentration vs time](ours-before/04-show-concentrations.png).

The result uses the example's own givens, 0.1 mol/L initial N₂O₄ and K = 0.00466. The original Framework binary used for these captures matched the frozen equilibrium-graphs catalog. The first-run app notice was dismissed as setup and is excluded from the action count.

## verSHion after

1. Open the [Reaction menu](ours-after/01-open-reaction.png).
2. Choose [Dinitrogen tetroxide dissociation](ours-after/02-select-reaction.png).

The existing graph mode stays selected. The preset gives a starting concentration of 1 mol/L and K = 0.2. The plateau labels read 0.800 mol/L and 0.400 mol/L.

## Result

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions to finish | 1 | 4 | 2 |
| Finished | Yes | Yes | Yes |
| Dead ends | 0 | 0 | 0 |

The reference count treats a native select as one operation, as recorded by Playwright. verSHion opens its menu with one click and applies the reaction with a second. The student copy keeps the chosen reaction and givens and blanks the equilibrium results.

The task finished in both apps. verSHion required a separate menu-opening click.
