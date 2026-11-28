# Interaction task for probability-tree · round 1900

Extend a two-flip fair-coin tree to four flips and show the probability of every path.

## Reference

Start with the two fair-coin stages already shown. Click **Stage** twice. Enter H, 1/2, T, and 1/2 in the third stage, then enter the same four values in the fourth. The result shows four stages and 16 path probabilities of 0.0625. The reference uses separate outcome and probability fields.

## verSHion before

Seed the first two stage fields with `H 1/2, T 1/2` in the Xvfb task. Enter the same text in **Third stage**. The preview reaches three stages and shows eight path probabilities of 0.125. The branch panel ends there.

The before screenshots use a previously built verSHion whose probability-tree source and panel section match the start commit. The first-run dialog was dismissed before counting task actions.

## verSHion after

Enter `H 1/2, T 1/2` in **Third stage**. Scroll down within **Branches**, then enter the same text in **Fourth stage**. All 16 paths show 0.0625. The student render preserves the branch labels and leaves the 16 products blank.

## Result

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions | 10 | 1 before stopping | 2 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 0 | 0 |

Each field entry counts as one action, including focusing the field. Scrolling and first-run setup are excluded on both sides. The reference has a stage-add button and separate fields for each outcome and probability. verSHion takes one line per stage for these shared probabilities.

Verdict: Fewer actions, and the four-flip tree is complete.

The first independent check found that Print inherited a blue-tinted ink. The figure now uses neutral ink for Print. The follow-up check used new renders and confirmed that all Print pixels had equal red, green, and blue channels.
