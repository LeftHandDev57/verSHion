# VSEPR formula entry

Enter sulfate as a formula and obtain its geometry for a worksheet.

## Reference

Focus the Formula field and replace the example with `SO4 2-`. The preview
shows an S centre with four O neighbours and the name tetrahedral.

Two separate scope checks use the same field. `IF7` reports that AX7 is
unsupported. `XeF6` reports that AX6E is unsupported. Both remove the previous
model. The frozen text matches the live scrape. The accepted scope for this
round is the reference's supported arrangements and error behavior.

The review found a further case. `BF2` and `AlF2` both draw as AX2E and
bent, and `BF2+` draws as AX2 and linear.

A second review checked radical and electron-deficient ions. The reference
draws `NH3+` as planar AX3E, `SiH3` as pyramidal AX3E, and `BF3+` as
planar AX3. The comparison also checked the chlorine centre in `OClF`.

The mixed-ligand checks use `PF2Cl3` and `XeOF4`. The reference chooses the two
fluorines for phosphorus's axial sites and puts oxygen opposite xenon's lone
pair.

## verSHion before

Open VSEPR Shapes. The Molecule dropdown has nine presets and no formula field.
The worksheet task stops at the opening settings.

## verSHion after

On Framework, open VSEPR Shapes under Xvfb, focus Formula, and type `SO4 2-`.
The preview updates while editing. It shows sulfur bonded to four oxygen
atoms, AX4, and the tetrahedral shape with an idealized angle of 109.5°.

In separate runs, `ClO2-` shows a chlorine centre, two oxygen neighbours,
two central lone pairs, and a bent shape. `IF7` and `XeF6` replace the drawing
with messages identifying unsupported AX7 and AX6E arrangements.

The corrected build also draws `BF2` as bent with trigonal planar electron
geometry and one unpaired electron on boron. The annotated 120° is the ideal
angle for the model.

The later desktop checks draw `NH3+` and `BF3+` as trigonal planar, both with
the ideal 120° angle. The rendered `NH3+` shows AX3E and one central unpaired
electron. The `BF3+` render shows AX3 with zero central lone pairs.

The desktop preview places both fluorines on the axial line for `PF2Cl3` and
oxygen at the apex for `XeOF4`. Tests repeat each check with the ligands typed
in the opposite order.

The BF2 and NH3+ drawings each mark the central unpaired electron with one
dot. The NH3+ and sulfate drawings place their net charges next to the model
as well as including them in the formula row.

## Result

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions to finish | 2 | — | 2 |
| Finished | Yes | No | Yes |
| Dead ends | 0 | 0 | 0 |

Both figures update while the formula is edited. verSHion keeps a fallback preset
in a separate control. Its student copy leaves the shape, electron geometry,
and angle blank.

Verdict: fewer-or-equal actions and finished.
