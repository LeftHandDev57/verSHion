# Interaction task for probability-tree · round 1905

Enter two stages of fair coin flips as 2/4 on every branch. Display the four resulting probabilities in lowest terms.

## Reference

Replace the four branch-probability cells with 2/4. The result column switches to fractions after every branch uses fractions, and each path shows 1/4.

## verSHion before

Seed both stage fields with `H 2/4, T 2/4` for the Xvfb run. Open **Work out**. The output shows 0.25 and the panel offers no fractional display control.

## verSHion after

Using the same seeded inputs, open **Work out** and select **Reduce fractional path probabilities**. All four results show 1/4. The branch labels remain 2/4.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions with the setup above | 4 probability edits | 1 panel opening | 1 panel opening and 1 toggle |
| Finished | Yes | No | Yes |

The verSHion test seeds both stage entries. A teacher starting from other branch data can enter the fractions with one stage-field edit per stage. The opt-in control retains decimal displays for existing figures.
