"""Helpers for textkit."""
import re

_WORD = re.compile(r"[A-Za-z0-9]+")


def words(text):
    """The words of a text, in order."""
    return _WORD.findall(text)


def clamp(n, low=0, high=10):
    """n kept between low and high."""
    if n < low:
        return low
    if n > high:
        return high
    return n
