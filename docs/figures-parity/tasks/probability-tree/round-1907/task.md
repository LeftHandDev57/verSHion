# Interaction task for probability-tree · round 1907

Blank the four path names on a two-flip coin tree, then hide and restore them. Keep the branches and the path probabilities visible.

## Reference

Open **Labels** and select **Blank**, **Hide**, and **Show** under **Path names**. The names become answer lines, then disappear, then return. The known products remain 0.25.

## verSHion before

Seed both fair-coin stages for Xvfb and open **Labels and text**. The panel offers a path-name separator and an outcome control. The path names stay visible while products are shown.

## verSHion after

Open **Labels and text** and use **Path names** to choose **Blank**, **Hide**, and **Show**. Blank displays four answer lines for the names. Hide removes the names and the equals signs. Show restores the names. Both branches and their probabilities stay visible, along with all four 0.25 products.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions excluding scrolling and setup | 4 | 1 | 4 |
| Finished | Yes | No | Yes |

The first independent check reproduced a clipped long title in Hide mode. The revised figure keeps the canvas width when hiding names. The long title renders identically in Show and Hide.
