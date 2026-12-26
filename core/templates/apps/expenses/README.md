# {Title}

An expense tracker, made with Elysium from the `apps/expenses` template:
note what you spend by category, and see where the month's money went
against a budget. Amounts are exact decimals, so they add up to the cent.
Kept between visits. One file, `src/app.elyx`, is an iPhone, Android,
desktop and web app.

## Run it

    elysium dev src/app.elyx                          # in the browser, reloading on save
    elysium run --target swiftui src/app.elyx         # native iOS, in the Simulator
    elysium build --target flutter src/app.elyx -o build/app   # iOS and Android (Flutter)
    elysium test src/app.elyx                         # the specs

## Make it yours

- **The look** is the `theme` blocks at the top (and `theme dark`).
- **The categories** are `categories`; the budget is the `budget` state (make it a setting kept in `storage`).
- **The money** is plain functions: `total`, `byCategory`, `left`, `isAmount`. Amounts are `big.decimal`, never Floats, so they stay exact. Change currencies or add tax there, and in the specs.
- **What's kept** is `load` and `save` (`storage`, as JSON): add a date to `Expense` (`datetime.now()`) and group by month.
- A server: keep expenses in a database with `sql.open(...)` and `server.listen` (see `elysium new server`), and fetch them with `http`.

Keep the specs at the bottom passing when you change the rules.
