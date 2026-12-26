# Where each part of Elysium runs

<!-- Written by `elysium compat --markdown`; a test keeps it current. -->

One source runs on every platform, and the standard modules work on each as far as the platform allows. ✅ works, 🟡 works with a limit (below), — isn't there. `elysium compat app.ely` says which platforms a program runs on, and which call stops it on the others; `elysium compat <package folder>` does the same for a package. The modules written in Elysium itself (`input`, `ease`, `image`, `py`, `big`, `compress`, `memcache`, `sql`, `hash`, `postgres`, `form`) are compiled with the program, so they run wherever it does.

| Module | Web page | WebGPU page | Node | Desktop | Raspberry Pi | iOS app | Android app | Flutter | ESP32 |
| --- | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: |
| `ui` | ✅ | — | — | 🟡 | 🟡 | ✅ | ✅ | ✅ | — |
| `console` | 🟡 | 🟡 | ✅ | ✅ | ✅ | 🟡 | 🟡 | 🟡 | 🟡 |
| `string` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | 🟡 |
| `regex` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `math` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| `json` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| `set` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `dict` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| `bits` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| `exception` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `datetime` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 |
| `auth` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `fs` | — | — | ✅ | ✅ | ✅ | 🟡 | 🟡 | 🟡 | — |
| `storage` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `share` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `clipboard` | ✅ | ✅ | 🟡 | 🟡 | 🟡 | ✅ | ✅ | 🟡 | — |
| `env` | 🟡 | 🟡 | ✅ | ✅ | ✅ | 🟡 | 🟡 | 🟡 | 🟡 |
| `process` | — | — | ✅ | ✅ | ✅ | — | — | 🟡 | — |
| `http` | 🟡 | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | ✅ |
| `transport` | 🟡 | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | — |
| `server` | — | — | ✅ | ✅ | ✅ | — | — | 🟡 | — |
| `worker` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `parent` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `screen` | ✅ | 🟡 | — | 🟡 | 🟡 | ✅ | ✅ | 🟡 | — |
| `game` | ✅ | ✅ | — | ✅ | ✅ | — | — | ✅ | — |
| `gpio` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `i2c` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `spi` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `mqtt` | — | — | ✅ | ✅ | ✅ | — | — | 🟡 | ✅ |
| `nav` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| `timer` | ✅ | ✅ | ✅ | ✅ | ✅ | — | — | ✅ | — |
| `tcp` | — | — | ✅ | ✅ | ✅ | — | — | 🟡 | — |
| `sqlite` | — | — | ✅ | ✅ | ✅ | — | — | 🟡 | — |
| `wifi` | 🟡 | 🟡 | 🟡 | 🟡 | 🟡 | 🟡 | 🟡 | 🟡 | ✅ |
| `js` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — |

The platforms are built with:

- **Web page**: --target web
- **WebGPU page**: --target webgpu
- **Node**: --target js
- **Desktop**: native: macOS, Linux, Windows
- **Raspberry Pi**: native, on the Pi
- **iOS app**: --target swiftui
- **Android app**: --target compose
- **Flutter**: --target flutter
- **ESP32**: --target arduino

## What each module uses, and its limits

**`ui`**: Apps made of components (.elyx).
- ✅ Web page: the DOM
- — WebGPU page: a game draws its menus with game.ui
- — Node: no screen
- 🟡 Desktop: through Flutter: --target macos, windows or linux
- 🟡 Raspberry Pi: through Flutter: --target linux
- ✅ iOS app: SwiftUI
- ✅ Android app: Jetpack Compose
- ✅ Flutter: Flutter widgets
- — ESP32: no screen

**`console`**: Printing, and reading what's typed.
- 🟡 Web page: prints to the browser console; nothing to read
- 🟡 WebGPU page: prints to the browser console; nothing to read
- 🟡 iOS app: prints to the device log; nothing to read
- 🟡 Android app: prints to logcat; nothing to read
- 🟡 Flutter: prints to the debug log; reads only on a computer
- 🟡 ESP32: has print, write, log, info, debug, warn, error

**`string`**: Working with text.
- 🟡 Flutter: string.match isn't there yet
- 🟡 ESP32: has length, isEmpty, startsWith, endsWith, contains, includes, toUpper, toLower, trim, trimStart, trimEnd, charAt, charCodeAt, indexOf, lastIndexOf, slice, substring, replace, replaceAll, split, padStart, padEnd, repeat, concat, toString, toInt, toFloat

**`regex`**: Regular expressions.
- — ESP32: not on a board yet

**`math`**: Numbers.
- 🟡 ESP32: has sqrt, pow, abs, floor, ceil, round, min, max, sin, cos, tan, asin, acos, atan, atan2, hypot, log, log2, log10, exp, random, square, pi, PI, e, E

**`json`**: JSON text to records and back.
- 🟡 ESP32: has parse, stringify, get, buildObject, buildArray, free

**`set`**: Sets.
- — ESP32: not on a board yet

**`exception`**: Errors as values.
- — ESP32: not on a board yet

**`datetime`**: Dates, times and schedules' next runs.
- 🟡 ESP32: has now, nowMs

**`auth`**: Hashing, tokens and passwords.
- — ESP32: not on a board yet

**`fs`**: Files.
- — Web page: a page has no files: use storage
- — WebGPU page: a page has no files: use storage
- 🟡 iOS app: the app's own folders only
- 🟡 Android app: the app's own folders only
- 🟡 Flutter: the app's own folders on phones; none on the web
- — ESP32: not on a board yet

**`storage`**: Texts an app keeps between visits.
- ✅ Web page: localStorage
- ✅ WebGPU page: localStorage
- ✅ Node: a file in the app-data folder
- ✅ Desktop: a file in the app-data folder
- ✅ Raspberry Pi: a file in the app-data folder
- ✅ iOS app: a file in Application Support
- ✅ Android app: a file in the app's files folder
- ✅ Flutter: shared_preferences
- — ESP32: not on a board yet

**`share`**: Giving the user a file.
- ✅ Web page: a download
- ✅ WebGPU page: a download
- ✅ Node: the Downloads folder
- ✅ Desktop: the Downloads folder
- ✅ Raspberry Pi: the Downloads folder
- ✅ iOS app: the share sheet
- ✅ Android app: the share sheet
- ✅ Flutter: the share sheet on phones, the Downloads folder on computers
- — ESP32: not on a board yet

**`clipboard`**: Copying text and pictures.
- ✅ Web page: the browser's clipboard, from a click
- ✅ WebGPU page: the browser's clipboard, from a click
- 🟡 Node: the system's tool: pbcopy, wl-copy or xclip, Set-Clipboard
- 🟡 Desktop: the system's tool: pbcopy, wl-copy or xclip, Set-Clipboard
- 🟡 Raspberry Pi: wl-copy or xclip, when installed
- ✅ iOS app: the pasteboard
- ✅ Android app: the clipboard
- 🟡 Flutter: text everywhere; pictures on iOS, Android and macOS
- — ESP32: not on a board yet

**`env`**: Environment variables and arguments.
- 🟡 Web page: a page has none: get gives nil
- 🟡 WebGPU page: a page has none: get gives nil
- 🟡 iOS app: the app's own environment only
- 🟡 Android app: the app's own environment only
- 🟡 Flutter: none on the web
- 🟡 ESP32: has get, has, set, args

**`process`**: Running other programs.
- — Web page: a page can't: ask a server to
- — WebGPU page: a page can't: ask a server to
- — iOS app: apps can't run programs
- — Android app: apps can't run programs
- 🟡 Flutter: on a computer only; no time limit on Windows
- — ESP32: not on a board yet

**`http`**: Web requests.
- 🟡 Web page: in an async func (fetch)
- 🟡 WebGPU page: in an async func (fetch)
- 🟡 Flutter: in an async func on phones and the web

**`transport`**: Web requests (older names).
- 🟡 Web page: in an async func (fetch)
- 🟡 WebGPU page: in an async func (fetch)
- 🟡 Flutter: in an async func on phones and the web
- — ESP32: not on a board yet

**`server`**: Web services.
- — Web page: a page can't serve
- — WebGPU page: a page can't serve
- — iOS app: apps don't serve
- — Android app: apps don't serve
- 🟡 Flutter: on a computer only
- — ESP32: not on a board yet

**`worker`**: Background tasks.
- ✅ Web page: Web Workers
- ✅ WebGPU page: Web Workers
- ✅ Node: worker threads
- ✅ Flutter: isolates
- — ESP32: not on a board yet

**`parent`**: A background task talking to its starter.
- ✅ Web page: Web Workers
- ✅ WebGPU page: Web Workers
- ✅ Node: worker threads
- ✅ Flutter: isolates
- — ESP32: not on a board yet

**`screen`**: The screen's size and shape: turning, safe area, keyboard, folds.
- ✅ Web page: Device Posture and Viewport Segments for folds; no hinge angle
- 🟡 WebGPU page: not in game windows yet
- — Node: no screen
- 🟡 Desktop: a window's size; no folds
- 🟡 Raspberry Pi: a window's size; no folds
- ✅ iOS app: the hinge on iPhone Duo with iOS 27.1
- ✅ Android app: Jetpack WindowManager and the hinge sensor
- 🟡 Flutter: folds without the hinge angle or closed
- — ESP32: not on a board yet

**`game`**: 2D and 3D games.
- ✅ Web page: a canvas, WebGL2 for 3D
- ✅ WebGPU page: WebGPU
- — Node: needs a window: run it natively or in a page
- ✅ Desktop: wgpu and winit
- ✅ Raspberry Pi: wgpu and winit
- — iOS app: games on phones: --target flutter
- — Android app: games on phones: --target flutter
- ✅ Flutter: Flutter's canvas
- — ESP32: not on a board yet

**`gpio`**: A board's pins.
- — Web page: no pins
- — WebGPU page: no pins
- 🟡 Node: simulated, with ELYSIUM_GPIO=sim
- 🟡 Desktop: simulated, with ELYSIUM_GPIO=sim
- ✅ Raspberry Pi: Linux's GPIO device
- — iOS app: no pins
- — Android app: no pins
- 🟡 Flutter: simulated on a computer

**`i2c`**: I2C sensors and screens.
- — Web page: no bus
- — WebGPU page: no bus
- 🟡 Node: simulated, with ELYSIUM_GPIO=sim
- 🟡 Desktop: simulated, with ELYSIUM_GPIO=sim
- ✅ Raspberry Pi: Linux's I2C device
- — iOS app: no bus
- — Android app: no bus
- 🟡 Flutter: simulated on a computer

**`spi`**: SPI devices.
- — Web page: no bus
- — WebGPU page: no bus
- 🟡 Node: simulated, with ELYSIUM_GPIO=sim
- 🟡 Desktop: simulated, with ELYSIUM_GPIO=sim
- ✅ Raspberry Pi: Linux's SPI device
- — iOS app: no bus
- — Android app: no bus
- 🟡 Flutter: simulated on a computer

**`mqtt`**: MQTT messages.
- — Web page: a page can't open the connection
- — WebGPU page: a page can't open the connection
- — iOS app: not on phones yet
- — Android app: not on phones yet
- 🟡 Flutter: on a computer only

**`nav`**: Screens with an address (nav.go, nav.back, Link).
- — ESP32: not on a board yet

**`timer`**: Timers (after, every).
- — iOS app: not in native iOS UI yet
- — Android app: not in native Android UI yet
- — ESP32: not on a board yet

**`tcp`**: TCP connections.
- — Web page: a page can't open the connection
- — WebGPU page: a page can't open the connection
- — iOS app: not on phones yet
- — Android app: not on phones yet
- 🟡 Flutter: on a computer only
- — ESP32: not on a board yet

**`sqlite`**: SQLite databases (the sql module).
- — Web page: a page has no database files
- — WebGPU page: a page has no database files
- — iOS app: not in native iOS UI yet
- — Android app: not in native Android UI yet
- 🟡 Flutter: the system's SQLite: computers and iOS, not Android
- — ESP32: not on a board yet

**`wifi`**: Joining a Wi-Fi network.
- 🟡 Web page: already online: connect does nothing
- 🟡 WebGPU page: already online: connect does nothing
- 🟡 Node: already online: connect does nothing
- 🟡 Desktop: already online: connect does nothing
- 🟡 Raspberry Pi: already online: connect does nothing
- 🟡 iOS app: already online: connect does nothing
- 🟡 Android app: already online: connect does nothing
- 🟡 Flutter: already online: connect does nothing

**`js`**: JavaScript's own functions, for ported code.
- — ESP32: not on a board yet

## Packages

A package runs where everything it uses does: its calls and the packages it imports. These are the packages in this repository:

| Package | Web page | WebGPU page | Node | Desktop | Raspberry Pi | iOS app | Android app | Flutter | ESP32 |
| --- | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: | :-: |
| `@elysium/ads1115` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/aht20` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/auth` | 🟡 | 🟡 | ✅ | ✅ | ✅ | 🟡 | 🟡 | 🟡 | — |
| `@elysium/bh1750` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/ble` | 🟡 | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | — |
| `@elysium/bme280` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/crsf` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| `@elysium/ina219` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/langchain` | 🟡 | 🟡 | ✅ | ✅ | ✅ | 🟡 | 🟡 | 🟡 | — |
| `@elysium/langgraph` | 🟡 | 🟡 | ✅ | ✅ | ✅ | 🟡 | 🟡 | 🟡 | ✅ |
| `@elysium/mcp3008` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/mpu6050` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/sht31` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/ssd1306` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/vl53l0x` | — | — | 🟡 | 🟡 | ✅ | — | — | 🟡 | ✅ |
| `@elysium/zigbee` | 🟡 | 🟡 | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | — |

What stops them:

- `@elysium/ads1115` on Web page: i2c (no bus)
- `@elysium/ads1115` on WebGPU page: i2c (no bus)
- `@elysium/ads1115` on iOS app: i2c (no bus)
- `@elysium/ads1115` on Android app: i2c (no bus)
- `@elysium/aht20` on Web page: i2c (no bus)
- `@elysium/aht20` on WebGPU page: i2c (no bus)
- `@elysium/aht20` on iOS app: i2c (no bus)
- `@elysium/aht20` on Android app: i2c (no bus)
- `@elysium/auth` on ESP32: string.base64urlDecode (not on a board yet); string.base64urlEncode (not on a board yet); string.hmac (not on a board yet); string.pbkdf2 (not on a board yet); string.uuid (not on a board yet)
- `@elysium/bh1750` on Web page: i2c (no bus)
- `@elysium/bh1750` on WebGPU page: i2c (no bus)
- `@elysium/bh1750` on iOS app: i2c (no bus)
- `@elysium/bh1750` on Android app: i2c (no bus)
- `@elysium/ble` on ESP32: transport (not on a board yet)
- `@elysium/bme280` on Web page: i2c (no bus)
- `@elysium/bme280` on WebGPU page: i2c (no bus)
- `@elysium/bme280` on iOS app: i2c (no bus)
- `@elysium/bme280` on Android app: i2c (no bus)
- `@elysium/ina219` on Web page: i2c (no bus)
- `@elysium/ina219` on WebGPU page: i2c (no bus)
- `@elysium/ina219` on iOS app: i2c (no bus)
- `@elysium/ina219` on Android app: i2c (no bus)
- `@elysium/langchain` on ESP32: json.buildMessage (not on a board yet); math.cosineSimilarity (not on a board yet)
- `@elysium/mcp3008` on Web page: spi (no bus)
- `@elysium/mcp3008` on WebGPU page: spi (no bus)
- `@elysium/mcp3008` on iOS app: spi (no bus)
- `@elysium/mcp3008` on Android app: spi (no bus)
- `@elysium/mpu6050` on Web page: i2c (no bus)
- `@elysium/mpu6050` on WebGPU page: i2c (no bus)
- `@elysium/mpu6050` on iOS app: i2c (no bus)
- `@elysium/mpu6050` on Android app: i2c (no bus)
- `@elysium/sht31` on Web page: i2c (no bus)
- `@elysium/sht31` on WebGPU page: i2c (no bus)
- `@elysium/sht31` on iOS app: i2c (no bus)
- `@elysium/sht31` on Android app: i2c (no bus)
- `@elysium/ssd1306` on Web page: i2c (no bus)
- `@elysium/ssd1306` on WebGPU page: i2c (no bus)
- `@elysium/ssd1306` on iOS app: i2c (no bus)
- `@elysium/ssd1306` on Android app: i2c (no bus)
- `@elysium/vl53l0x` on Web page: i2c (no bus)
- `@elysium/vl53l0x` on WebGPU page: i2c (no bus)
- `@elysium/vl53l0x` on iOS app: i2c (no bus)
- `@elysium/vl53l0x` on Android app: i2c (no bus)
- `@elysium/zigbee` on ESP32: transport (not on a board yet)
