# {Title}

A top-down arena game, made with Elysium from the `games/arena` template:
move with one hand, aim and fire with the other, and last through waves of
enemies that close in. One file, `src/game.ely`, runs as a window on a
computer, a page in the browser and an app on phones.

## Run it

    elysium run src/game.ely             # a window
    elysium dev src/game.ely             # in the browser, reloading on save
    elysium test src/game.ely            # the specs: the rules, played without a window

WASD moves, the mouse aims and its button fires. On a controller, the left
stick moves and the right stick aims and fires.

## Make it yours

- **The feel** is the numbers at the top: `playerSpeed`, `shotSpeed`, `enemySpeed`, `fireEvery`.
- **The waves** are `spawnWave`: how many enemies come and where from. Give enemies a kind (a field on `Body`) for ones that are faster, bigger or take two hits.
- **The rules** are `play` (one frame): moving, firing, the enemies closing in, hits and the end.
- **The look** is `draw`. `game.tone(440.0, 0.05)` beeps on a hit; `game.image` draws pictures.
- Power-ups: a list of `Body` that the player picks up with `hits`, changing `fireEvery` for a while.

Keep the specs at the bottom passing when you change the rules.
