# Interaction task for probability-tree · round 1901

Draw two rolls of a fair six-sided die and show all 36 ordered outcomes with their probabilities.

## Reference

Open the example menu and choose the coin-and-die example. The second stage already contains the six die faces and their probabilities. Add four outcomes to the first stage. Enter faces 1 through 6 and set each probability to 1/6. The reference shows 36 ordered paths, each with probability 1/36.

## verSHion before

Enter `1 1/6, 2 1/6, 3 1/6, 4 1/6, 5 1/6, 6 1/6` in **Second stage**, then **First stage**. Both entries hit the five-outcome limit. The preview reports the limit and the task stops.

## verSHion after

Enter the same die specification in **Second stage** and **First stage**. The preview shows six branches for the first roll and six below each of them. The 36 ordered paths each show 0.0278, the existing four-decimal display of 1/36. The student copy blanks the products and keeps the branch probabilities.

## Result

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions | 18 | 2 before stopping | 2 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 2 refusals | 0 |

The reference builds the first roll through individual outcome and probability fields. verSHion uses one list per stage. A field entry includes focusing and replacing the previous value. Scrolling and first-run setup are excluded on both sides.

Verdict: Fewer actions, and all 36 paths are present.
