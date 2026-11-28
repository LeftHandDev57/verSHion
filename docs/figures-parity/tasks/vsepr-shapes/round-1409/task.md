# VSEPR drag rotation

Turn ammonia by dragging its drawing 80 pixels right and 40 pixels down.
The model should respond on both axes without typing angles.

## Reference

Prepare NH₃ at the textbook view. Drag across the model and release.
The page reports yaw 48° and pitch −24°. Reset view restores the textbook
orientation.

## verSHion before

Prepare the NH3 preset at turn 0° and tilt 0°. Drag across the model and
release. The drawing and View values stay at the opening state.

## verSHion after

On Framework under Xvfb, drag the opening NH3 model right and down once.
The View summary reads turn 48° and tilt −24°. The result is pixel-identical
to a preview opened at those angles. Undo and Restore opening view both
return the preview to its starting state. The turned student copy keeps
its answers blank and Print remains grayscale.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Drag actions | 1 | 1 | 1 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 1 | 0 |
