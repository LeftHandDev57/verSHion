# Interaction task — equilibrium-graphs round 1801

## The task

Make the forward reaction A + B ⇌ C endothermic and show that heating the system favors C.

Both sides started with 1 M A, 0.6 M B, 0 M C, K = 5 and a heating event at time 8. On the reference side, selecting the made-up equation and adding the heating event were setup. In verSHion, the QA hook seeded the same givens and a temperature change from 298 K to 350 K. It also turned off the working under the graph so the curves fill the preview. The first-run notice was dismissed before counting actions.

## Reference

1. Select [Endothermic](ref/01-select-endothermic.png).

The reference applies the example stress's specified factor of two, giving K = 10 and a shift toward C.

## verSHion before

1. Scroll to [First disturbance](ours-before/01-find-disturbance.png).
2. Open the [disturbance section](ours-before/02-open-disturbance.png).
3. Focus [Enthalpy change ΔH](ours-before/03-focus-enthalpy.png).
4. Replace the signed value with [50 kJ/mol](ours-before/04-enter-positive-enthalpy.png).

The signed ΔH applies to this event. The graph shifts toward C.

## verSHion after

1. Scroll to [Forward reaction](ours-after/01-find-reaction-heat.png).
2. Select [Endothermic](ours-after/02-select-endothermic.png).

The sign changes from −50 to +50 kJ/mol. With a temperature change from 298 K to 350 K, the van 't Hoff equation gives K₂ ≈ 100.26. The product plateau rises from 0.442 M to 0.586 M. The student copy retains the signed enthalpy and blanks the computed shift and equilibrium values.

## Result

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions to finish | 1 | 4 | 2 |
| Finished | Yes | Yes | Yes |
| Dead ends | 0 | 0 | 0 |

The reference exposes the reaction choice above the stresses. In verSHion the choice is in Graph and reaction. The two apps give the same direction of shift for heating with a positive forward enthalpy.
