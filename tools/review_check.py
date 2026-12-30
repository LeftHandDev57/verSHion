"""Temporary file to test automatic PR review. Not used by verSHion; this PR will not be merged."""


def average(values):
    """Return the mean of a list of numbers, or 0 for an empty list."""
    if not values:
        return 0
    return sum(values) / len(values)
