# Interaction task for probability-tree · round 1908

Grow a two-stage fair-coin tree from top to bottom. Read each path’s name and probability beneath its last branch.

## Reference

Open **Layout** and choose **Top to bottom**. The root moves above the first stage. The four terminal names and products move beneath the leaves and stay upright.

## verSHion before

Seed the same two fair-coin stages for Xvfb. Open **Appearance**. The figure stays left to right and the panel offers no direction control.

## verSHion after

Open **Appearance** and choose **Top to bottom** under **Direction**. The tree grows downward, with the leaf outcomes, path names and products arranged beneath it. All four products are still 0.25.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions excluding scrolling and setup | 2 | 1 | 2 |
| Finished | Yes | No | Yes |

The first independent check found a horizontal spacing regression when outcomes were hidden. The revised layout preserves the prior horizontal geometry. Every prior probability-tree probe render matched byte for byte.

The next review found a clipped sum warning in a narrow vertical two-stage example. The vertical canvas now fits the warning and spaces wide labels apart. The complete message appears in the new warning render.
