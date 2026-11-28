# Normal Curve interaction task, round 1709

Enter custom tick values, including a fraction and a value beyond the opening axis.

On the reference, open Axis and fill More ticks at with `0.8, 0.9, 1, 1.1, 4.5, 1/3, 1.1`. The new axis still centers the mean, the repeated value gets one mark, and the fraction is labelled `0.3333333333`.

In verSHion, collapse Distribution, open Labels and text, scroll to Additional ticks, focus it, and type values. The ordinary live task uses the app's opening distribution and adds `107.5, 122.5`. It takes five actions in both builds. The first four captures use the previously verified panel state. A seeded render on both builds runs the exact reference list with mean 0, standard deviation 1 and no shading. This isolates the extent and fraction-label changes. The corrected render keeps the mean centered and shows all ten decimal places of the recurring fraction displayed on the reference.

The reference task took two actions. Both app builds could type the tick values, and the before build failed to preserve the center or the fraction's displayed precision. The after build passes both checks.
