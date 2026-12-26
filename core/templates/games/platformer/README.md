# {Title}

A platformer, made with Elysium from the `games/platformer` template: run
and jump across a level, collect the coins, reach the flag. One file,
`src/game.ely`, runs as a window on a computer, a page in the browser and
an app on phones.

## Run it

    elysium run src/game.ely             # a window
    elysium dev src/game.ely             # in the browser, reloading on save
    elysium test src/game.ely            # the specs: the rules, played without a window

Arrows or A/D run, Space, W or Up jumps; a controller's stick and A work too.

## Make it yours

- **The level** is `level`: one string a row, a character a tile (`#` ground, `o` a coin, `P` the start, `G` the flag). Draw a new one; more rows or columns just work.
- **How it feels** is the numbers at the top: `runSpeed`, `jumpSpeed`, `gravity`, `tile`.
- **The rules** are `play` (one frame), `moveX` and `moveY` (walls and landing) and `collect` (coins and the flag).
- **The look** is `draw`: each tile, the player and the score are `game.rect` and `game.circle`. Put pictures in with `game.image("assets/hero.png", x, y, w, h)`.
- More levels: make `level` a list of levels and go to the next one where `won` becomes true.

Keep the specs at the bottom passing when you change the rules.
