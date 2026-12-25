"""Small text tools."""
import re
from .util import words, clamp

__all__ = ["slugify", "camelize", "Counter", "TextError", "initials", "wrap"]

_PLURALS = []


def _plural(rule, replacement):
    _PLURALS.insert(0, (rule, replacement))


_plural(r"$", "s")
_plural(r"(x|ch|ss|sh)$", r"\1es")
_plural(r"([^aeiouy])y$", r"\1ies")

_IRREGULAR = {"person": "people", "child": "children"}


class TextError(ValueError):
    """Text that can't be handled."""


def pluralize(word):
    """The plural of an English word."""
    if not word:
        raise TextError("empty word")
    lower = word.lower()
    if lower in _IRREGULAR:
        return _IRREGULAR[lower]
    for rule, replacement in _PLURALS:
        if re.search(rule, word, re.IGNORECASE):
            return re.sub(rule, replacement, word, flags=re.IGNORECASE)
    return word


def slugify(text, sep="-", *, lower=True):
    """Text as a slug: words joined by sep."""
    parts = words(text)
    if lower:
        parts = [p.lower() for p in parts]
    return sep.join(parts)


def camelize(text, upper_first=False):
    """snake_case as camelCase (or CamelCase)."""
    head, *rest = text.split("_")
    out = head.capitalize() if upper_first else head
    return out + "".join(w.title() for w in rest if w)


def initials(*names, dots=True):
    """The first letters of names."""
    letters = [n[0].upper() for n in names if n]
    return ("." if dots else "").join(letters) + ("." if dots and letters else "")


def wrap(text, width=10):
    """Text broken into lines no longer than width."""
    lines = []
    line = ""
    for word in text.split():
        if line and len(line) + 1 + len(word) > width:
            lines.append(line)
            line = word
        else:
            line = f"{line} {word}" if line else word
    if line:
        lines.append(line)
    return lines


class Counter:
    """Counts words."""

    def __init__(self, text=""):
        self.counts = {}
        self.add(text)

    def add(self, text):
        for w in words(text.lower()):
            self.counts[w] = self.counts.get(w, 0) + 1
        return self

    @property
    def total(self):
        return sum(self.counts.values())

    def most_common(self, n=None):
        ranked = sorted(self.counts.items(), key=lambda kv: (-kv[1], kv[0]))
        return ranked[:n] if n is not None else ranked

    def __len__(self):
        return len(self.counts)

    def __repr__(self):
        return f"Counter({self.total} words)"


class TagCounter(Counter):
    """Counts #tags only."""

    def add(self, text):
        tags = [t[1:] for t in text.split() if t.startswith("#")]
        return super().add(" ".join(tags))


def summary(counter, top=2):
    """The most common words, as text."""
    pairs = counter.most_common(top)
    return ", ".join(f"{w}={c}" for w, c in pairs) or "(none)"


def ratio(a, b):
    """a / b as a percentage with one place, or None for b == 0."""
    try:
        return f"{a / b * 100:.1f}%"
    except ZeroDivisionError:
        return None


def stats(numbers):
    """The smallest, largest, mean and middle of some numbers."""
    xs = sorted(numbers)
    n = len(xs)
    middle = xs[n // 2] if n % 2 else (xs[n // 2 - 1] + xs[n // 2]) / 2
    return {"min": xs[0], "max": xs[-1], "mean": round(sum(xs) / n, 2), "median": middle}
