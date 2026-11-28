# Interaction task for probability-tree · round 1902

Change the probability of heads on the first flip to x. Keep the tails branches numerically worked out.

## Reference

Replace 0.5 with x in the first probability field. The branch shows x, and the H,H and H,T path products are blank. The T,H and T,T products stay at 0.25.

## verSHion before

Start from two fair coin flips by seeding the first and second stage fields with `H 0.5, T 0.5` for Xvfb. Replace **First stage** with `H x, T 0.5`. The app reports x as an invalid probability and the task stops.

## verSHion after

Make the same first-stage edit. The heads branch shows x. The two paths through heads have blank products, and the two paths through tails keep their products of 0.25. The student copy blanks all four products.

## Result

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions | 1 | 1 before stopping | 1 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 1 refusal | 0 |

The reference edits a probability field. verSHion edits the stage’s comma-separated list. Both take one field entry, including focusing and replacing its previous value.

Verdict: Equal actions, and the symbolic branch and numeric products are present.

The first independent check found a clipped invalid-probability message. The shortened message left at least 134 pixels of horizontal margin in both 630-pixel validation renders. A fresh checker reviewed the new build.
