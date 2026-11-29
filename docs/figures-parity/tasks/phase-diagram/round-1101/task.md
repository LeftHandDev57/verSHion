# Phase Diagram · round 1101

Draw a custom phase diagram with a normal melting point of 1 °C and a normal boiling point of 120 °C. Keep the supplied triple and critical points fixed while editing the two normal temperatures.

## Reference

Open the Substance picker and choose Your own. Replace the normal melting temperature with 1 °C and the normal boiling temperature with 120 °C. The reference shows both temperatures in its summary at 1 atm and keeps the triple and critical values fixed. The normal melting input changes the direction of the fusion line.

The restored captures show the initial custom diagram and a rejected 12 °C melting input. The two successful replacement steps were captured on Framework in T3 Code’s incognito preview.

## verSHion before

Open the Substance picker, choose Custom, and scroll past the triple and critical point fields. The next settings are the melting slope and the isobar pressure. The diagram derives the temperatures and displays approximately 0 °C and 107 °C at 1 atm. The task stops at these calculated values.

The desktop QA runs start with Celsius and the four reference values already entered, and dismiss the app’s first-launch dialog before counting figure actions.

## verSHion after

Open the Substance picker and choose Custom. In Values, focus the critical pressure field, then press Tab twice to reach the normal melting point and enter 1. Press Tab to reach the normal boiling point and enter 120. Scroll to show both inputs in the evidence capture. The heating readout gives 1 °C and 120 °C at 1 atm, and each edit moves its matching crossing while the triple and critical points stay fixed.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Actions to finish or stop | 6 | 3 | 8 |
| Finished | Yes | Stopped | Yes |
| Dead ends | 0 | 0 | 0 |

The reference uses pointer focus and replacement typing. The verSHion QA run uses keyboard focus navigation. The student copy keeps both curve crossings and replaces the heating readings with a blank.

Verdict for the round — finished with two more actions in the verSHion run.
