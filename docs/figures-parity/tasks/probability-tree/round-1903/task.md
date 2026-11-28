# Interaction task for probability-tree · round 1903

Clear the probability of heads on the first flip and give students just that branch probability to fill in.

## Reference

Clear the first heads probability field. The heads branch and the two products that depend on it are blank. The tails branch and both tails products stay numeric.

## verSHion before

Start from two fair coin flips by seeding the first and second stage fields with `H 0.5, T 0.5` for Xvfb. Remove the first probability, leaving `H, T 0.5`. The branch parser rejects the missing value.

## Design decision

A stage is a comma-separated list in which the last token is the probability. Simply accepting absence for all labels would conflict with valid entries ending in a single-letter probability. For example, `Group A` can describe outcome Group with unknown probability A, or outcome Group A with an omitted probability. An explicit blank marker such as `H _` extends the input syntax. Separate outcome and probability fields would let a teacher clear the probability directly.

## verSHion after

Enter `H _, T 0.5` in **First stage**. The first heads branch shows an empty box. Its two products have answer lines. The first tails branch, second-stage probabilities, and both tails products retain their values.

| | Reference | verSHion before | verSHion after |
|---|---:|---:|---:|
| Field edits | 1 | 1 | 1 |
| Finished | Yes | No | Yes |

The reference clears a probability cell. verSHion uses an explicit blank marker inside its stage field.
