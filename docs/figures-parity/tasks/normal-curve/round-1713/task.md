# Normal Curve interaction task, round 1713

Show the empirical section percentages and keep the shaded-region cutoff labels readable.

Open the reference guide panel and select Empirical rule. The labels give 34%, 13.5%, 2.35%, and 0.15% on each side. In both app builds, collapse Distribution, open Distribution guides, and select Empirical rule. The reference takes two actions and the app takes three.

The unchanged board and guide panel screenshots carry over from round 1712. The final selection was replayed on the rebuilt app. Seeded before and after renders show Above shading at 135. The 2.35% label collided with 135 before the fix and is now vertically separated. A large-label export also checks 149 and 0.15%. The student copy hides the region probability, and the labels stay legible on the greyscale Print copy.

The seeded Above cases explicitly set the stored upper bound beyond the visible cutoff so the label-placement check exercises the intended value. The ordinary one-sided flow has a separate existing issue. Above with a visible cutoff of 135 and the hidden bound left at 115 shades from 115. Below with a visible cutoff of 70 and the hidden bound left at 85 shades up to 85. Both one-sided capabilities already have frozen credit, so this round leaves that scoring decision with the owner.
