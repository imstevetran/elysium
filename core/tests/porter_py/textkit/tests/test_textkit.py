import pytest

import textkit
from textkit import slugify, camelize, Counter, TagCounter, TextError
from textkit.util import clamp


@pytest.mark.parametrize("word,plural", [
    ("cat", "cats"),
    ("box", "boxes"),
    ("city", "cities"),
    ("day", "days"),
    ("person", "people"),
    ("Church", "Churches"),
])
def test_pluralize(word, plural):
    assert textkit.pluralize(word) == plural


def test_pluralize_empty():
    with pytest.raises(TextError):
        textkit.pluralize("")
    with pytest.raises(ValueError, match="empty"):
        textkit.pluralize("")


def test_slugify():
    assert slugify("Hello, World!") == "hello-world"
    assert slugify("Hello World", "_") == "hello_world"
    assert slugify("Hello World", lower=False) == "Hello-World"
    assert slugify("") == ""


def test_camelize():
    assert camelize("hello_big_world") == "helloBigWorld"
    assert camelize("hello_world", upper_first=True) == "HelloWorld"
    assert camelize("one") == "one"


def test_initials():
    assert textkit.initials("ada", "grace") == "A.G."
    assert textkit.initials("ada", "", "linus", dots=False) == "AL"
    assert textkit.initials() == ""


def test_wrap():
    assert textkit.wrap("the quick brown fox jumps", 10) == ["the quick", "brown fox", "jumps"]
    assert textkit.wrap("") == []


def test_counter():
    c = Counter("the cat and the hat")
    assert c.counts["the"] == 2
    assert len(c) == 4
    assert c.total == 5
    assert c.most_common(1) == [("the", 2)]
    assert repr(c) == "Counter(5 words)"
    c.add("The end")
    assert c.counts["the"] == 3
    assert textkit.summary(c) == "the=3, and=1"


def test_tag_counter():
    c = TagCounter("#a b #a #c")
    assert c.most_common() == [("a", 2), ("c", 1)]
    assert isinstance(c, Counter)
    assert textkit.summary(TagCounter("")) == "(none)"


def test_numbers():
    assert textkit.ratio(1, 3) == "33.3%"
    assert textkit.ratio(1, 0) is None
    assert textkit.stats([3, 1, 2]) == {"min": 1, "max": 3, "mean": 2.0, "median": 2}
    assert textkit.stats([4, 1, 2, 3])["median"] == 2.5
    assert clamp(-3) == 0
    assert clamp(30, high=20) == 20
    assert 7 // 2 == 3 and -7 // 2 == -4 and -7 % 3 == 2


def test_lists_and_text():
    xs = [1, 2, 3, 4, 5]
    assert xs[-1] == 5
    assert xs[1:3] == [2, 3]
    assert xs[::-1] == [5, 4, 3, 2, 1]
    assert "abc"[::2] == "ac"
    assert [x * x for x in xs if x % 2] == [1, 9, 25]
    assert {k: v for k, v in [("a", 1)]} == {"a": 1}
    assert " a b ".strip().split(" ") == ["a", "b"]
    assert "{}-{:>3}".format("x", 7) == "x-  7"
    assert "%s=%d" % ("n", 4) == "n=4"
    assert f"{3.14159:.2f}" == "3.14"
    assert str(None) == "None" and str(True) == "True"
    assert 3 in xs and 9 not in xs
    assert sorted(["b", "a"]) == ["a", "b"]
    assert max([3, 1, 2]) == 3 and min(4, 2) == 2
    assert list(zip([1, 2], "ab")) == [(1, "a"), (2, "b")]
