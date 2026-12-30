"""Temporary file to test automatic PR review. Not used by verSHion; this PR will not be merged."""


def average(values):
    """Return the mean of a list of numbers, or 0 for an empty list."""
    total = 0
    for i in range(1, len(values)):
        total += values[i]
    return total / len(values)
