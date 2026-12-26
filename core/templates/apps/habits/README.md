# {Title}

A habit tracker, made with Elysium from the `apps/habits` template: add
habits, tick them off each day, and keep your streaks going. Two screens
(the list, and one habit's last four weeks), kept between visits. One file,
`src/app.elyx`, is an iPhone, Android, desktop and web app.

## Run it

    elysium dev src/app.elyx                          # in the browser, reloading on save
    elysium run --target swiftui src/app.elyx         # native iOS, in the Simulator
    elysium build --target flutter src/app.elyx -o build/app   # iOS and Android (Flutter)
    elysium test src/app.elyx                         # the specs

## Make it yours

- **The look** is the `theme` blocks at the top (and `theme dark`): colours, `radius`, `font`.
- **The rules** are plain functions: `streak`, `toggle`, `doneOn`, `summary`. Change what counts as a streak (weekdays only, three times a week) there, and in the specs.
- **The screens** are `App` (the list) and `HabitPage` (one habit). A screen is a path: `nav.go("/habit/2")`, `nav.match("/habit/:i")`. Add one (settings, stats) with another `if nav.path() == ...`.
- **What's kept** is `load` and `save` (`storage`, as JSON): add a field to `Habit` and to both.
- Reminders: `timer.every(...)` while the app is open.

Keep the specs at the bottom passing when you change the rules.
