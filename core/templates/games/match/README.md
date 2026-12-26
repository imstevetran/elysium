# {Title}

A tile-matching puzzle, made with Elysium from the `games/match` template:
swap two neighbouring tiles to line up three or more of a colour; they
clear, the tiles above fall, and new ones drop in. Score as much as you can
in 30 moves. One file, `src/game.ely`, runs as a window on a computer, a
page in the browser and an app on phones (a tap is a click).

## Run it

    elysium run src/game.ely             # a window
    elysium dev src/game.ely             # in the browser, reloading on save
    elysium test src/game.ely            # the specs: the rules, played without a window

Click a tile, then a tile beside it, to swap them.

## Make it yours

- **The board** is the numbers at the top: `size`, `colours` (and `palette`, one colour each), `movesPerGame`.
- **The rules** are `swap` (a move, undone when it makes no line), `matches` (what counts as a line), `clear` (the score) and `fall`.
- Bigger rewards: score a line of four or five more in `clear`, or give a tile a kind that clears its whole row.
- Levels: a target score to reach in the moves, then a bigger board or more colours.
- **The look** is `draw`. Tiles are circles; put pictures in with `game.image`, and slide them as they fall with `ease.tween`.

Keep the specs at the bottom passing when you change the rules.
