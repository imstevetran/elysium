# {Title}

A landing page for a product, made with Elysium from the `web/landing`
template: a header, a headline with a call to action, features, prices,
questions and answers, and a sign-up form that checks the email. It fits a
phone, a tablet and a desktop, and has a dark mode.

## Run it

    elysium dev src/app.elyx                                  # serves it, reloading on save
    elysium build --target web --release src/app.elyx -o build/site   # the page to ship
    elysium test src/app.elyx                                 # the specs

## Make it yours

- **The words** are plain data at the top: `product`, `headline`, `pitch`, `features`, `plans` and `questions`. Change or add entries; the layout follows.
- **The look** is the `theme` blocks (and `theme dark`): colours, `font`, `headingFont`, `radius`.
- **The sections** are the views in `App`, top to bottom. Give one `anchor="name"` and a link `to="#name"` scrolls to it.
- **The form** checks the email with `isEmail`; send it somewhere with `http.post(...)` where `joined` becomes true.
- Real addresses for search engines: `"ui": {"browser": {"paths": true}}` in elysium.json.

Keep the specs at the bottom passing when you change the rules.
