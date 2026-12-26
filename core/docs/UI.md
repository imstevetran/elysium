## UI Coding in Elysium

Elysium has a **declarative, reactive UI layer** built from the language's own constructs (`state`, `if`, `for`, `bc`, `only`). A UI reads like a description of what's on screen, with no manual wiring between state and views.

---

### Core UI Concepts

1. **A component describes a tree of views.** When its state changes, the UI updates by itself.

2. **State.** `state` declares a variable the component owns. Any view that reads it updates when it changes.

3. **Views are descriptions**, not objects to change: there's no DOM to query. Each target's runtime finds what changed and updates the real UI.

4. **Event handlers** are code attached to views: `onClick={...}`.

UI goes in `.elyx` files, with views written as tags in a `render` block. The same views can also be written as calls (`Column { Text("Hi") }`) in a `.ely` file; both compile to the same thing.

---

### Syntax and Examples

#### 1. Basic Component with State

```elysium
/// Summary: A simple counter with increment button.
component Counter {
    state count = 0 bc "current counter value"

    render {
        <Column spacing={8}>
            <Text>"Count: " + count</Text>
            <Button label="Increment" onClick={count = count + 1} />
        </Column>
    }
}
```

#### 2. Conditional Rendering with `if`

```elysium
component Greeting {
    state isLoggedIn = false

    render {
        <Column>
            if isLoggedIn {
                <Text>"Welcome back!"</Text>
            } else {
                <Button label="Log in" onClick={isLoggedIn = true} />
            }
        </Column>
    }
}
```

#### 3. Using `only` as a Guard

`only cond do { ... }` runs its block only when the condition holds. In a view tree, use `if`:

```elysium
component SecureContent {
    state userRole = "admin"

    render {
        <Column>
            if userRole == "admin" {
                <Text>"Top secret data"</Text>
            }
            <Button label="Sign out" onClick={
                only userRole != "" do {
                    userRole = ""
                }
            } />
        </Column>
    }
}
```

#### 4. Lists with `for`

```elysium
/// Summary: Display a list of items.
component ItemList(items: [String]) {
    render {
        <Column>
            for item in items {
                <Row>
                    <Checkbox checked={false} />
                    <Text>{item}</Text>
                </Row>
            }
        </Column>
    }
}
```

#### 5. Two‑way Binding

`value=name` (or `value <- name` in the call form) binds an input to state: typing changes `name`.

```elysium
component NameEditor {
    state name = "Alice"

    render {
        <Column>
            <Text>"Your name:"</Text>
            <TextField value=name />
            <Text>"Hello, " + name</Text>
        </Column>
    }
}
```

The same component in the call form:

```elysium
component NameEditor {
    state name = "Alice"

    Column {
        Text("Your name:")
        TextField(value = name)
        Text("Hello, " + name)
    }
}
```

#### 6. Event Handlers with `bc`

```elysium
func isValidForm() -> Bool { true }

func submitData() {
    print("sent")
}

component SubmitButton {
    render {
        <Button label="Submit" onClick={
            bc isValidForm(), "Form must be valid before submitting"
            submitData()
        } />
    }
}
```

#### 7. Styling

Views take attributes for their look: `color`, `background`, `padding`, `width`, `height`, `spacing`, and for text `size` and `bold`. A `Text` also takes `weight` (100 to 900; bold is 700), `font` (a family, or `"heading"` and `"body"` for the theme's `headingFont` and `font`), `letterSpacing` (in points), `lineHeight` (a multiple of the size), `align` (`"start"`, `"center"`, `"end"`: where its lines go in its box, so give one line a `width` to see it) `tabular={true}` (every digit as wide, for figures that line up) and `lines` (the most lines it takes: `lines={1}` keeps it on one line, and what doesn't fit ends in "…"; a Button's label takes it too).

**Vector drawing.** `<Svg path="M24 96.8 120 20 216 96.8" stroke="#1f3a5f" strokeWidth={12} width={64} />` draws SVG path data (every command, arcs too) on every target, for a logo, an icon, a progress ring or a small chart. `stroke` and `strokeWidth` draw its line (with round ends) and `fill` fills it; with neither it's filled in the text colour. `viewBox="0 0 24 24"` is the room its coordinates are in, as in an SVG file; without one it's the path's own bounds. It's scaled to fit its `width` and `height`, keeping its shape, and given one of them the other follows. A path can be worked out in code (`path={ring(done)}`). `dash="6 4"` dashes its line (on, off, as SVG's `stroke-dasharray`). An Svg of several paths, each drawn its own way, takes `paths`: a list of records with the same names, drawn in order in one box round them all:

```elysium
component Route {
    render {
        <Svg
            paths={[
                {"path": "M4 30C20 4 44 4 60 30", "stroke": "#1f3a5f", "strokeWidth": 2, "dash": "6 4"},
                {"path": "M4 26a4 4 0 1 1 0 8a4 4 0 1 1 0-8", "fill": "#e9a23b"},
            ]}
            width={96}
        />
    }
}
```

See `examples/vector.elyx`.

**A line in several styles.** A `Text` that holds `<Span>`s is one paragraph, wrapping as one, each run in its own style: `<Text><Span weight={600}>"Why this house. "</Span>"One level fits."</Text>`. A Span takes `weight`, `bold`, `italic`, `underline`, `size`, `font`, `color` and `background` (a chip in a sentence: `<Span background="primary/10" radius={4} padding="0 4">`; on phones its background has no corners or padding), and the text and `{values}` between them are runs too (`examples/spans.elyx`).

**For screen readers.** `<Text heading={1}>` is a heading, 1 (the page's title) to 6: an `<h1>` on the web, a header with its level in Flutter, SwiftUI and Compose. A `Button` or a clickable `Card` takes `heading={3}` too: a heading that holds the button (`<h3><button>` on the web), as a list of sections that open and close has, so a screen reader can jump between them. It doesn't change how the text looks. Any view takes `description="Close"`, which is what a screen reader says for it (give one to a button that shows only an icon), `pressed={starred}` for a toggle that's on, and `expanded={open}` for something that opens, such as a menu or a section. See `examples/access.elyx`. `radius={8}` rounds the corners, `border="1 #e4e4e7"` draws a line around the view (its width, then its colour; a colour alone is 1 wide), and `shadow={2}` floats it over what's under it (0 for none, up to 4). These three work on every view and every target, game menus included.

**Buttons that hold views.** `<Button>"Save"</Button>` shows its label; given views, it shows them instead, so a button can have an icon beside its label and the type of a design, and keeps its own hover, press and focus ring on every target:

```elysium
component Toolbar {
    state saved = 0

    render {
        <Button onClick={saved = saved + 1}>
            <Row spacing={8} align="center">
                <Svg path="M5 3h11l3 3v15H5z" stroke="#ffffff" strokeWidth={2} viewBox="0 0 24 24" width={18} />
                <Text weight={600}>"Save"</Text>
            </Row>
        </Button>
    }
}
```

A Button with a label takes `size`, `weight`, `font`, `letterSpacing` and `tabular` itself, and so does a `TextField`, which also takes `keyboard="number"` (or `"decimal"`, `"email"`, `"phone"`, `"url"`): the phone's keyboard for it, an `inputmode` on the web. It takes `maxLength={5}` (no more characters can be typed), `autocomplete="postal-code"` (what the system may fill in: `"postal-code"`, `"email"`, `"name"`, `"tel"`, `"one-time-code"`, `"street-address"`, `"username"`, `"new-password"`, `"current-password"`) and `secure={true}` (a password: what's typed is hidden). A `Card` with `onClick` is a button for the keyboard and screen readers too: Tab reaches it, Enter or Space clicks it, and a screen reader calls it a button. See `examples/buttons.elyx`.

**How a view looks.** `shadow="0 8 24 #1c191722"` is a soft shadow as a design gives it: its offset across and down, its blur, then its colour (`#rrggbbaa` and `"text/13"` are see-through), blurred the same on every target. Several go one after another, separated by commas (`shadow="0 1 2 #0F1E33/6, 0 8 24 #0F1E33/8"`: a contact shadow under a wide soft one); a fourth number is the spread (`"0 0 0 1 #0F1E33/8"`, a hairline ring), and `inset` puts one inside the edge (`"inset 0 0 0 2 primary"`; on Flutter and SwiftUI an inset shadow is a ring as wide as its spread); `shadow={0}` or `"none"` turns off a view's shadow, a `Card`'s own one too. `background` takes a gradient, `"gradient(135, #1f3a5f, #3d6a9e)"` (its angle as in CSS, 180 going down, then two or more colours), or a grid of dots, `"dots(#d6cfc0, 16, 1.5)"` (their colour, how far apart, how big, and a colour under them last if they need one). `opacity={0.5}` lets what's under a view show through. `hoverBackground` and `hoverColor` are its colours under the mouse, and `pressedBackground` its background while it's pressed, on any view (a `Card` that opens something, a row of a list), on the web, Flutter, SwiftUI (a mouse or trackpad on an iPad or a Mac) and Compose. A `Button` or a `Card` that opens something lightens a little under the mouse and darkens while pressed; given its own `hoverBackground` or `pressedBackground`, it shows exactly that colour instead. See `examples/look.elyx`.

**The focus ring.** What the keyboard reaches (a button, a card that opens, a link, a text field) shows a ring when it has the keyboard's focus: the theme's `focus` colour (or `primary`), `focusWidth` points wide (2 by default), as in `theme { focus: "#2e7d32", focusWidth: 3 }`. A view's own `focusRing="3 #2e7d32"` (width, then colour) changes it, and `focusRing="none"` draws none (give such a view another way to show it's focused). Inside a view that clips (rounded corners, a card, a scrolling view), the ring is drawn inside the view, so the corners don't cut it off, and so it is for a view at the window's edge, where outside it would be off the screen; on Flutter, SwiftUI and Compose it is always drawn inside. A tap or a click shows no ring, only the keyboard. See `examples/focus.elyx`. A view's `width` and `height` include its padding and border, on every target, so a padded view stays inside the room it's given. See `examples/cards.elyx`.

```elysium
component Warning {
    render {
        <Column padding={12} background="#fff3f3">
            <Text color="red" size={24} bold={true}>"Important"</Text>
        </Column>
    }
}
```

**A theme.** A `theme` block at the top of a file gives the app's colours by role, its font and its corners, once for the whole app. `theme dark { ... }` gives the ones that change in dark mode (the rest come from the first), and the app follows the system as it switches.

```elysium no-run
theme {
    primary: "#1f3a5f"
    danger: "#b42318"
    background: "#f6f1e7"
    surface: "#ffffff"
    text: "#1c1917"
    font: "Georgia"
    headingFont: "Futura"
    radius: 6
}

theme dark {
    primary: "#93c5fd"
    onPrimary: "#0b1220"
    background: "#0c0a09"
    text: "#f5f5f4"
}
```

A font can be a file in the program's `assets` folder: `font: "assets/fonts/Geist.ttf"` (the theme's `font` or `headingFont`, or a `Text`'s `font`). The app carries it and loads it as it starts, and its family is its file name. A `.ttf` or `.otf` works on every target; a `.woff2` works on the web only. A variable font (one file with every weight) draws each `weight` from its own weight axis on every target, so `weight={650}` is 650; a font of one weight is made bolder instead.

The built-in views use the roles: a `Button` is `primary` with `onPrimary` (white unless given) on it, the page is `background`, text is `text`, and `radius` rounds buttons and cards. Any colour can name a role instead of a colour (`background="surface"`, `color="muted"`; a role of your own works too), and `<Button variant="danger">` takes its colour from that role (`onDanger` for its text); `danger`, `success` and `warning` have a standard red, green and amber when the theme names none. A control inside a `Card` with `onClick` (a checkbox, a button, a field, a link) answers its own click, not the card's. Each target uses its own way: CSS variables and `prefers-color-scheme` on the web, `ThemeData` on Flutter, the tint, a custom font and dynamic colours in SwiftUI, and `MaterialTheme` on Compose (its `font` is a system family there: `"serif"`, `"monospace"`). See `examples/theme.elyx`.

A game uses the theme too. Its `game.ui` menus take the roles the same way: a `Card` is `surface`, a `Button` is `primary` or its `variant`, text is `text`, and `radius` rounds them. Its own drawing can name a role wherever a colour goes (`game.rect(x, y, w, h, "primary")`). A game follows dark mode as it starts (`ELYSIUM_APPEARANCE=dark` or `light` overrides it natively). See `examples/game/themed_menu.elyx`.

A colour or a role with a slash and a percentage after it is see-through: `"surface/50"` is the surface colour at half opacity, and `"#000000/30"` a light shadow. It works in views (`background="surface/80"`, a glass panel) and in a game's drawing, on every target. A colour written out that is neither a colour nor one of the theme's roles is a compile error that names the roles (`"surfaceE6"` asks for `"surface/90"`); one made while running draws white and prints a warning once. See `examples/game/glass.ely`.

**The mouse pointer.** A `Button`, or a `Card` with an `onClick`, shows the pointing hand by itself. It lightens under the mouse and darkens while pressed, coloured ones included. `cursor="..."` on any view sets its own pointer: a CSS name (`"pointer"`, `"grab"`, `"grabbing"`, `"text"`, `"crosshair"`, `"move"`, `"none"`...) or a picture beside the page (`cursor="hand.png 4 2"`, with its hot spot after the name).

| Where | What it shows |
| --- | --- |
| Web | Every CSS name and pictures |
| Flutter | The names; a picture shows the arrow |
| Mac (SwiftUI) | Pointer, grab, grabbing, text and crosshair |
| iPad (SwiftUI) | The pointer takes the view's shape for pointer and grab |
| Android with a mouse (Compose) | A hand for pointer, grab and move; text; crosshair |

See `examples/pointer.elyx`.

**Motion.** `transition="fade"`, `"slide"` (up from a little below) or `"scale"` (grows from smaller, with a small overshoot) says how a view comes in when it appears: a new row in a list, a line shown by an `if`. `animate={true}` makes changes to a view's `width`, `height`, `padding`, `background` and `color` glide over a quarter of a second instead of jumping. It works on the web (CSS), Flutter (`AnimatedContainer`), SwiftUI and Compose. A phone set to reduce motion shows views without the entrance. Views leave at once (no exit animation yet).

**Timers and a splash.** Any view takes `onAppear={...}`, which runs once, after the draw that first shows it. `timer.after(ms, f)` runs a function later and `timer.every(ms, f)` again and again (`timer.cancel(id)` stops it), and the app draws again after each run, so a splash moves on by itself:

```elysium
component App {
    state ready = false

    render {
        <Column onAppear={timer.after(1500, () -> { ready = true })}>
            if ready {
                <Text>"Home"</Text>
            } else {
                <Text>"Loading"</Text>
            }
        </Column>
    }
}
```

**Screens with an address.** `nav.path()` says which screen the app shows (`"/"` at first), `<Link to="/house/3">"Oak Lane"</Link>` goes to one when it's clicked (or `nav.go("/house/3")` from a handler), and `nav.back()` comes back (`nav.canGoBack()` says whether there's anywhere to go back to). `nav.match("/house/:id")` reads a path's parts (`{id: "3"}`, or nil when it isn't that screen), as `server.route` does for a server. `nav.replace(path)` changes the screen without adding to the history (after signing in, say). The app draws again after each change, so the render picks the screen:

```elysium
component App {
    render {
        <Column spacing={8}>
            <Link to="/settings">"Settings"</Link>
            if nav.path() == "/settings" {
                <Text>"Settings"</Text>
            } else if nav.match("/house/:id") != nil {
                <Text>{"House " + nav.match("/house/:id").id}</Text>
            } else {
                <Link to="/house/3">"House 3"</Link>
            }
        </Column>
    }
}
```

On the web the path is in the page's address (`index.html#/house/3`), so a screen can be bookmarked, shared and reloaded, the browser's back and forward buttons move through the screens, and a new screen starts at the top of the page; a click that asks for a new tab opens one. Flutter and Android's back gesture goes back through the screens too, and leaves the app from the first. A `to` that is a web address (`"https://..."`, `"mailto:..."`) opens in the browser (a new tab on the web). A page starts titled with the project's name (`name` in elysium.json), and a `<Screen title={...}>` names the browser's tab as it shows, so each screen can name its own. A Screen also draws its title (a heading on the web, the app bar on phones) and pads its views by 16; a designed page that has its own heading writes `<Screen title="Pricing · Acme" showTitle={false} padding={0}>`: the title only names the tab (or the window, or the app in the app switcher), and the page draws from the screen's edge (`examples/titled.elyx`). A Link's text takes Text's type (`size`, `weight={500}`, `font`, `letterSpacing`) and is underlined unless `underline={false}`, and a Link holds views when given some: `<Link to="/"><Svg ... description="Home" /></Link>` (a logo that goes home) or `<Link to="/start"><Row padding="10 18" radius={999} background="primary">...</Row></Link>` (a pill), not underlined. Each is a real link, so on the web a middle click or Ctrl-click opens it in a new tab (`examples/links.elyx`). **A section of a screen**: any view takes `anchor="pricing"`, and `<Link to="/#pricing">` (or `nav.go("/#pricing")`) goes to the screen `/` and scrolls that view to the top once it has drawn; `"#pricing"` is a section of this screen. `nav.path()` stays `"/"`. On the web the address keeps the section (`index.html#/#pricing`), so a reload or a shared link lands on it; on phones it scrolls the screen's list, even to a row not drawn yet (`examples/sections.elyx`). From code, `nav.scrollTo("pricing")` scrolls there smoothly and `nav.jumpTo("pricing")` at once, leaving the address as it is, so a section can have a path of its own: the screen at `/pricing` draws the home screen and calls `nav.jumpTo("pricing")` in its `onAppear`. A section asked for before its view is drawn (an address opened behind a launch screen, or a view that comes later) waits for it, until the screen changes; a page that opens at a section is there at once, and a click glides. `nav.section()` is the section in the address (`"pricing"` for `/#pricing`, or nil), for a list of sections that marks the current one, and `nav.replace("/#pricing")` keeps the section, so an old address can lead to the new one without a step in the history (`examples/section_paths.elyx`). **Real paths**: `"ui": {"browser": {"paths": true}}` in elysium.json puts the path in the address itself (`example.com/house/3`, through the history API) and a section in its hash (`example.com/#pricing`), so search engines, link previews and a server's logs see each screen's own address, and Links get those hrefs. Its host must serve index.html for any path: the build writes `404.html` (GitHub Pages) and `_redirects` (Netlify, Cloudflare Pages); elsewhere, send every path without a file to index.html. `elysium dev` does that by itself. A site served from a folder rather than its domain's root says so with `"base": "/docs/"` beside `paths` (or `elysium build --base /docs/`): its screens' paths are under it (`example.com/docs/house/3` is `"/house/3"`). `elysium build --target web --paths` or `--hash` chooses for one build whatever elysium.json says, so one project can build both. A view keyed by the path, `<Column key={nav.path()} onAppear={...}>`, starts over on each address, Back and Forward too, even when the screen it's on stays the same. See `examples/screens.elyx`.

A browser slows a background tab's timers but doesn't stop them, as it stops animation frames, so time a splash with a timer, not a `<Game>`'s frames. A web page shows its app's first draw before its code has loaded: the build runs the app once (on Node) and writes that draw into `index.html`, so a splash is on the screen at once and stays exactly where it is when the app takes over (`examples/splash.elyx`). Where that first draw reads what differs between visitors (the window's size, saved storage) the page shows a launch screen instead, as it does on a screen's own address (`#/house/3`) or when Node isn't installed: the theme's background (its dark one in dark mode) with the app's name in its primary colour, or a picture: `"ui": {"browser": {"launch": "logo.png"}}` in elysium.json. It fades out once the app has drawn. `ELYSIUM_NO_PRERENDER=1` leaves the first draw out.

```elysium
component Notes {
    state notes: [String] = []
    state big = false

    render {
        <Column spacing={8}>
            <Button label="Add" onClick={notes = notes + ["Note"]} />
            <Button label="Grow" onClick={big = !big} />
            <Column animate={true} width={if big { 240 } else { 120 }} background={if big { "#2a9d8f" } else { "#e9c46a" }}>
                <Text>"Box"</Text>
            </Column>
            for note in notes {
                <Card transition="slide"><Text>{note}</Text></Card>
            }
        </Column>
    }
}
```

**Easing.** The `ease` module (no import, written in Elysium, the same on every target) has the usual curves: `ease.quadIn(t)`, `quadOut`, `quadInOut`, the same for `cubic` and `sine`, `backIn`/`backOut`/`backInOut` (overshoots), `elasticIn`/`elasticOut`, `bounceIn`/`bounceOut` and `smooth`. Each takes time from 0 to 1 and gives how far along to be. `ease.by(name, t)` picks one by name. `ease.lerp(a, b, t)` gives the number that share of the way from `a` to `b`. A tween moves one number for you: `let slide = ease.tween(40.0, 440.0, 0.5, "cubicOut")` makes one, `slide.step(dt)` moves it a frame on and gives its value, `slide.done()` says whether it has arrived, and `slide.restart()` plays it again. See `examples/easing.ely`.

**Props that may be left out.** A prop with a default after `=`, or with an optional type, needn't be given: `component Chip(label: String, size: Int = 14, tone: String = "#1f3a5f", note: String?)` is used as `<Chip label="Plain" />` (size 14, the default tone, no note) or `<Chip label="Big" size={20} />`. A default is a value written out: a number, text, `true` or `false`, `nil`, or a list or record of those. A built-in view's prop given an optional (`pressed={on}` with `state on: Bool? = nil`) is left out while it's nil. Any view takes `onLayout={(size) -> { cardHeight = size.height }}`: its size after layout, `{width, height}` in points, each time it changes (the first layout too), so layout code can use measured sizes; see `examples/measured.elyx`. A component also takes the layout props it doesn't have itself, `top`, `left`, `right`, `bottom`, `grow`, `width`, `height` and their `min`/`max` limits, to place it: `<Chip label="Share" top={8} right={8} />` is pinned in its Stack, and `<Chip grow={1} />` takes a Row's room. See `examples/props.elyx`.

**Views inside a component.** A component that holds other views, like a card or a dialog, takes a prop `children: Views`. The views written between its tags become `children`, and `{children}` in its markup puts them in. Their handlers change the state of the component that wrote them, as if they were written there. With nothing between its tags, `children` is empty.

```elysium
component Panel(title: String, children: Views) {
    render {
        <Column spacing={4} padding={8} background="#eeeeee">
            <Text bold={true}>{title}</Text>
            {children}
        </Column>
    }
}

component App {
    state n = 0

    render {
        <Panel title="Counter">
            <Text>"Count: " + n</Text>
            <Button label="Add" onClick={n = n + 1} />
        </Panel>
    }
}
```

---

### Style sheets: CSS, SCSS, Sass and Less

A style sheet is imported like a file of code, `import "styles/app.scss"` (or `.css`, `.sass`, `.less`), and a view takes its styles with `class`: `<Column class="card wide">`. Elysium doesn't ship the sheet as CSS. It turns it into the view props and the theme described above while it compiles, so the same sheet styles the web, Flutter, SwiftUI, Compose and a game's `game.ui` menus alike.

- `.card { ... }` is a class, and `Button { ... }` (a view's name) goes on every view of that kind. A view's own props win over its classes, and classes win over a view-name rule.
- `padding` (one to four sizes, as in CSS), `width`, `height`, `min-width` and the other sizes, `color`, `background` (a colour, or a `linear-gradient`, which becomes `gradient(...)`), `opacity`, `border-radius`, `border`, `box-shadow` (its first shadow, as `shadow="0 8 24 #1c1917/13"`), `cursor`, `transition` (`animate`), `font-size`, `font-weight`, `font-family`, `letter-spacing`, `line-height`, `text-align` and `font-variant-numeric: tabular-nums` (a Text's `size`, `bold` or `weight`, `font`, `letterSpacing`, `lineHeight`, `align` and `tabular`), `gap` (`spacing`), `flex`/`flex-grow` (`grow`), `justify-content`, `align-items`, `flex-wrap` and `grid-template-columns` become the matching props. Sizes are in `px`, `pt` or `rem` (16), and colours are `#rgb`, `#rrggbbaa`, `rgb()`, `hsl()`, a name, or `var(--role)` for a theme role. A see-through colour becomes `"#rrggbb/50"`.
- `.card:hover { background: ...; color: ... }` gives the class's `hoverBackground` and `hoverColor`, and `.card:active { background: ... }` its `pressedBackground`.
- `:root` variables are the theme's roles (`--on-primary` is `onPrimary`, `--radius` rounds), and `body`'s `font-family`, `background` and `color` are its `font`, `background` and `text`. `@media (prefers-color-scheme: dark) { ... }` gives the dark theme. A `theme` block in the program wins over the sheet.
- Sass and SCSS are compiled first (variables, nesting, mixins, `@use`, functions). Less works for its common part: variables (even used before they're set), nesting, mixins with and without parameters, `&:extend`, and operations.
- What a view can't show yet is left out with a warning that names it: selectors that pick views inside others (`.row .cell`), other states (`:focus`), other `@media` queries (read `screen.size()` instead), radial gradients, an `inset` shadow and `transform`. A class that no sheet has is a compile error that lists the ones there are.

See `examples/styles.elyx` and `examples/styles/app.scss`.

### Built‑in Views

| View         | Description                 | Common Attributes             |
| ------------ | --------------------------- | ----------------------------- |
| `Svg`        | A vector drawing            | `path` (SVG path data), `stroke`, `strokeWidth`, `fill`, `dash`, `viewBox`, or `paths` (several) |
| `Text`       | Simple text label           | its text, `size`, `bold`, `weight`, `font`, `letterSpacing`, `lineHeight`, `align`, `tabular`, `heading`, `color` |
| `Link`       | Text that goes to a screen or a web address | `to` (`"/house/3"` or `"https://..."`), `size`, `bold` |
| `Button`     | Clickable button            | `label` or the views it holds, `onClick`, `variant` (a theme role), `size`, `weight`, `font` |
| `TextField`  | Text input                  | `value` (two‑way), `onChange`, `size`, `weight`, `font`, `letterSpacing`, `tabular`, `keyboard` |
| `Image`      | Image display               | `src`, `width`, `height`      |
| `Column`     | Vertical stack layout       | children views, `align`, `justify` |
| `Row`        | Horizontal stack layout     | children views, `align`, `justify`, `wrap` |
| `Grid`       | Children in equal columns, row after row | `columns`, `spacing` |
| `Stack`      | Children on top of each other, at its top left | children views; a child takes `top`, `left`, `right`, `bottom` |
| `Sheet`      | A panel at the bottom of its Stack, opened by its handle | children views; `peek`, `height`, `open`, `onChange` |
| `ScrollView` | Scrollable container        | `horizontal={true}` (scrolls sideways, its views in a row), `spacing` |
| `ListView`   | Scrollable list that draws only the rows on screen | rows as children (`for r in rows { ... }`), `spacing` |
| `Game`       | A game in a box of the page | `onFrame={(dt) -> ...}`, `width`, `height` |

**A game inside a page.** `<Game onFrame={(dt) -> { ... }} />` runs a frame function in a box of the page, about 60 times a second, and every `game.*` call works inside it: `game.width()` and `game.height()` are the box's size, the mouse and touches are read over the box, keys go to it once it's clicked, and 3D (`game.camera`, `game.cube`, ...) draws in it. The frame function can change the component's state, so a click on a plan can pick a room in an inspector beside it, while the rest of the page stays real page views: text you can select, links, scrolling. Game drawing in the box takes the app's theme roles. On the web it's a `<canvas>`, and in a Flutter app (iOS, Android, desktop) a `CustomPaint` with the same drawing. Without `width` it fills its row (300 wide where the row leaves it free), and it's 300 tall without `height`, unless it's stretched across a Row (`align="stretch"`) or grows in a Column (`grow={1}`): then it's as tall as the room it's given. See `examples/game_view.elyx`.

Any view or component also takes `key`. In a list that changes, give each item's view a key that names the item, so a component's `state` stays with its item when others are added, removed or moved:

```elysium no-run
for p in people {
    <PersonRow key={p.id} person={p} />
}
```

Without a key, a view is matched by its position, so removing the first row would hand its state to the next one. Keys work the same on every target: Flutter gets a `ValueKey`, the web runtime and the native hosts match children by key. A built-in view takes one too, and a new key makes a new view, so `<Column key={n} onAppear={...}>` runs its `onAppear` again each time `n` changes (`examples/keyed_again.elyx`).

### Forms and checking what was typed

A `<Form onSubmit={...}>` holds fields and a button: Enter in any of its `TextField`s sends it, and so does a `<Button submit={true}>`, on every target. A `TextField` takes a `label` (shown above it and read by screen readers) and an `error` (a `String?`, shown under it in red while it isn't nil). The `form` module (no import) checks the values with rules written once:

```elysium
let rules = {
    "email": ["required", "email"],
    "zip": ["required", "digits", "length:5|A ZIP code has 5 digits."]
}

component Signup {
    state email = ""
    state zip = ""
    state errors: Any = {}
    state done = false

    render {
        <Form spacing={12} onSubmit={
            errors = form.check({"email": email, "zip": zip}, rules)
            done = form.valid(errors)
        }>
            <TextField label="Email" value=email keyboard="email" autocomplete="email" error={form.error(errors, "email")} />
            <TextField label="ZIP code" value=zip keyboard="number" maxLength={5} error={form.error(errors, "zip")} />
            <Button label="Send" submit={true} />
        </Form>
    }
}
```

On the web a Form is a real `<form>` and its submit button a submit button, so the browser sees it sent (a password manager offers to save, and Enter works as it always does); a component of yours given `submit={true}` sends the form through its `onClick` prop, and one that takes a `submit: Bool = false` prop of its own and hands it to its Button (`<Button label={label} submit={submit} onClick={onClick()} />`) is the form's real submit button on the web. A field's label is a `<label>` (a click on it goes to the field), and its error is said by screen readers (`aria-invalid`, VoiceOver's hint, TalkBack's error). `labelSize`, `labelWeight`, `labelColor`, `errorSize`, `errorWeight` and `errorColor` style them, and `fieldSpacing` is the room between the label, the field and the error (4 by default). `hint="5 digits, or leave it out"` is a note under the field while there's no error (the error takes its place), in the theme's `muted` colour or grey, styled by `hintSize`, `hintWeight` and `hintColor`; screen readers hear it as what describes the field, not as an error. Spans inside a TextField are its label, each in its own type: `<TextField value=zip><Span>"ZIP "</Span><Span color="#6b7280">"(optional)"</Span></TextField>`; the error is in the theme's `danger` colour when it has one. A `<Span wrap={false}>` keeps its words on one line.

`form.check(values, rules)` gives a record with a message for each field that breaks a rule (the first it breaks), and `{}` when all is right; `form.valid(errors)` asks whether it's empty and `form.error(errors, "zip")` gives one field's message or nil. The rules are `"required"`, `"email"`, `"number"`, `"digits"`, `"url"`, `"phone"`, `"min:18"`, `"max:99"`, `"minLength:8"`, `"maxLength:40"`, `"length:5"`, `"pattern:[A-Z]{2}[0-9]+"` and `"same:password"` (it matches another field); only `"required"` minds an empty field. `"rule|message"` gives a rule its own words. `form.rule(value, rule, values)` checks one value. The same rules run on a server (`form.check(req.body, rules)`), so a form is checked the same way on both sides. See `examples/signup.elyx`.

### Laying views out

A `Row` or `Column` places its children `spacing` apart. `justify` says where they go along it: `"start"` (the default), `"center"`, `"end"`, or with the room left over shared out, `"between"`, `"around"` and `"evenly"`. `align` says where they go across it: `"start"`, `"center"`, `"end"` or `"stretch"` (as wide as the Column, or as tall as the Row's tallest). A Row's children are centred across it unless it says otherwise; a Column's start at its left. A child with `grow={1}` takes the room its Row or Column leaves over (two children with `grow={1}` and `grow={2}` share it one to two). In a Column that comes from its `height`; a Row is as wide as the room it's given. The app's outermost view with `grow={1}` fills the window (or the phone's screen), so `<Column grow={1} justify="center" align="center">` centres a splash without reading `screen.height()`, and a growing view fills its share, so what it centres is centred in all of it. `<Row wrap={true}>` puts children that don't fit on the next line.

```elysium no-run
<Column spacing={12} align="stretch">
    <Row justify="between">
        <Text bold={true}>"Maple Street house"</Text>
        <Text>"2,160 sq ft"</Text>
    </Row>
    <Row spacing={8}>
        <Text>"Search"</Text>
        <TextField value={query} grow={1} />
    </Row>
    <Grid columns={3} spacing={8}>
        for r in rooms {
            <Card><Text>{r}</Text></Card>
        }
    </Grid>
</Column>
```

`<Grid columns={3}>` puts its children in three equal columns, row after row, each row as tall as its tallest. Any view takes `minWidth`, `maxWidth`, `minHeight` and `maxHeight`, the least and the most room it takes. `padding={12}` is the room inside a view's edges on every side; by side it's written as in CSS: `padding="12 20"` (top and bottom, then left and right), `"12 20 8"` (top, the sides, bottom) or `"12 20 8 4"` (top, right, bottom, left).

A `Stack` puts its children on top of each other at its top left, and is as big as the biggest. A child that gives `top`, `left`, `right` or `bottom` is pinned that far from those edges instead, as big as it needs (both `left` and `right`: it stretches between them), and doesn't make the Stack bigger. That's a card floating over a picture or a game:

```elysium no-run
<Stack>
    <Game height={600} onFrame={(dt) -> draw()} />
    <Row top={16} left={16} padding={10} radius={16} shadow={2} background="#ffffff" align="center" spacing={12}>
        <Text bold={true}>"Maple Street house"</Text>
    </Row>
</Stack>
```

These work the same on the web, in Flutter apps, and in SwiftUI and Compose apps. A misspelt `align` or `justify` is an error: `align="centre"` says it's one of `"start"`, `"center"`, `"end"`, `"stretch"`. A `game.ui` menu doesn't read them yet. See `examples/layout.elyx`.

### Layouts that fit the screen

`screen.width()` and `screen.height()` give the window's size in points (CSS pixels on the web, logical pixels in Flutter, points on iOS, dp on Android). `screen.size()` names it the same way everywhere: `"phone"` under 600 wide, `"tablet"` under 1024, else `"desktop"`. A program with no window (on the command line) gets 0, 0 and `"none"`.

A component that reads them draws again by itself when the window resizes or the phone turns, and keeps its state:

```elysium
component Mail {
    state picked = "Inbox"

    render {
        <Column spacing={12}>
            if screen.size() == "phone" {
                <Column spacing={8}>
                    <Button label="Inbox" onClick={picked = "Inbox"} />
                    <Button label="Sent" onClick={picked = "Sent"} />
                    <Text>"Open: " + picked</Text>
                </Column>
            } else {
                <Row spacing={16}>
                    <Column spacing={8}>
                        <Button label="Inbox" onClick={picked = "Inbox"} />
                        <Button label="Sent" onClick={picked = "Sent"} />
                    </Column>
                    <Text>"Open: " + picked</Text>
                </Row>
            }
        </Column>
    }
}
```

**A bottom sheet.** On a phone a side panel (an inspector, filters, a route's steps) is usually a sheet over the screen. `<Sheet>` is that panel: put it last in a `Stack` and it sits at the bottom, over the views before it, `peek` tall (96 by default) with a handle. A tap on the handle, a drag, or Enter on it opens it to `height` (or 85% of the Stack), and its views scroll inside it. With `open` and `onChange` the app holds whether it's open, so a button can open it; without them it holds that itself. On a wider screen, put the same views in a `Row` beside the rest instead:

```elysium
component Plan {
    state open = false

    render {
        <Stack height={560}>
            <Column padding={16} grow={1} minHeight={560}>
                <Text>"Oak Lane, 1,840 sq ft"</Text>
            </Column>
            <Sheet peek={120} height={360} open={open} onChange={(o) -> { open = o }}>
                <Text weight={600}>"Inspector"</Text>
            </Sheet>
        </Stack>
    }
}
```

Its views scroll inside it at their own size when they don't fit. Its `description` names its handle for screen readers ("Inspector"), `radius={28}` rounds its top corners, `handleColor` colours the handle and `handleSize="40 5"` sizes it, and `spacing={14}` puts its views that far apart (8 at first). See `examples/sheet.elyx`.

The full example is `examples/responsive.elyx`.

### The screen's shape: turning, the safe area, the keyboard and folds

| Function | What it gives |
| --- | --- |
| `screen.orientation()` | `"portrait"` or `"landscape"` (`"none"` without a window) |
| `screen.safeArea()` | `{top, bottom, left, right}`: what the notch, the camera, the home bar and rounded corners cover, in points from each edge |
| `screen.keyboardHeight()` | How tall the on-screen keyboard is while it shows; 0 when it's down |
| `screen.installed()` | Whether it runs as an app: an installed web app (added to the home screen, or installed from the browser), a phone or desktop app; false for a page in a browser tab (and a WebGPU page) |
| `screen.fold()` | `{state, angle, panels, hinges}` for a foldable |

`fold().state` is `"none"` (the device doesn't fold), `"flat"`, `"half"` (bent like a laptop or a tent) or `"closed"`. `angle` is the hinge's angle in degrees, 180 when flat. `panels` is how many panels show: 2 on a foldable opened flat, 3 on a three-fold. `hinges` gives where each fold lies on the screen (`{x, y, w, h}`), so a layout can keep text off it. Like the screen's size, a component that reads any of these draws again when it changes.

What each platform can tell:

| | Safe area | Keyboard | Fold state | Hinge angle |
| --- | --- | --- | --- | --- |
| Android (Compose) | yes | yes | yes (Jetpack WindowManager) | yes (the hinge sensor) |
| iOS (SwiftUI) | yes | yes | iPhone Duo, iOS 27.1 | iPhone Duo, iOS 27.1 |
| Flutter | yes | yes | yes, except closed | nil |
| The web | yes (`env(safe-area-inset-*)`) | yes (the visual viewport) | where the browser has the Device Posture and Viewport Segments APIs, except closed | nil |

Where a device can't say, `angle` is nil, so check it (`f.angle ?? 180.0`). `examples/foldable.elyx` is a notes app that puts the list and the note side by side when opened flat, and the note above the keyboard when half open.

---

### Keeping things between visits: storage

`storage` keeps a few texts an app needs next time: a draft, a choice, what
someone was building. They're still there after the page reloads, the app
restarts or the phone turns off. Values are texts; keep a record as
`json.stringify` of it and read it back with `json.parse`.

```elysium
component KeptNote {
    state kept = storage.get("note") ?? ""
    state draft = ""

    render {
        <Column spacing={8}>
            <Text>{if kept == "" { "Nothing kept yet" } else { "Kept: " + kept }}</Text>
            <TextField value={draft} onChange={(t) -> draft = t} />
            <Button label="Keep" onClick={
                storage.set("note", draft)
                kept = draft
            } />
        </Column>
    }
}
```

| Function | What it does |
| --- | --- |
| `storage.set(key, text)` | Keeps `text` under `key`, replacing what was there |
| `storage.get(key)` | The text kept under `key`, or `nil` |
| `storage.has(key)` | Whether something is kept under `key` |
| `storage.remove(key)` | Forgets `key` |
| `storage.keys()` | Every key, in order |
| `storage.clear()` | Forgets everything the app kept |

Each app has its own, kept where the platform keeps an app's data:

| Platform | Where |
| --- | --- |
| Web and WebGPU pages | The browser's localStorage, keys starting `elysium:` (each site has its own) |
| Flutter | shared_preferences (added to apps that use storage), read before the app starts |
| iOS (SwiftUI) | A file in the app's Application Support folder |
| Android (Compose) | A file in the app's own files folder |
| Native, Node and Dart programs | `storage.json` in the computer's folder for app data, under `Elysium/<program>`: `~/Library/Application Support` on macOS, `%APPDATA%` on Windows, `~/.local/share` on Linux. `elysium run` names it after the source file, so each run sees the last one's; the three targets share it. `ELYSIUM_DATA_DIR` names another folder |

Writes go to the disk at once (a new file put in place, so a crash keeps the
old values). It's for small things, settings and drafts, not a database:
a browser gives a site about 5 MB.

### Giving the user a file, and the clipboard

`share.file(name, bytes)` hands a file to the user, and `clipboard.copy(text)`
and `clipboard.copyPicture(png)` copy (no import). With `game.snapshot` they
download or copy a picture of a game view:

```elysium
component App {
    state said = ""

    render {
        <Column spacing={8}>
            <Game width={300} height={200} onFrame={(dt) -> {
                game.clear("#ecefea")
                game.circle(150.0, 100.0, 40.0, "#1f3a5f")
            }} />
            <Button label="Download picture" onClick={
                game.snapshot((png) -> {
                    let path = share.file("house.png", png)
                    said = path ?? "shared"
                })
            } />
            <Button label="Copy link" onClick={
                said = if clipboard.copy("https://example.com/house/3") { "copied" } else { "couldn't copy" }
            } />
            <Text>{said}</Text>
        </Column>
    }
}
```

| Platform | `share.file` | The clipboard |
| --- | --- | --- |
| Web and WebGPU pages | A download (`nil`) | The browser's, from a click |
| iOS (SwiftUI, Flutter) | The share sheet (`nil`) | The pasteboard |
| Android (Compose, Flutter) | The share sheet (`nil`) | The clipboard |
| Native, Node and Dart programs, Flutter on a computer | The Downloads folder (its path; a taken name gets a number: `house (2).png`) | The system's tool: `pbcopy`, `Set-Clipboard`, `wl-copy` or `xclip` |

`copy` and `copyPicture` give `false` when there's nothing to copy with (no
tool installed, not a PNG); a page and a phone are only asked, so they say
`true`. A browser copies only from a click, and may ask the user first.

### How It Fits the Elysium Philosophy

- **Human‑friendly** – UI code reads like English sentences.
- **Less micromanagement** – no manual event listener attachment, no DOM queries, no state‑sync logic.
- **AI‑friendly** – the declarative tree structure is easy to parse and generate. `bc` annotations provide clear intent.
- **Freedom** – you can mix logic with UI naturally; no framework‑specific boilerplate.
- **Type‑safe** – views expect correct types (e.g., `onClick` must be a function, not a string).

---

### Full Example: Todo App

```elysium
/// Summary: A simple todo list application.
component TodoApp {
    state tasks: [String] = []
    state newTask = ""

    render {
        <Column padding={20}>
            <Text size={24} bold={true}>"My Todos"</Text>

            <Row>
                <TextField value=newTask placeholder="Add a task" />
                <Button label="Add" onClick={
                    if newTask.trim() != "" {
                        tasks = tasks + [newTask]
                        newTask = ""
                    }
                } />
            </Row>

            if tasks.length == 0 {
                <Text color="gray">"No tasks yet!"</Text>
            } else {
                <Column>
                    for task in tasks {
                        <Row>
                            <Text>{task}</Text>
                            <Button label="Delete" onClick={tasks = tasks.filter((t) -> t != task)} />
                        </Row>
                    }
                </Column>
            }
        </Column>
    }
}
```

### Implementation Note: One Language, a Backend per Platform

Which standard module works on which platform, what it uses there and its limits, is in [COMPAT.md](COMPAT.md). `elysium compat app.ely` says which platforms a program runs on.

The UI layer is part of the language, not a framework bolted on: `component`, `state`, views and events have first‑class syntax. **How** a component is shown is decided by the build target. Each target has its own backend, and each backend uses the best UI technology for that platform. Developers only write “what” to show.

| Target | Backend emits | UI technology | Status |
| ------ | ------------- | ------------- | ------ |
| Mobile (iOS, Android) | Dart | **Flutter** widgets (`StatefulWidget` / `setState`) | First UI target |
| Web | JavaScript (an ES module) | The DOM, through a small runtime that patches the page after each change | Done (`--target web`) |
| Games (desktop, web, mobile) | The target's own backend | The `game` module: wgpu + winit natively, a `<canvas>` on the web (or WebGPU with `--target webgpu`), a Flutter `CustomPaint` on phones | Done (2D, and simple 3D) |
| Native widgets (iOS, macOS, Android) | Rust (the native build), drawn by a fixed host | **SwiftUI**, **Jetpack Compose** | Done (`--target swiftui`, `compose`) |

A game (or any program without components) for Windows is cross-built from any computer: `elysium build --target windows game.ely` writes `game.exe` with its `assets` folder beside it. It's linked with MinGW (`brew install mingw-w64` on a Mac, plus `rustup target add x86_64-pc-windows-gnu`), and MinGW's own libraries go inside the program, so the `.exe` needs only what Windows has. Copy the `.exe` and `assets` to a Windows PC to run it. A Linux program is built on Linux, and a UI app is built on the desktop it's for (Flutter's rule).

Non‑UI code (business logic, heavy computation) can go through either path:

- **Transpiled** with the UI (to Dart or JavaScript): simplest, and fine for light logic.
- **Compiled through Rust** to a native library (or a `.wasm` module on the web), called from the UI through generated bindings (`dart:ffi` on Flutter, wasm imports on the web). Use this when speed or memory matters.

#### The web

`elysium build --target web app.ely` writes a page: `index.html`, `app.js` (the program, its components, and the parts of the runtime they use), and a `.wasm` file with a `.js` loader for each core module. `elysium run --target web` builds a development page (with time travel) and serves it on this computer. The page has to be served, because browsers don't load modules or `.wasm` from a file.

**Small pages.** A page carries only what it uses (tree shaking): the parts of the runtime its code names (`game`, `json`, background tasks and so on) and its own functions and classes that something calls. `elysium build` also minifies it (swc): the counter example is 14 KB (5 KB compressed) instead of 76 KB. Development pages (`run`, `dev`) aren't minified.

**Lazy loading.** A component that only ever shows inside an `if` in markup (a settings panel, a dialog, a details view) may never be needed, so `elysium build` puts it in a file of its own, `lazy-<Name>.js`, with the functions and classes only it uses. The page loads that file the first time the component shows (a moment of empty space, then the component), or before that, as soon as the page has nothing else to do, so it's usually there already. Code two such components share stays in the page's main file. A small component isn't split (under about 6 KB, one request is quicker than two), nor one that uses a top-level `let`, and `elysium dev` doesn't split: it's for production pages. On Flutter the same components go in deferred libraries (`lib/lazy_<name>.dart`, `import ... deferred as`): Flutter web makes each one a file of its own (`main.dart.js_1.part.js`), loaded the same way: right after the first frame, or when the component first shows. Nothing to write for it: it's automatic.

**A rebuilt page and the browser's cache.** A web page names each file it loads with a hash of its content: `app.js?v=3f9a1c07e2` in index.html, `lazy-Settings.js?v=...` in app.js, and every file of `assets` (pictures, fonts, models, sounds) the same way. A file that changes gets a new name, so a returning visitor's browser never runs an old app.js, or draws an old picture, after a deploy; a file that didn't change keeps its name and stays cached. Nothing to set up: any static host serves the files as they are. The font files of `assets` that the first draw uses (the theme's `font` or `headingFont`, or a Text's `font`) load with the page itself, preloaded and declared in index.html, so the splash's text is drawn in its own font from the start and doesn't move when the app takes over.

**`elysium dev app.elyx`** builds a development page, serves it, and rebuilds every time you save a `.ely` / `.elyx` file or an asset in the program's folder (it takes a few milliseconds). The open page reloads itself. When a change doesn't build, the terminal and the page show the error, with its place, over the last good build; the next save that builds clears it. For an app on Flutter (`elysium dev --target ios`, `android`, `flutter`, or `macos` / `windows` / `linux` for a desktop app), `elysium dev` runs `flutter run` and, on every save, writes the Dart again and hot-reloads it: the app keeps its state (what's typed, counts, the screen it's on) and gets the new code in about a second. A change that doesn't build is shown in the terminal and isn't sent. A native program without components (a game, a tool: `elysium dev --target native`) is built again and restarted on every save; Cargo only rebuilds what changed, so that's well under a second for a small program. A change that doesn't build leaves the running one alone.

**Source maps.** Development pages (`run`, `dev`) come with `app.js.map`, a source map holding the `.ely` / `.elyx` files, so the browser's developer tools show your own files and lines in stack traces and the debugger. `elysium run --target js` uses one too: a crash under Node lists the Elysium lines it went through (`at half (lib.ely:3)`), and a native program and a Dart one print the same lines. That includes statements written inside markup (`onClick={...}`). A page from `elysium build` is for putting online, and a source map is your source: its maps (`app.js.map`, one for each lazy file) are kept on this computer, in Elysium's cache (the build says where), and the page doesn't mention them. Load one into the browser's tools, or decode a stack trace with it, when you need to read a crash report. `elysium build --source-maps` puts them next to the page instead, for a page whose source is meant to be read (the examples on the Elysium site).

#### Protecting a shipped app

Anything that runs on someone's device can be read by them in the end: a page's JavaScript, an app's Dart or machine code. What a build can do is not give the source away, and make the code that ships slow and dull to copy. So keep secrets (API keys with power, prices you decide, rules people mustn't get around) on a server, and treat what ships as public. Then:

- **Web pages don't ship the source.** `elysium build` minifies (names shortened, comments gone) and keeps the source maps off the page (above).
- **A page can be kept to its own site.** In `elysium.json`: `"ui": { "browser": { "domains": ["shop.example.com", "*.example.com"] } }`. The page checks where it is before anything else and, anywhere else, shows "This app runs on its own site." and stops; `*.example.com` takes `example.com` and its subdomains, and `localhost` always works, for testing. It stops a copied page from simply working on another site; someone who edits the code can take the check out.
- **`elysium build --release`** builds an app to ship: optimized, without debug info and symbols, and with no paths from your computer in it (your home folder becomes `~`). A program on its own (`--target native`), the Rust core of a SwiftUI or Jetpack Compose app, and the app itself: Swift with `-O`; on Android, R8 shrinks and renames the Kotlin and the build is `app-release-unsigned.apk` (sign it with your key, or let Play sign it). Flutter apps build with `--release --obfuscate`, which scrambles the names of classes and functions; the symbols that turn crash reports back into names are kept in Elysium's cache (the build says where), for `flutter symbolize`.


- **No framework.** Each component is a JavaScript class that holds its `state`. Its `render()` returns plain objects describing the views. After a change, the runtime renders again and changes only the parts of the page that differ. A text field keeps its focus and caret while you type.
- **Built-in views** become plain HTML: `Text` → `<p>`, `Button` → `<button>`, `TextField` → `<input>`, `Checkbox` and `Switch` → a `<label>` around a checkbox, `Column`/`Row` → flex `<div>`s, `Screen` → a title and a column. A short stylesheet makes them look like the Flutter versions.
- **Core modules** (`"core"` in `elysium.json`) are built for `wasm32` and loaded before the page shows. Calls go to the same Rust code that phones run through `dart:ffi`, so the numbers match exactly. A core function can also take a function from the app, a callback (`func countWhere(prices: [Float], keep: (Float) -> Bool) -> Int`, called as `pricing.countWhere(prices, (p) -> p < 5.0)`): the core module calls back into the app while it runs, through `dart:ffi` on Flutter and a wasm import on the web. The callback's own parameters and result are data too. It lives as long as the call it's passed to, it can't call the same core module again, and an error it throws reaches the core module as one it can `catch`. Next to each module's `<m>.js` the build writes `<m>.d.ts`, its functions' types for TypeScript and editors: `[Float]` is `number[]`, `String?` is `string | null`, a record is an object type, and a `Result` is `{ $result: "ok"; value } | { $result: "err"; error }`, as it crosses.
- **Time travel** works as on Flutter: each change is recorded with its state before and after, and a bar at the bottom steps back and forward. You can also use it from the browser's console: `elysium.history.back()`.

Why not React? A component already says what it shows from its state, so the page needs only the patching step. React would add 40+ KB and a second idea of state for the same work. The runtime is small enough to read, and the `port_js` work is still how JavaScript libraries are brought into Elysium.

#### Native widgets: SwiftUI and Jetpack Compose

Flutter draws its own widgets. For an app that should use each phone's own (an iOS toggle, a Material 3 text field), build it with SwiftUI or Jetpack Compose instead:

```
elysium run --target swiftui todo_app.elyx    # the iOS Simulator
elysium build --target swiftui-macos todo_app.elyx
elysium run --target compose todo_app.elyx    # a phone or emulator (adb)
```

Or set `"ui": {"mobile": {"target": "native"}}` in `elysium.json`, and `--target ios` / `--target android` build these instead of Flutter.

How it works (decision 33): the app's logic and components are compiled to native code, the same Rust build as any native program. A component becomes a class whose `render` returns its views as plain values. The phone side is a **host**, written once in Swift and once in Kotlin, the same for every app. It asks the core for the tree, draws it with SwiftUI or Compose, and sends back what the user does (`onClick`, typed text, a toggled switch). The core runs the handler and gives the new tree, and SwiftUI and Compose change only what differs, keeping a text field's focus.

- No Swift or Kotlin is generated for an app: the logic exists once, in Rust, and runs the same on every phone.
- Built-in views map to each toolkit's own: `Screen` is a `NavigationStack` with a large title on iOS and a `Scaffold` with a `TopAppBar` on Android. `TextField`, `Button`, `Checkbox`, `Switch`, `Slider`, `Card`, `Row`, `Column`, `Stack`, `ScrollView` and `Image` work the same way. `examples/gallery/gallery.elyx` shows each one.
- **Time travel** works here too, in builds from `elysium run`: a bar at the bottom steps back and forward through the changes ("2/5  TodoRow: Button onClick"). The core records every component's state before and after each event (typing into one field counts as one change), and putting a step back brings back rows that were removed, with their own state. `elysium build` leaves it out.
- The bridge is three C functions with JSON (`ely_ui_start`, `ely_ui_event`, `ely_ui_free`), called from Swift directly and from Kotlin through JNI. `--target screen` builds the core without a host, answering the same calls on standard input; `tests/native_screens.rs` drives apps that way.
- iOS builds need Xcode. `--target swiftui` compiles the app with `swiftc` for the Simulator (no project). For a device or the App Store, `elysium build --target xcode app.elyx` writes `app_xcode/<Name>.xcodeproj`: open it, choose your team under Signing & Capabilities, and run it on an iPhone or iPad (or archive it). The app's core is `Core.xcframework` (built for devices and the Simulator; Rust needs `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`); build again after changing the source and Xcode picks up the new core. Android builds need the Android SDK with an NDK, and Gradle; the project (AGP 9, Compose with Material 3) is written beside the source and can be opened in Android Studio.

#### Games

A game is a program whose `main` calls `game.run`. It doesn't use components. Each frame, the frame function moves things on by `dt` seconds and draws them again:

```elysium
var x = 0.0

func main() {
    game.run("Hello", 480, 320, (dt) -> {
        if game.keyDown("ArrowRight") {
            x = x + 200.0 * dt
        }
        game.clear("#14161f")
        game.circle(x, 160.0, 20.0, "orange")
        game.text("x = " + math.round(x), 10.0, 10.0, 20.0, "white")
    })
}
```

| Function | What it does |
| -------- | ------------ |
| `game.run(title, width, height, frame)` | Opens the window (or page, or screen) and calls `frame(dt)` about 60 times a second. A size of `0, 0` fills it (below) |
| `game.minSize(w, h)` | Before `run`: the least a filling game needs. On a smaller screen it's drawn smaller to fit |
| `game.scale()` | Points (CSS pixels) per game pixel, as the game is shown |
| `game.cursor(name)`, `game.cursor(picture, hotX, hotY)`, `game.cursor([pictures], hotX, hotY, fps?)` | The mouse pointer: a CSS name (`"default"`, `"pointer"`, `"grab"`, `"grabbing"`, `"text"`, `"crosshair"`, `"move"`, `"wait"`, `"not-allowed"`, `"none"`), a picture from `assets/` whose pixel at `hotX`, `hotY` points, or pictures that take turns, `fps` a second (10 if left out). It stays until changed |
| `game.clear(color)` | Fills the screen; a see-through colour (`"#FFFFFF/0"`, `"transparent"`) clears it, so in a `<Game>` view what's under its box (a Card's dots) shows through |
| `game.rect(x, y, w, h, color)`, `game.circle(x, y, r, color)`, `game.line(x1, y1, x2, y2, color, width?)` | Shapes, in game pixels from the top left |
| `game.text(value, x, y, size, color)` | Text, `size` pixels tall: bold monospace, or the font `game.font` chose |
| `game.font(name, weight)` | The font later text draws in: a family (`"Georgia"`), a font file of the assets (`"fonts/Geist.ttf"`), or the theme's `"heading"` or `"body"`, at a weight (400 if left out); `game.font("")` goes back to monospace. `game.ui` views take it too |
| `game.textWidth(value, size)` | How wide `game.text` would draw it, in that font (to centre or wrap a line) |
| `game.snapshot((png) -> ...)` | The picture of this frame, once it's drawn, given to the function as the bytes of a PNG file (from a page's button: the next `<Game>` view to draw). Natively, on WebGPU, on the canvas and on Flutter |
| `game.keyDown(key)`, `game.keyPressed(key)` | A key held down, or pressed since the last frame. Keys use the web's names: `"ArrowLeft"`, `"Space"`, `"KeyA"`, `"Digit1"`, `"Enter"` |
| `game.mouseX()`, `game.mouseY()`, `game.mouseDown()`, `game.mousePressed()` | The mouse; on phones, the finger |
| `game.wheel()` | How far the mouse wheel (or a touchpad) turned this frame, in lines; down is positive. For zooming a camera |
| `game.drops()` | Files dragged from the computer (Finder, Explorer, the desktop) and dropped on the game this frame: each `{name, path, size, x, y}`, where it landed in game pixels. Natively `path` is the file's full path (read it with `fs.readBytes`); a web page isn't told paths, so there it's `""` |
| `game.filesOver()` | How many files are being held over the game right now (0 when none): to show where they'd land before they're let go |
| `game.touches()`, `game.touchX(i)`, `game.touchY(i)` | How many fingers are on the screen, and where finger `i` is (0 is the one that touched first). The mouse follows the first finger, so one-finger games need only the mouse |
| `game.keysDown()`, `game.keysPressed()` | Every key held, and every key pressed since the last frame |
| `game.mouseButton(b)`, `game.mouseButtonPressed(b)` | A mouse button held or just pressed: 0 left, 1 middle, 2 right, 3 back, 4 forward |
| `game.pads()`, `game.padName(i)`, `game.padButton(i, b)`, `game.padAxis(i, a)`, `game.padPressed(i, b)` | Game controllers and joysticks (from 0), their buttons (0 to 1) and axes (-1 to 1) in the standard layout's order. Most games use `input` instead (below) |
| `game.width()`, `game.height()`, `game.time()`, `game.frame()` | The game's size, seconds since it started, and frames drawn so far |
| `game.image(name, x, y, w?, h?)` | Draws the picture `assets/<name>` (a PNG), at its own size unless `w` and `h` are given. Pixels stay crisp when it's scaled up |
| `game.sprite(name, sx, sy, sw, sh, x, y, w?, h?)` | Draws part of a picture: the `sw` by `sh` pixels from (`sx`, `sy`), such as one frame of a sprite sheet, at `x`, `y` (stretched to `w` by `h` if given). See `examples/sprites` |
| `game.video(name, x, y, w?, h?)` | Draws the current picture of the video `assets/<name>` (an MP4); it starts, with its sound, the first time it's drawn, and its last picture stays when it ends |
| `game.videoTime(name)` | Seconds the video has played (0 before it starts) |
| `game.videoDone(name)` | Whether the video has ended |
| `game.sound(name, volume?)` | Plays the sound file `assets/<name>` (a WAV) once; volume 0–1, default 1. Sounds overlap |
| `game.tone(freq, seconds, volume?)` | Plays a beep: a square wave of `freq` Hz (volume 0–1, default 0.3). It doesn't wait for the sound to end |
| `game.ui(name, x, y, w?, h?, props?)` | Draws the component `name` (a menu, a score, a dialog) at `x`, `y`, `w` by `h` if given (0 is its own size), and runs the `onClick` of the button the player clicked or tapped this frame. See below |
| `game.uiLayout(name, w?, h?, props?)` | Where each view of the component goes, as `{view, x, y, w, h}` from the root down, without drawing: for specs, or to know where something is |

Colours are names (`"orange"`) or hex (`"#f5b041"`). A game with a size keeps it and is scaled to fit the window or screen, with bars where the shapes differ.

**The mouse pointer.** Over a menu's button, switch, slider or anything with an `onClick`, the pointer is the pointing hand by itself, and over a `TextField` it's the text cursor; anything that answers a click lightens under the pointer and darkens while it's pressed, whatever its `background`. Elsewhere it's the game's own cursor, `game.cursor(...)`: a name, a picture, or pictures that animate. Pictures work in a window and in a page (WebGPU and the canvas target); Flutter shows names only. See `examples/game/cursors.elyx`, and `examples/puppy/puppy.ely` for a whole showcase: a pixel puppy as the pointer that changes its pictures with what the mouse does (it trots, barks on a click, tilts its head on a right click, rolls over on a middle click, carries a ball, fetches a file you drag and drops it where you let go, wags as you scroll, gets dizzy when shaken, and sleeps when left alone), its pictures drawn in code by `make_puppy.ely`.

**Filling the screen.** `game.run(title, 0, 0, frame)` fills the window, the page or the phone's screen, and keeps filling it as the window is resized or the phone turns: `game.width()` and `game.height()` change, so draw from them. A game pixel is a point (a CSS pixel), and the picture holds the screen's own pixels, so it's sharp on a phone. `game.minSize(480, 320)` says the least the game needs: on a screen narrower or shorter than that, the game is drawn smaller (`game.scale()` under 1) and stays at least that many game pixels. It's never drawn larger than a game pixel a point. The mouse and fingers are in game pixels either way. The same on WebGPU, a web page, a window and Flutter; see `examples/game/fill.ely`.

```elysium
func main() {
    game.minSize(480, 320)
    game.run("Fills the screen", 0, 0, (dt) -> {
        game.clear("#14161f")
        game.rect(game.width() - 20.0, game.height() - 20.0, 20.0, 20.0, "#e53935")
    })
}
```

##### Controls: `input`

`input` (no import needed) reads every kind of device the same way:
keyboards, mice, game controllers (Xbox, PlayStation, Switch Pro, 8BitDo)
and joysticks. Each is an `InputDevice` with `kind` (`"keyboard"`,
`"mouse"`, `"gamepad"`), `number`, `name`, and `down(control)`,
`pressed(control)`, `value(control)` and `connected()`. Name the game's
actions instead of reading keys, and players can remap them:

```elysium
func main() {
    input.bind("jump", ["Space", "pad:A"])
    input.bind("pause", ["Esc", "pad:Start"])
    input.bind("save", ["Ctrl+S", "Cmd+S"])
    input.bind("spin", ["Down, Right, pad:A"])
    input.axis("moveX", ["Left", "A"], ["Right", "D", "pad:LX"])
    var x = 240.0
    game.run("Controls", 480, 320, (dt) -> {
        x = x + 200.0 * input.value("moveX") * dt
        game.clear("#14161f")
        game.circle(x, 160.0, 20.0, if input.pressed("spin") { "#ffbe0b" } else { "#3a86ff" })
    })
}
```

| Function | What it does |
| -------- | ------------ |
| `input.bind(action, controls)` | Gives an action its controls (replacing what it had). `input.rebind` is the same, for a settings menu |
| `input.axis(name, negative, positive)` | An axis from -1 to 1: keys pull it each way, and a stick gives its own value |
| `input.pressed(action)`, `input.down(action)`, `input.value(action)` | Whether it happened this frame, whether it's held, and its amount (an axis, a stick, a trigger; 1 for a key) |
| `input.nextPress()` | The control or combination just pressed (`"Shift+J"`, `"pad:B"`, `"mouse:right"`), or nil: for "press a key" menus. A modifier alone counts when it's let go |
| `input.bindings()`, `input.load(saved)` | Every action's controls as a record (to save), and putting saved ones back |
| `input.devices()`, `input.keyboard()`, `input.mouse()`, `input.pad(n)` | The devices; `pad(n)` is controller `n` from 1, or nil |
| `input.simulate(control, amount)`, `input.tick(seconds)` | Act as if a control were held (for specs and demos), and move on a frame. `"pad2:LY"` simulates a second controller, and so on |
| `input.sequenceGap`, `input.deadzone` | Seconds allowed between a sequence's steps (0.5), and how far a stick must move to count (0.15) |

How controls are written:

- **Keys** by name: `"A"`, `"1"`, `"Space"`, `"Enter"`, `"Esc"`, `"Tab"`, `"Up"`/`"Down"`/`"Left"`/`"Right"`, `"F1"`; the modifiers `"Ctrl"`, `"Shift"`, `"Alt"` and `"Cmd"` (either side); or the web's key codes (`"KeyA"`, `"Numpad5"`, `"Minus"`).
- **Mouse**: `"mouse:left"`, `"mouse:right"`, `"mouse:middle"`, `"mouse:back"`, `"mouse:forward"`, `"mouse:wheelUp"`, `"mouse:wheelDown"`.
- **Controllers**: `"pad:A"` is any controller, `"pad2:A"` the second (`examples/pong.ely` gives each player a controller: `input.axis("left", ["W"], ["S", "pad1:LY"])`). Buttons are `A`, `B`, `X`, `Y`, `LB`, `RB`, `LT`, `RT`, `Back`, `Start`, `LS`, `RS`, `Up`, `Down`, `Left`, `Right`, `Home` (PlayStation names work too: `Cross`, `Circle`, `Square`, `Triangle`, `L1`, `R2`, `Options`…). Sticks are `LX`, `LY`, `RX`, `RY` (down and right positive); `"pad:LX+"` is the left stick pushed right, as a button. A joystick's other controls are `"pad:button12"` and `"pad:axis5"`.
- **Combinations** join with `+`: `"Ctrl+S"`, `"Ctrl+Shift+Z"`, `"pad:LB+A"`. One with modifiers needs exactly those held, and while it's pressed a plain `"S"` binding doesn't count, so Ctrl+S saves without also walking back.
- **Sequences** are steps with commas: `"Down, Right, pad:A"`. Each step comes within `input.sequenceGap` seconds of the last, and another press in between starts it again. Ask `input.pressed` every frame for sequences to be followed.

Where controllers come from: on the desktop and in a WebGPU page, every
controller the system knows (XInput and DirectInput on Windows, evdev on
Linux, IOKit on macOS; the Gamepad API in a browser); on a canvas page,
the Gamepad API. In a Flutter app a controller's buttons come in as keys
(Android sends them that way), so its sticks read 0 there.

Each target draws with its own best tool. A native build draws with **wgpu** (Metal, Vulkan or DirectX) in a **winit** window; only programs that use `game` include them. The web draws on a `<canvas>`. Phones draw through Flutter (Impeller). With no screen (Node, `dart`, specs), input reads as idle and drawing does nothing. So the rules of a game can be tested with `spec` like any other code. To check what a native game draws without a window, set `ELYSIUM_GAME_CAPTURE=shot.bmp` (and `ELYSIUM_GAME_FRAMES=n`): it runs n frames of 1/60 s and saves the last one.

A sound file is a WAV (8, 16, 24 or 32-bit, or float; any rate; stereo is mixed to one channel), the one format every platform reads without extra libraries. Natively it's read by the runtime and mixed with the tones; the web decodes it in the browser; on phones and Flutter desktops the app reads it and the plugin plays the samples. A missing file stops a native game with its path, and is reported in the console elsewhere. Browsers keep sound off until the player first presses a key or touches the page: sounds before that are skipped.

A video is an MP4 with H.264 Baseline pictures and AAC sound, the one kind every platform plays (`ffmpeg -i in.mov -c:v libx264 -profile:v baseline -pix_fmt yuv420p -c:a aac out.mp4`). It is drawn in order with everything else: what is drawn before it is under it, what is drawn after is over it. Natively the runtime decodes it (OpenH264 for the pictures, Symphonia for the sound) and follows the game's clock, so a capture always shows the same picture. The web draws a `<video>` the page doesn't show; a browser plays it without sound until the player first presses a key or touches the page. On phones the app plays it with the platform's player (the `video_player` plugin, added only to apps that use `game.video`).

Colours are the same everywhere too: the names (`red`, `green`, `blue`, `black`, `white`, `grey`, `orange`, `yellow`, `purple`, `pink`, `teal`, `transparent`) are the same shades on every target, and hex is `#rgb`, `#rrggbb` or `#rrggbbaa`.

**The WebGPU build.** `elysium build --target webgpu game.ely` makes a web page that runs the native game runtime itself, compiled to WebAssembly: the same wgpu drawing (through the browser's WebGPU), winit input on a `<canvas>`, and the same mixing of sounds and tones (through Web Audio). `elysium run --target webgpu game.ely` builds it and serves it. The folder holds `index.html`, `game.js` and `game_bg.wasm` (about 530 KB compressed for `examples/starminer` with `--release`), `task.js` and the `assets`. The page fetches the assets before the game starts, except videos: those are played by a `<video>` the page doesn't show (the browser's own decoder), and the GPU copies its picture each time it changes. A background task (`spawn`) is a Web Worker running another copy of the same module; as in the JavaScript build, a task hears its starter's messages between turns, not while it runs. `print` and errors go to the browser console. The build needs `wasm-bindgen`'s tool, the same version as the runtime's (`cargo install wasm-bindgen-cli --version 0.2.129`), and the `wasm32-unknown-unknown` Rust target. WebGPU is in recent Chrome, Edge and Safari; a browser without it shows a note instead of the game. The default web build (`--target web`, a 2D `<canvas>`) stays the one that runs in every browser and is smaller.

`examples/starminer/` is a whole game that uses all of it: an intro video, sound files, and background tasks (`spawn`) that chart the next field while you play and keep a radar pointing at the nearest crystal. Its fields come from a seeded generator and are the same on every target, which its specs check.

A tone sounds the same everywhere: natively it's played through **cpal**, on the web through WebAudio, and on phones and Flutter desktops through a small plugin (`elysium_game/`, Swift and Kotlin) that the build adds to the project when the program uses `game`. Without a sound device, or in a test, the game plays on in silence.

Pictures live in an `assets` folder beside the program. Every build takes them along: next to a native program, into a web build, and into a Flutter app's bundle (listed in its pubspec). `elysium run` reads them where they are. A picture that is still loading on the web or a phone isn't drawn yet; natively it's loaded on first use, and a missing one stops the game with its path. `examples/game/rocket.ely` steers a picture of a rocket.

`examples/game/fingers.ely` draws a circle under each finger.

**3D.** A frame can draw in 3D before its 2D (decision 35). `game.camera(x, y, z, lookX, lookY, lookZ, fov?)` puts the eye at (x, y, z) looking at (lookX, lookY, lookZ), with y up and a field of view in degrees (60). `game.light(x, y, z, ambient?)` is the direction the light comes from, and how much reaches the faces turned away (0 to 1, 0.35). That's the main light, the one whose shadows are sharp; `game.addLight(x, y, z, strength?, color?)` adds another from a direction (strength 0 to 1, 0.5), up to 8. `game.lamp(x, y, z, reach?, color?)` is a light at a point, like a street lamp: it lights what's near it from where it is, fading to nothing at `reach` (5), up to 8 (`examples/game3d/lamp.ely` is a night scene with two). `game.spot(x, y, z, aimX, aimY, aimZ, angle?, reach?, color?)` is a lamp that shines one way, like a desk lamp or a stage light: from (x, y, z) towards (aimX, aimY, aimZ), in a cone `angle` degrees across (45) whose edge softens, as far as `reach` (8). It counts among the 8 lamps (`examples/game3d/spot.ely`). With shadows on (below), the added lights and the lamps cast soft ones. Natively and on WebGPU a lamp's light is worked out at each pixel; on the canvas and Flutter, planes are drawn in small pieces while a lamp is on, so its pool of light shows. `game.light` clears the added lights and the lamps, so a frame that sets its lights calls it first. A light is white unless it's given a colour (`game.light(x, y, z, ambient, "#ffd8a8")`, `game.addLight(1.0, 0.2, 0.6, 0.8, "orange")`), which tints what it reaches, pictures too. A face gets the ambient light (white) and each light in its colour by how squarely it falls, up to full, in red, green and blue apart; `examples/game3d/lights.ely` lights a sphere from three sides, two of them coloured. Then the shapes: `game.cube(x, y, z, size, color, spin?)`, `game.box(x, y, z, w, h, d, color, spin?)`, `game.sphere(x, y, z, r, color)`, `game.plane(x, y, z, w, d, color)` (flat, facing up), and `game.model(name, x, y, z, scale?, spin?, color?)` for a model in the assets: a glTF file (`.glb`, or `.gltf` with its `.bin`), as Blender and most 3D tools export, or a Wavefront OBJ file. A glTF model keeps its parts, their places and their own colours and pictures (inside the file or beside it), unless the call gives a colour, and its animations (below). `spin` turns a shape around its up axis, in radians. In place of a colour, a picture from the assets covers the shape: `game.box(x, y, z, 1.0, 1.0, 1.6, "crate.png")` puts it on each face of a box, once across a plane (a material repeats it, below), around a sphere, and on an OBJ model by the texture coordinates (`vt`) in its file. Flat faces (a cube, a box, a plane) are lit a face at a time. Rounded ones are lit corner by corner, so they look smooth: a sphere, and a model whose file gives its surface's directions (glTF `NORMAL`, OBJ `vn`). The canvas gives each triangle the average of its corners' light, so a sphere shows faint facets there. Everything 2D (scores, `game.ui` menus) goes on top of the 3D, whatever the order of the calls, so draw the 3D first.

**Waiting for models and pictures.** On the web a model or picture of the assets arrives some time after it's first drawn (until then it isn't drawn). `game.preload(["house.glb", "oak.png"])` starts fetching them before they're needed, and `game.loaded("house.glb")` says whether one is ready (asking starts fetching it), so a scene can hold back what would look wrong half-drawn, as a house without its roof. Natively and on Flutter the files are read at once, so they're ready as soon as they exist. See `examples/game3d/loaded.ely`.

**Moving, tilting and building shapes.** `game.translate(x, y, z)`, `game.rotate(rx, ry, rz)` and `game.scaleBy(sx, sy, sz)` change where every shape drawn after them goes (cubes, boxes, spheres, planes, models and meshes): moved, turned about x, then y, then z (in radians, so a turn of `math.pi / 2.0` is a right angle), and stretched each way (`game.scaleBy(2.0)` is twice as big every way). `game.push()` keeps where shapes go now and `game.pop()` goes back to it, so a change stays with the shapes between them, and changes add up inside each other (a wheel turned on a car that's turned). Each frame starts with nothing moved. A tilted box is a roof's slope, and `game.mesh(points, triangles, colour)` draws triangles made in code: `points` are the corners, x, y and z after each other, and each three numbers of `triangles` are the corners of one, counter-clockwise from the side it faces, which is the side the light falls on, as on a box's faces (a gable end, a ramp, terrain). A colour, picture or material paints it, and it casts shadows like any shape. A tilted plane is drawn like any shape too; the ground's own shadows fall only on level planes. On Flutter, which sorts faces instead of keeping each pixel's depth, big faces are cut into pieces so a roof sorts in front of the walls under it. See `examples/game3d/roof.ely`.

```elysium no-run
for side in [-1.0, 1.0] {
    game.push()
    game.translate(side, 2.78, 0.0)
    game.rotate(0.0, 0.0, -side * math.atan(0.7))
    game.box(0.0, 0.0, 0.0, 2.6, 0.12, 3.4, "#b3412e")
    game.pop()
}
game.mesh([-2.0, 2.0, 1.5, 2.0, 2.0, 1.5, 0.0, 3.4, 1.5], [0, 1, 2], "#e8c547")
```


**Materials.** `game.material(name, {...})` makes a material, and its name then goes where a colour goes (`game.plane(0.0, 0.0, 0.0, 6.0, 6.0, "oak")`). Its record takes `"color"` (multiplied with its picture), `"picture"` (from the assets), `"repeat"` (the picture repeats every so many metres, so a 6 m floor of 0.5 m planks shows twelve across, not one giant plank; left out, the picture is stretched once over the shape as before), `"roughness"` (0 is mirror-smooth with a sharp highlight, 1 is matte; 0.5 if left out), `"metalness"` (0 is paint, wood or stone; 1 is metal, whose shine takes its colour), `"opacity"` (below 1 for glass: see-through shapes are drawn after the solid ones, the farthest first, so what's behind them shows, glass behind glass included; see `examples/game3d/glass.ely`), `"transmission"` (0 to 1: glass that bends what's behind it, natively and on WebGPU; the surface shows the solid shapes behind it along the ray bent into it, as glass bends light, tinted by its colour, with its shine on top, so stripes behind a glass ball curve and turn over in it; it sees the solid shapes, not other glass; the canvas and Flutter draw it see-through, unbent; see `examples/game3d/refraction.ely`), and `"normal"`, a normal map from the assets (its red tilts the surface across the picture, its green up it, its blue is straight out, as most tools export them) that gives the surface relief: grout lines, brick edges and wood grain catch the light, with `"relief"` for how deep (1; 0 is flat, up to 4). A normal map repeats with the picture. `"emissive"` gives it light of its own, whatever lights reach it: a number is how strongly its own colour glows (1 shows its full colour all over, as a lit bulb or a screen does), or a colour is the colour it glows. It lights only itself; put a `game.lamp` in it to light the room. A smooth surface shows a highlight from each light and lamp and reflects the sky (the clear colour, darker below the horizon), more at a glancing angle; a metal's reflection stays when it's rough, blurred. The shading is physically based, as in Bevy and Filament (GGX highlights, Smith visibility, Schlick's Fresnel), so the same roughness and metalness look as they do in Blender or a glTF viewer. A plain colour or picture is matte, as before. It's made once (before `game.run`, or in a frame: making it again changes it). Natively and on WebGPU, the lamps' light and every highlight are worked out at each pixel, so a lamp's pool of light on a wall or a highlight on a sphere is smooth; the canvas and Flutter work them out for each triangle, so a sphere's highlight shows its facets there, and they leave normal maps out (the surface stays flat). See `examples/game3d/materials.ely` and `examples/game3d/relief.ely`. Natively and on WebGPU a 3D picture also has smaller copies of itself (mipmaps): up close it's drawn pixel for pixel, crisp, and far off, where its pixels are smaller than the screen's, the copies blend them, so a repeated floor turns an even colour in the distance instead of shimmering noise (`examples/game3d/far.ely`). `game.filtering("smooth")` blends pictures up close too, for photos and painted textures rather than pixel art, and reads them 16 times anisotropically, so a floor seen at a low angle stays sharp along the view instead of going grey (`examples/game3d/smooth_floor.ely`); `"pixel"` is the default. 2D pictures are drawn as they are.

**3D in part of the screen.** `game.viewport(x, y, w, h)` puts the 3D in that rectangle (in game pixels): the view takes the rectangle's shape, so a tall one on a phone held upright isn't stretched, and nothing of the 3D goes outside it, so a panel can sit beside it. It stays until it's changed; `game.viewport()` is the whole game again. Natively and on WebGPU each shape is cut to the viewport set when it was drawn; on the canvas and Flutter, a frame's 3D is cut to the last one. See `examples/game3d/viewport.ely`.

```elysium
func main() {
    game.run("Cubes", 640, 400, (dt) -> {
        game.clear("#9ec9f0")
        game.camera(0.0, 4.0, 7.0, 0.0, 0.5, 0.0)
        game.light(0.4, 1.0, 0.6)
        game.shadows(true)
        game.plane(0.0, 0.0, 0.0, 10.0, 10.0, "#5c9e46")
        game.cube(0.0, 1.0, 0.0, 1.5, "#e53935", game.time())
        game.sphere(1.6, 0.6, 0.0, 0.6, "#fdd835")
        game.model("pyramid.obj", 2.4, 0.0, -2.2, 1.4, 0.3, "#7e57c2")
        game.text("SCORE 0", 12.0, 9.0, 18.0, "white")
    })
}
```

Each runtime puts the shapes through the camera with the same sums. Natively and with `--target webgpu` the GPU draws them with a depth buffer. On the web canvas and on Flutter, the triangles of a frame are drawn far to near. On every target, the faces of a cube, box or sphere that turn away from the eye are left out, and a face with a picture is cut into a 4 by 4 grid, because the canvas and Flutter put pictures on triangles without perspective. `examples/game3d/cubes.ely` is a scene with all of them (its tree is `assets/tree.glb`), tested by its pixels natively and by what it draws on Flutter.

**Animated models.** A glTF model can carry animations: a character on a skeleton (a skin, as Blender exports it), or parts that move. `game.pose(model, animation, seconds)` picks one, by its name or its number, and the moment in it: the model's next draws show it there, round and round, so `game.pose("arm.glb", "Wave", game.time())` plays it. Call it again before another draw of the same model to give that one its own animation or moment, and `game.pose(model, nil)` puts the model back at rest. `game.animations(model)` lists the names. In a web page models load in the background, so the list is empty until it has loaded. Each corner of a skinned model follows its bones by their weights; translation, rotation and scale keys play as the file says (linear, step or cubic spline). Morph targets (blend shapes, how a face smiles or blinks) play too: each target moves the corners by its weight, from the mesh's or node's weights or an animation of them, before the bones move them. `examples/game3d/arm.ely` has two arms on three bones each, one waving and one nodding, with their shadows; `examples/game3d/morph.ely` has a box that grows tall, then leans, by two morph targets.

```elysium
func main() {
    game.run("Arms", 480, 360, (dt) -> {
        game.clear("#9ec9f0")
        game.camera(0.0, 2.6, 7.5, 0.0, 1.4, 0.0)
        game.shadows(true)
        game.plane(0.0, 0.0, -2.0, 16.0, 12.0, "#5c9e46")
        game.pose("arm.glb", "Wave", game.time())
        game.model("arm.glb", -1.3, 0.0, 0.0)
        game.pose("arm.glb", "Nod", game.time())
        game.model("arm.glb", 1.3, 0.0, 0.0, 1.0, 0.0, "#3a86ff")
    })
}
```

**Still shapes are cheap.** Natively and on WebGPU, a box, cube, ball or model (and a plane, while `game.shadows` is off) drawn with the same arguments as in the last frame is kept: its corners are made once and copied each frame after, and the GPU places them for the camera. A house of walls and furniture costs little however the camera moves; what moves is rebuilt each frame (`ELYSIUM_NO_KEEP=1` turns keeping off, to compare).

**Fog.** `game.fog("#c9d3de", 4.0, 22.0)` fades the 3D into a colour with distance from the eye: clear up to 4 m, all fog at 22 m and beyond. Clear the frame with the same colour (`game.clear("#c9d3de")`) so far things melt into the sky. `game.fog("none", 0.0, 0.0)` takes it away. Natively and on WebGPU it's worked out at each pixel; the canvas and Flutter fog each plain-coloured triangle (a plane under fog is cut into a few pieces, so it thickens smoothly), and leave pictures clear. `game.volumetric(0.06)` fills the air with a haze that light shines through, natively and on WebGPU: between the eye and each surface the air takes in the sun's light where the sun reaches it (its shadow map, at 32 points along the way) and the ambient everywhere, so with `game.shadows(true)` the shadows of pillars, trees or a window frame cut shafts of light through it, as Bevy's and Godot's volumetric fog do. The number is how thick (a metre of air takes in that much: 0.02 a light haze, 0.1 thick); `game.fog`'s colour is the haze's colour. Clear with the haze's colour, as the haze is drawn over the shapes (`examples/game3d/volumetric.ely`).

`game.gpu()` says whether the 3D is drawn by the GPU at each pixel: true natively and on WebGPU, false on the canvas and Flutter, which draw it a triangle at a time. A game can turn on the effects that only the GPU affords there (fog over a large world, soft corners, bloom, many lamps) and keep the canvas fast: `if game.gpu() { game.occlusion(1.0, 0.5) }`. See `examples/game3d/fog.ely`.

**Light from all around.** `game.light`'s ambient is the same grey light on every side. `game.skyLight("#9cc4ff", "#e0b070", 0.5)` replaces it with the sky's colour on what faces up and the ground's (the light a sunny floor sends back) on what faces down, mixing on the sides; the last number is how strong it is, as the ambient was. A ball in the shade gets a blue top and a warm underside, and a room's ceiling takes the floor's colour. On every target. `game.skyLight("none", "none", 0.0)` goes back to the even ambient. See `examples/game3d/skylight.ely`.

**Soft corners.** `game.occlusion(1.0, 0.5)` darkens creases: where two walls meet, under a sofa, round the foot of a ball, the light from the sky and the lamps fades (ambient occlusion). The first number is how strongly (0 is off, 1 full), the second how far in metres a surface hides another's light. The sun's light isn't touched (its shadow map already knows where it reaches), so a sunlit floor stays bright while a room in shade gets its depth. Natively and on WebGPU; the canvas and Flutter leave it out. See `examples/game3d/corners.ely`.

**Bounced light.** `game.bounce(1.0, 2.5)` lets lit surfaces light what's near them: a sunlit red wall turns the white floor beside it pink, and a room lit through its window brightens away from the window's patch of sun. The first number is how strongly (0 is off, 1 full), the second how far in metres the light carries. It's gathered from the lit picture itself (screen-space indirect light), so a wall that's off the screen lights nothing, and what's nearer the eye hides what's behind it, so light doesn't come through walls. It draws the 3D twice, so it costs more on a phone. Natively and on WebGPU; the canvas and Flutter leave it out. See `examples/game3d/bounce.ely`.

**Glow and tonemapping.** `game.bloom(0.25)` makes light brighter than white spill a soft glow around it, as a bulb or a neon tube does through a camera's lens: a material with `"emissive"` above 1, a lamp's hot spot, a sharp highlight. The number is how strong (0 turns it off; 0.1 to 0.3 looks natural). `game.tonemap("agx")` fits bright light to the screen as film does, so it fades to white smoothly instead of cutting off: `"agx"` (natural colours), `"aces"` (contrasty, as in films), `"reinhard"` (gentle) or `"none"`. `game.exposure(1.0)` brightens the whole picture by that many stops (negative darkens). With any of them on, light isn't cut at full on the way, so the tonemap has something to fit. They work as in Bevy (MIT or Apache-2.0), whose bloom this is: Jimenez's 13-tap downsampling with Karis's average, so a single bright pixel doesn't flicker. Natively and on WebGPU; the canvas and Flutter leave them out. See `examples/game3d/glow.ely`.

**A picture for the sky.** `game.sky("sky.png")` draws a panorama behind the 3D, wherever the camera looks: a picture twice as wide as it is high that goes all the way round (its middle straight ahead, towards -z), from straight up at its top to straight down at its bottom, as panorama cameras and sky tools export them. `game.sky("none")` takes it away. With no picture, `game.sky("day")` or `game.sky("sunset")` paints a sky all round for where `game.light` points: the sun's disc and glow, the sky's colours fading to a hazy horizon, the ground below, painted again when the light moves (see `examples/game3d/sunset.ely`). Smooth and metal surfaces reflect it (a mirror ball shows the sky above and the ground below), and the rougher the material, the more the reflection blurs. The light from all around comes from it too: a face turned up takes the sky's colour, a face turned down the ground's (in place of `game.skyLight`), as strong as the light's ambient. Natively and on WebGPU; the canvas and Flutter show the clear colour, so clear with the sky's colour at the horizon. See `examples/game3d/sky.ely`.

**Reflection probes.** `game.probe(0.0, 1.0, 0.0)` puts a reflection probe at a point, natively and on WebGPU: each frame it sees the solid shapes all round from there (six views of 128 pixels), and smooth and metal surfaces reflect that in place of the sky, so a chrome ball in a room shows its walls, the floor and what's behind the camera, and a rough one shows them blurred, as Godot's ReflectionProbe and Bevy's light probes do. Put it where the shiny things are, at a ball's middle if you like: it doesn't see the inside of a shape around it. The light from all around stays the even ambient (the probe is for reflections). `game.probe("none")` takes it away. The canvas and Flutter reflect the sky as before (see `examples/game3d/probe.ely`).

**Decals.** `game.decal("scorch.png", x, y, z, size, nx, ny, nz, angle)` lays a picture on whatever surfaces are at x, y, z: marks on the floor, a sign on a wall, a sticker over a ball. It takes the solid triangles facing nx, ny, nz (up if left out) inside a box `size` wide and half as deep, cuts them to the box and draws them again with the picture, just off the surface, so it bends over curves and edges and its see-through parts leave the surface showing; `angle` turns it (degrees). Call it each frame, as the shapes. Natively and on WebGPU; the canvas and Flutter leave it out. See `examples/game3d/decal.ely`.

**Colour grading.** `game.grade({"warmth": 0.5, "saturation": 0.7, "contrast": 1.15})` sets the picture's mood as it goes on the screen, after the tonemap: `"warmth"` (-1 cool to 1 warm) and `"tint"` (-1 green to 1 magenta) shift the white balance and keep the brightness, `"saturation"` (0 is black and white), `"contrast"` (in stops around middle grey, so it doesn't clip) and `"gamma"` (1 leaves each as it is). `game.grade(nil)` turns it off. As Bevy's colour grading (MIT or Apache-2.0). Natively and on WebGPU; the canvas and Flutter leave it out. See `examples/game3d/grade.ely`.

**Smooth edges.** `game.antialias(true)` softens the stair steps along the edges of 3D shapes (FXAA, Timothy Lottes's: where the light changes sharply, it blends along the edge it finds, not across it). The 2D on top stays sharp. It costs one pass over the screen. Natively and on WebGPU; the canvas and Flutter smooth their edges already. See `examples/game3d/smooth.ely`.

**Shadows.** `game.shadows(true)` turns them on (they stay on until `game.shadows(false)`): cubes, boxes, spheres and models cast shadows along the light. In a shadow a surface keeps its own colour, or its picture, lit by the ambient light and the other lights, so where two shadows overlap they're no darker, as in sunlight. Natively and on WebGPU, the main light's shadows fall on every surface, from a shadow map as in Bevy and Godot: the shapes that cast are drawn from the light into a picture of their depth, and each pixel of the scene checks it at nine points around, so a shadow's edge is soft. A ball over a box shades the box's top, a roof shades the walls under it, a tree's leaves its trunk. The map is fitted to everything that casts, and near the eye two sharper maps (cascades, as in Bevy and Godot: one over the first 6 m along the view, one over the first 20 m) take over, so in a large world (a street of houses, a forest) the shadows by the player stay crisp with nothing to set (`examples/game3d/cascades.ely`). `game.shadowArea(x, y, z, radius)` instead spends the one map on a ball around where the play is, and nothing outside it is shaded by the sun (a radius of 0 fits everything again). See `examples/game3d/room.ely`. On the canvas and on Flutter the main light's shadows fall on planes (the ground, a floor, a table top made with `game.plane`): at the end of each frame each triangle that faces the light is pushed along it onto each plane, cut to the plane's edges, and drawn just after the piece of the plane it lies on. See `examples/game3d/shadows.ely`. The added lights and the lamps cast soft shadows: the plane is cut into pieces (8 a side, or a lamp's 16), each corner is checked for whether a shape stands between it and each light (for a lamp, only up to the lamp), and that light is left out there, fading across a piece. A shadow from them takes away only their light, so the ground under the main light stays lit. `examples/game3d/lamp.ely` shows them. Natively and on WebGPU the first four lamps (and spots) also cast shadows on every surface, all round: each draws the shapes into six shadow maps, a cube around it out to its reach, as Bevy's point lights do, so a ball's shadow falls on the wall behind it (`examples/game3d/lamp_shadows.ely`). The first two added lights (`game.addLight`) cast shadows on every surface too, each from its own shadow map, as the sun's (`examples/game3d/light_shadows.ely`).

**Menus and scores in a game.** A game writes its menus, scores and dialogs as components, in `.elyx` like any screen, and shows one with `game.ui("Menu", x, y)` in its frame function. The game draws it, over what it drew before and under what it draws after, with its own shapes and font; a click or a tap on a button runs its `onClick` (one press, one click: the innermost view under the pointer answers it, and a second `game.ui` in the same frame doesn't see it). A component keeps its `state` from frame to frame, as on a screen; `props` is a record of its parameters (`{"bounces": bounces}`). A program that calls `game.ui` is a game: its components are drawn by it, not made into screens.

The views are laid out by the same rules on every target. Natively and in the WebGPU build **Taffy** (the flexbox engine of Servo and Dioxus) does it; the JavaScript and Dart runtimes follow the same rules in a few lines, and `game.uiLayout` gives the same numbers on all of them (`examples/game_ui.elyx` checks it).

- `Column` (and `Card`, `ListView`) stacks its children from the top and stretches them to its width; `Row` lines them up from the left and centres them up and down. `spacing` is the gap between them.
- `padding`, `width` and `height` (the outer size, padding included), `background`, `color`, `radius`, `border`, `shadow` and `cursor` work on every view. A `Card` has 12 of padding and a dark background unless it says otherwise.
- `Text` is `size` tall (16 unless given) and 0.6 of that wide per letter, the game font. Given a `width`, it wraps at spaces to fit inside it (a word longer than a line is cut), with lines `size` and a quarter apart. A `Button` is its label at 16 with 16 on each side and 10 above and below; it lightens under the pointer and is grey when `enabled` is false. An `Image` is its picture's size unless given one.
- A `Spacer` with a `size` takes that much along its parent; without one it takes an equal share of the room that's left.
- Nothing shrinks, and sizes aren't rounded.
- Controls, 160 by 20, 44 by 24 and 160 by 32 unless given a size: a `Slider` (`value` between `min` and `max`, 0 and 1 unless given) calls `onChange(v)` while the player drags it; a `Switch` (`on` true or false) calls `onChange(!on)` when pressed; a `TextField` (`value`, `placeholder`) takes the typing once pressed, calls `onChange(text)` as it changes and `onSubmit(text)` on Enter, and lets go of it at a press anywhere else. Each shows the `value` it's given, so keep it in a `var` (or `state`) and set it in `onChange`. A paste (Ctrl+V, Cmd+V, or a phone keyboard's) goes into the field as one line, its line breaks and tabs made spaces. On a phone a tap on the field brings up the keyboard and a press elsewhere puts it away; in a browser, a hidden text box takes the typing while the field has it, so phone keyboards and input methods (accents, Chinese, Japanese) reach it too. See `examples/game/name_entry.elyx`.

```elysium no-run
<Slider value={volume} min={0} max={1} onChange={(v) -> volume = v} />
<Switch on={music} onChange={(on) -> music = on} />
<TextField value={name} placeholder="Your name" onChange={(t) -> name = t} />
```

`examples/game_controls.elyx` lays a settings panel out with them. `examples/game/menu.elyx` is a ball with a score bar and a menu that pauses it and speeds it up.

#### Rules every backend follows

1. **Same meaning everywhere.** A component, its `state`, `if … then`, `only`, `…` and `bc` behave the same on every target. If a target can't support a construct, the compiler says so with an error. It never quietly does something different.
2. **Built‑in views map one to one.** `Text`, `Button`, `TextField`, `Image`, `Column`, `Row`, `ScrollView` and `ListView` each have a fixed counterpart per target. For example, `Column` → Flutter `Column`, a flex‑column `<div>` on the web, and a Taffy column node in the game renderer. `ListView` maps to the platform's lazy list, which lays out and draws only the rows on screen: `ListView.builder` on Flutter, `LazyVStack` on SwiftUI, `LazyColumn` on Jetpack Compose, and rows with `content-visibility: auto` on the web (the browser skips their layout and paint until they come near the screen). A list right inside a `Screen` scrolls with the screen and stays lazy; one inside a `ScrollView`, or a column with no height, has nothing to be lazy against, so on the phones it lays out every row there (the web stays lazy anywhere). A component still describes every row on each change: that's quick (5,000 rows are fine), and what's slow, laying out and drawing them, happens only for the few that show.
3. **Platform code behind one API.** Bluetooth, files, camera and similar are declared once and implemented per target (see `expect` / `actual` in the design plan). Shared code never checks “which platform am I on” by hand.
4. **Errors point to Elysium source.** Generated Dart and JavaScript carry source maps or line comments, and native code notes each function's line as it runs, so a crash or a stack trace points back to the `.ely` / `.elyx` line on every target.
5. **Memory and concurrency are adapted per target.** Reference counting and ownership checks apply in full on native targets (compiled through Rust). On Dart and JavaScript the garbage collector manages memory, and ownership is checked at compile time only. `async` / `await` maps to Dart and JavaScript futures and promises. Channels and `parallel` map to isolates (Dart) and Web Workers (web).
6. **Number code runs on plain numbers natively.** A function whose parameters and result are declared `Int`, `Float` or `Bool`, and that only does arithmetic, comparisons, local variables, `if`, `while` and calls to such functions, is compiled to Rust on `i64`, `f64` and `bool` (a typed fast path), about 20 times faster than on values (`fib(32)`: 0.05 s against 0.98 s). It keeps the checks: a whole number that overflows, or a division by zero, stops the program with the same message. Any other function runs on values, as before. `examples/typed_math.ely` gives the same answers on every target.

#### Choosing targets

Targets are set in `elysium.json`:

```json
{
  "ui": {
    "mobile":  { "backend": "flutter" },
    "browser": { "target": "js" },
    "game":    { "targets": ["macos", "wasm32", "ios", "android"] }
  }
}
```

`browser.target` already exists in the manifest. `mobile` and `game` are new.

---

### Summary for AI

Elysium’s UI coding is **declarative, reactive, and component‑based**. Use `state` for mutable data, `if … then` for conditionals, `only` for guards, `…` for list spreading, and `bc` for documentation. All views are functions that return a view tree. No manual DOM or state management required. The syntax is designed to be self‑explanatory and easy to generate or parse by an AI.
