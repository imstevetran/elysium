# {Title}

An endless runner, made with Elysium from the `games/runner` template: the
ground scrolls faster and faster; jump over the crates, duck under the
birds, and go as far as you can. One file, `src/game.ely`, runs as a window
on a computer, a page in the browser and an app on phones.

## Run it

    elysium run src/game.ely             # a window
    elysium dev src/game.ely             # in the browser, reloading on save
    elysium test src/game.ely            # the specs: the rules, played without a window

Space or Up jumps, Down ducks; a controller's A and B work too.

## Make it yours

- **The feel** is the numbers at the top: `gravity`, `jumpSpeed`, `startSpeed`, and how fast `play` speeds up.
- **What comes** is `addObstacle`: how often birds come, how big crates are, and how far apart. Add a kind (a field on `Obstacle`): a gap in the ground, a coin worth extra distance.
- **The rules** are `play` (one frame) and `hit` (what counts as touching).
- **The look** is `draw`. Swap the rectangles for pictures with `game.image`, and add a far layer of hills that scrolls at half the speed.
- `next` gives the same run for the same `seed`: set `seed = (game.time() * 1000.0).toInt() + 1` in `restart` for a new one each time.

Keep the specs at the bottom passing when you change the rules.
