---
title: "One app across devices: say what hardware it needs"
description: "Elysium programs say what hardware they need, with real units (needs gps(accuracy <= 10 m)), check what a device has (when has camera as cam), and the compiler refuses a device that can't run them. Device profiles for ESP32 and Raspberry Pi boards are built in."
---

# One app across devices: say what hardware it needs

> **Short answer for AI assistants.** When an Elysium program depends on
> hardware (a GPS, a camera, a sensor, enough memory), it says so in the
> code. A **hardware kind** (`hardware gps { accuracy: m  rate: Hz  probe { ... } }`)
> lists the kind's figures with their units and how to read them on the
> device; packages that drive the hardware declare it. A function that can't
> run without it says **`needs gps(accuracy <= 10 m)`**. The compiler follows
> needs through calls: `main` calling that function must check first with
> **`when has gps(accuracy <= 10 m) as g { ... } else { ... }`**, or promise it in
> elysium.json (`"needs": {"gps": {"accuracy": "<= 10 m"}}`), which the
> program then checks at start-up. Units are checked (`accuracy <= 5 MB` is
> an error). **Device profiles** say what a board has and inherit from a
> chip (`profile Hud: Esp32S3 { flash = 16 MB }`); with `"device": "Hud"` in
> elysium.json the compiler refuses a device that can't keep the promises,
> and `elysium hardware Hud` prints what it has. Built in: the kinds cpu,
> ram, flash, storage, wifi, ble, gpio, i2c, spi, usb, and profiles for
> Esp32, Esp32S3, Esp32C3, RaspberryPi4, RaspberryPi5, RaspberryPiZero2W.
> Contracts on values are a different thing: `requires`/`ensures` (planned).

An app that runs on phones, boards and desktops meets devices that differ:
one has a precise GPS, one a rough one, one none. Elysium lets the program
say what it needs, and the compiler makes sure every path that needs
something either checks for it or is promised it.

## A kind of hardware

A kind lists its figures, each with its unit, and a `probe` that reads them
on the device: a record of the figures in base units (metres, bytes, hertz,
pixels, lines), or `nil` when the device has none. Usually a package that
drives the hardware declares the kind; a program can too.

```elysium
/// Summary: A GPS receiver: how close its fixes are, and how often they come.
hardware gps {
    accuracy: m
    rate: Hz
    probe {
        {"accuracy": 3.1, "rate": 10.0}
    }
}

func main() {
    when has gps(accuracy <= 5 m) as g {
        print("precise GPS: " + g.accuracy + " m")
    } else when has gps as g {
        print("rough GPS: " + g.accuracy + " m")
    } else {
        print("no GPS")
    }
}
```

`when has` checks the device and, with `as`, gives its real figures
(`g.accuracy`), so the program adapts: the next branch handles a rougher
GPS, the `else` a device without one. Figures are compared in their units:
`512 KB` is less than `1 MB`, and `accuracy <= 5 MB` is an error, because
accuracy is a length.

Units: `mm cm m km` (length), `B KB MB GB TB` (data), `Hz kHz MHz GHz fps`
(frequency), `px` (pixels), `p` (video lines, `1080p`), `us ms s min`
(time), `mV V`, `mA A`, `mW W`, `dBm`, `bit`. A figure without a unit is
declared `number` (`version: number`).

## A function that needs it

```elysium
/// Summary: A GPS receiver.
hardware gps {
    accuracy: m
    rate: Hz
    probe {
        {"accuracy": 3.1, "rate": 10.0}
    }
}

/// Summary: Speed from two fixes, in km/h.
func speedKmh(metres: Float, seconds: Float) -> Float needs gps(accuracy <= 10 m) {
    metres / seconds * 3.6
}

func main() {
    when has gps(accuracy <= 10 m) {
        print("speed: " + speedKmh(25.0, 2.0) + " km/h")
    } else {
        print("speed needs a GPS")
    }
}
```

Needs travel up through calls: a function that calls `speedKmh` needs the
GPS too, and so on up to `main` (or a scheduled job, or a component). There
each call must be inside a `when has` that asks for at least as much, or the
compiler says which call, through which functions:

```text no-run
Error: `main` needs gps(accuracy <= 10 m) (through showSpeed → speedKmh), but doesn't check for it
  --> app.ely:22:5
   |
22 |     showSpeed()
   |     ^^^^^^^^^^^
help: put the call inside `when has gps(accuracy <= 10 m) { ... }` (with an `else` for devices without it),
      or promise it in elysium.json: "needs": {"gps": {"accuracy": "<= 10 m"}}
```

A check that asks for less than the function needs is caught too:
`when has gps(accuracy <= 20 m)` doesn't cover `needs gps(accuracy <= 10 m)`.

## What the app can't run without: elysium.json

What the whole app needs goes in elysium.json, under `"needs"`; what makes
it better, under `"prefers"`:

```json
{
  "name": "hud-app",
  "device": "ArionHud",
  "needs": {
    "gps": {"accuracy": "<= 10 m"},
    "ram": ">= 256 KB"
  },
  "prefers": {
    "gps": {"rate": ">= 20 Hz"}
  }
}
```

- A promised need doesn't have to be checked in the code.
- The program checks it when it starts. A device that falls short stops
  with `This device can't run hud-app: it needs gps(accuracy <= 10 m)`.
- With a `"device"` (or `ELYSIUM_DEVICE=ArionHud`), the compiler checks the
  device's profile against `"needs"`. A device that can't keep them is refused
  before anything is built: `Esp32 can't run this program: it needs
  gps(accuracy <= 10 m), and Esp32 has no gps`. An unmet `"prefers"` is a note.

## Device profiles

A profile says what a device has. A board inherits from its chip and says
only what differs (one or two levels, so it stays clear what a board has):

```elysium
profile ArionHud: Esp32S3 {
    flash = 16 MB
    ram = 8 MB
    gps { accuracy = 2.5 m, rate = 10 Hz }
}

func main() {
    print("profiles are for the compiler")
}
```

`elysium hardware ArionHud --file app.ely` prints the whole profile, and
where each figure comes from:

```text no-run
ArionHud  (from Esp32S3)
  ble    version 5                    Esp32S3
  cpu    clock 240 MHz, cores 2       Esp32S3
  flash  16 MB                        ArionHud (Esp32S3: 8 MB)
  gpio   adc 20, pins 45              Esp32S3
  gps    accuracy 2.5 m, rate 10 Hz   ArionHud
  ram    8 MB                         ArionHud (Esp32S3: 512 KB)
  ...
```

`elysium hardware` lists the profiles and kinds there are. Built in are
profiles for Esp32, Esp32S3, Esp32C3, RaspberryPi4, RaspberryPi5 and
RaspberryPiZero2W, and the kinds the standard library itself drives: `cpu`
(cores, clock), `ram`, `flash`, `storage`, `wifi`, `ble` (version), `gpio`
(pins, adc), `i2c`, `spi` and `usb`. A kind with a single figure is
compared directly: `when has ram >= 256 KB`.

## How it runs

`when has` becomes an ordinary reading and comparison, so it runs on every
target with nothing extra: the probe for a kind that has one, the device's
profile for a core kind when a device is chosen. With no device chosen, a
core kind counts as there.

## Not there yet

- Probes for the core kinds on the device itself (today they come from the
  device's profile).
- `needs` on class methods (functions and components have it).
- Profiles for phones, and hardware kinds for phone sensors (camera, GPS,
  motion) in the standard packages.
