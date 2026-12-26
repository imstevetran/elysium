//! The standard library's signatures (decision 22: a typed standard library).
//!
//! Every built-in module function has a real type: numbers are `Int` or
//! `Float`, flags are `Bool`, lists are arrays, and a missing value is `nil`.
//! The checker uses these to type `fs.readFile(path)` and friends; every
//! backend implements exactly these.
//!
//! Signatures are written in a small notation:
//! - `Int`, `Float`, `Bool`, `String`, `Nil`, `Any` (anything; not checked)
//! - `Num`: an `Int` or a `Float`. As a result, it's the type of the first
//!   `Num` argument (`math.abs(-3)` is an `Int`, `math.abs(-3.5)` a `Float`).
//! - `T?` may be nil, `[T]` a list, `Set` / `Dict` / `exception` handles
//! - a trailing `=` marks an optional parameter, a leading `...` the rest.

use super::type_checker::Type;

pub struct StdSig {
    pub params: Vec<StdParam>,
    pub ret: StdType,
}

#[derive(Clone)]
pub struct StdParam {
    pub ty: StdType,
    pub optional: bool,
    pub rest: bool,
}

#[derive(Clone, PartialEq)]
pub enum StdType {
    Num,
    Plain(Type),
}

/// Modules whose every function is listed here: any other name is a mistake.
pub const COMPLETE_MODULES: &[&str] = &[
    "console", "fs", "string", "regex", "datetime", "math", "json", "set", "dict", "env", "exception",
    "worker", "game", "js", "parent", "process", "http", "transport", "server", "gpio", "i2c", "spi",
    "mqtt", "wifi", "bits", "auth", "screen", "storage", "tcp", "sqlite", "timer", "nav",
    "share", "clipboard",
];

const TABLE: &[(&str, &str, &str)] = &[
    // console
    ("console", "print", "(...Any) -> Nil"),
    ("console", "write", "(...Any) -> Nil"),
    ("console", "log", "(...Any) -> Nil"),
    ("console", "info", "(...Any) -> Nil"),
    ("console", "debug", "(...Any) -> Nil"),
    ("console", "warn", "(...Any) -> Nil"),
    ("console", "error", "(...Any) -> Nil"),
    // what's typed or piped in: a line (nil at the end), or all of it
    ("console", "readLine", "() -> String?"),
    ("console", "readAll", "() -> String"),
    // fs
    ("fs", "readFile", "(String) -> String?"),
    ("fs", "writeFile", "(String, Any) -> Bool"),
    ("fs", "readBytes", "(String) -> [Int]?"),
    ("fs", "writeBytes", "(String, [Int]) -> Bool"),
    ("fs", "appendFile", "(String, Any) -> Bool"),
    ("fs", "exists", "(String) -> Bool"),
    ("fs", "removeFile", "(String) -> Bool"),
    ("fs", "remove", "(String) -> Bool"),
    ("fs", "createDir", "(String) -> Bool"),
    ("fs", "removeDir", "(String) -> Bool"),
    ("fs", "rename", "(String, String) -> Bool"),
    ("fs", "copyFile", "(String, String) -> Bool"),
    ("fs", "listDir", "(String) -> [String]"),
    // string
    ("string", "length", "(String) -> Int"),
    ("string", "isEmpty", "(String) -> Bool"),
    ("string", "startsWith", "(String, String) -> Bool"),
    ("string", "endsWith", "(String, String) -> Bool"),
    ("string", "contains", "(String, String) -> Bool"),
    ("string", "includes", "(String, String) -> Bool"),
    ("string", "toUpper", "(String) -> String"),
    ("string", "toLower", "(String) -> String"),
    ("string", "trim", "(String) -> String"),
    ("string", "trimStart", "(String) -> String"),
    ("string", "trimEnd", "(String) -> String"),
    ("string", "charAt", "(String, Int) -> String"),
    ("string", "charCodeAt", "(String, Int) -> Int"),
    ("string", "indexOf", "(String, String) -> Int"),
    ("string", "lastIndexOf", "(String, String) -> Int"),
    ("string", "slice", "(String, Int, Int=) -> String"),
    ("string", "substring", "(String, Int, Int=) -> String"),
    ("string", "replace", "(String, String, String) -> String"),
    ("string", "replaceAll", "(String, String, String) -> String"),
    ("string", "split", "(String, String) -> [String]"),
    ("string", "padStart", "(String, Int, String=) -> String"),
    ("string", "padEnd", "(String, Int, String=) -> String"),
    ("string", "repeat", "(String, Int) -> String"),
    ("string", "concat", "(String, ...String) -> String"),
    ("string", "search", "(String, String) -> Int"),
    ("string", "match", "(String, String) -> String?"),
    ("string", "toString", "(Any) -> String"),
    ("string", "toInt", "(String) -> Int?"),
    ("string", "toFloat", "(String) -> Float?"),
    ("string", "sha256", "(String) -> String"),
    ("string", "md5", "(String) -> String"),
    ("string", "hmac", "(String, String, String=) -> String"),
    ("string", "base64Encode", "(String) -> String"),
    ("string", "base64Decode", "(String) -> String?"),
    ("string", "base64urlEncode", "(String) -> String"),
    ("string", "base64urlDecode", "(String) -> String?"),
    ("string", "hexEncode", "(String) -> String"),
    ("string", "hexDecode", "(String) -> String?"),
    ("string", "uuid", "() -> String"),
    ("string", "toBytes", "(String) -> [Int]"),
    ("string", "fromBytes", "([Int]) -> String?"),
    ("string", "pbkdf2", "(String, String, Int=) -> String"),
    // regex: the pattern comes first
    ("regex", "test", "(String, String) -> Bool"),
    ("regex", "match", "(String, String) -> String?"),
    ("regex", "matchAll", "(String, String) -> [String]"),
    ("regex", "search", "(String, String) -> Int"),
    ("regex", "replace", "(String, String, String) -> String"),
    ("regex", "split", "(String, String) -> [String]"),
    // datetime: whole seconds since 1970 (Unix time), read in local time
    ("datetime", "now", "() -> Int"),
    ("datetime", "nowMs", "() -> Int"),
    ("datetime", "parse", "(String) -> Int?"),
    ("datetime", "fromTimestamp", "(Int) -> String"),
    ("datetime", "toString", "(Int) -> String"),
    ("datetime", "format", "(Int, String=) -> String"),
    ("datetime", "year", "(Int) -> Int"),
    ("datetime", "month", "(Int) -> Int"),
    ("datetime", "day", "(Int) -> Int"),
    ("datetime", "hour", "(Int) -> Int"),
    ("datetime", "minute", "(Int) -> Int"),
    ("datetime", "second", "(Int) -> Int"),
    ("datetime", "weekday", "(Int) -> Int"),
    ("datetime", "nextRun", "(String, Int) -> Int?"),
    ("share", "file", "(String, [Int]) -> String?"),
    ("clipboard", "copy", "(String) -> Bool"),
    ("clipboard", "copyPicture", "([Int]) -> Bool"),
    ("storage", "get", "(String) -> String?"),
    ("storage", "set", "(String, String) -> Nil"),
    ("storage", "remove", "(String) -> Nil"),
    ("storage", "has", "(String) -> Bool"),
    ("storage", "keys", "() -> [String]"),
    ("storage", "clear", "() -> Nil"),
    ("datetime", "addDays", "(Int, Int) -> Int"),
    ("datetime", "addHours", "(Int, Int) -> Int"),
    ("datetime", "addMinutes", "(Int, Int) -> Int"),
    ("datetime", "addSeconds", "(Int, Int) -> Int"),
    ("datetime", "diffSeconds", "(Int, Int) -> Int"),
    // math
    ("math", "sqrt", "(Num) -> Float"),
    ("math", "pow", "(Num, Num) -> Float"),
    ("math", "abs", "(Num) -> Num"),
    ("math", "floor", "(Num) -> Int"),
    ("math", "ceil", "(Num) -> Int"),
    ("math", "round", "(Num) -> Int"),
    ("math", "min", "(Num, Num) -> Num"),
    ("math", "max", "(Num, Num) -> Num"),
    ("math", "sin", "(Num) -> Float"),
    ("math", "cos", "(Num) -> Float"),
    ("math", "tan", "(Num) -> Float"),
    ("math", "asin", "(Num) -> Float"),
    ("math", "acos", "(Num) -> Float"),
    ("math", "atan", "(Num) -> Float"),
    ("math", "atan2", "(Num, Num) -> Float"),
    ("math", "hypot", "(Num, Num) -> Float"),
    ("math", "log", "(Num) -> Float"),
    ("math", "log2", "(Num) -> Float"),
    ("math", "log10", "(Num) -> Float"),
    ("math", "exp", "(Num) -> Float"),
    ("math", "random", "() -> Float"),
    ("math", "square", "(Num) -> Num"),
    ("math", "double", "(Num) -> Num"),
    ("math", "sum", "(Any) -> Float"),
    ("math", "mean", "(Any) -> Float"),
    ("math", "dot", "(Any, Any) -> Float"),
    ("math", "cosineSimilarity", "(Any, Any) -> Float"),
    ("math", "euclidean", "(Any, Any) -> Float"),
    // json: parsed values are records, lists and plain values
    // js: JavaScript's meaning, for code ported from JavaScript
    ("js", "typeof", "(Any) -> String"),
    ("js", "truthy", "(Any) -> Bool"),
    ("js", "str", "(Any) -> String"),
    ("js", "number", "(Any) -> Float"),
    ("js", "add", "(Any, Any) -> Any"),
    ("js", "div", "(Any, Any) -> Float"),
    ("js", "mod", "(Any, Any) -> Float"),
    ("js", "parseFloat", "(Any) -> Float"),
    ("js", "isFinite", "(Any) -> Bool"),
    ("js", "isNaN", "(Any) -> Bool"),
    ("js", "round", "(Any) -> Float"),
    ("js", "exec", "(Any, Any, Any) -> Any"),
    ("js", "regexState", "() -> Any"),
    ("js", "invoke", "(Any, Any) -> Any"),
    ("js", "execFrom", "(Any, Any, Any, Any) -> Any"),
    ("js", "replace", "(Any, Any, Any, Any) -> String"),
    ("js", "toFixed", "(Any, Any) -> String"),
    ("js", "parseInt", "(Any, Any) -> Float"),
    ("js", "numberIsFinite", "(Any) -> Bool"),
    ("js", "numberIsNaN", "(Any) -> Bool"),
    ("js", "numberIsInteger", "(Any) -> Bool"),
    ("js", "trunc", "(Any) -> Float"),
    ("js", "sign", "(Any) -> Float"),
    ("js", "typeTag", "(Any) -> String"),
    ("js", "builtInstanceOf", "(Any, String) -> Bool"),
    ("js", "ownFunction", "(Any, String) -> Bool"),
    ("js", "toString", "(Any) -> Any"),
    ("js", "assign", "(Any, [Any]) -> Any"),
    ("js", "reduce", "(Any, Any, [Any], Bool) -> Any"),
    ("js", "join", "(Any, Any) -> String"),
    ("js", "split", "(Any, Any) -> Any"),
    ("js", "map", "(Any, Any) -> Any"),
    ("js", "charCodeAt", "(Any, Any) -> Float"),
    ("js", "nullValue", "() -> Any"),
    ("js", "sub", "(Any, Any) -> Float"),
    ("screen", "flat", "(Any) -> Any"),
    ("screen", "each", "(Any, Any) -> Any"),
    ("screen", "width", "() -> Float"),
    ("screen", "height", "() -> Float"),
    ("screen", "size", "() -> String"),
    ("screen", "orientation", "() -> String"),
    ("screen", "safeArea", "() -> {top: Float, bottom: Float, left: Float, right: Float}"),
    ("screen", "keyboardHeight", "() -> Float"),
    ("screen", "installed", "() -> Bool"),
    ("screen", "fold", "() -> {state: String, angle: Float?, panels: Int, hinges: [{x: Float, y: Float, w: Float, h: Float}]}"),
    ("js", "mul", "(Any, Any) -> Float"),
    ("js", "compare", "(Any, Any, Any) -> Bool"),
    ("js", "get", "(Any, Any) -> Any"),
    ("js", "set", "(Any, Any, Any) -> Any"),
    ("js", "setLength", "(Any, Any) -> Any"),
    ("js", "isArray", "(Any) -> Bool"),
    ("js", "array", "(Any) -> Any"),
    ("js", "keys", "(Any) -> Any"),
    ("js", "filter", "(Any, Any) -> Any"),
    ("js", "every", "(Any, Any) -> Bool"),
    ("js", "some", "(Any, Any) -> Bool"),
    ("js", "forEach", "(Any, Any) -> Any"),
    ("js", "sort", "(Any, Any) -> Any"),
    ("js", "push", "(Any, Any) -> Float"),
    ("js", "indexOf", "(Any, Any, Any) -> Float"),
    ("js", "lastIndexOf", "(Any, Any, Any) -> Float"),
    ("js", "extname", "(Any) -> String"),
    ("js", "substr", "(Any, Any, Any) -> String"),
    ("js", "slice", "(Any, Any, Any) -> Any"),
    ("js", "instanceOf", "(Any, Any) -> Bool"),
    ("js", "bit", "(Any, Any, Any) -> Float"),
    ("js", "nullish", "(Any) -> Bool"),
    ("js", "substring", "(Any, Any, Any) -> String"),
    ("js", "method", "(Any, Any, Any) -> Any"),
    ("js", "regex", "(Any, Any) -> Any"),
    ("js", "iterate", "(Any) -> [Any]"),
    ("js", "collection", "(String, Any) -> Any"),
    ("js", "arrayFrom", "(Any, Any) -> [Any]"),
    ("js", "typedArray", "(Any) -> [Any]"),
    ("js", "fromCharCode", "([Any]) -> String"),
    ("js", "hasKey", "(Any, Any) -> Bool"),
    ("js", "merge", "(Any) -> Any"),
    ("js", "search", "(Any, Any, Any) -> Float"),
    ("json", "parse", "(String) -> Any"),
    ("json", "stringify", "(Any) -> String"),
    ("json", "get", "(Any, Any) -> Any"),
    ("json", "buildObject", "(...Any) -> Any"),
    ("json", "buildArray", "(...Any) -> [Any]"),
    ("json", "buildMessage", "(String, String) -> Any"),
    ("json", "free", "(Any) -> Nil"),
    // set: a set of strings
    ("set", "create", "() -> Set"),
    ("set", "add", "(Set, String) -> Nil"),
    ("set", "has", "(Set, String) -> Bool"),
    ("set", "delete", "(Set, String) -> Bool"),
    ("set", "values", "(Set) -> [String]"),
    ("set", "length", "(Set) -> Int"),
    ("set", "clear", "(Set) -> Nil"),
    ("set", "free", "(Set) -> Nil"),
    ("set", "union", "(Set, Set) -> Set"),
    ("set", "intersection", "(Set, Set) -> Set"),
    ("set", "difference", "(Set, Set) -> Set"),
    ("set", "subset", "(Set, Set) -> Bool"),
    // dict: string keys
    ("dict", "create", "() -> Dict"),
    ("dict", "set", "(Dict, String, Any) -> Nil"),
    ("dict", "get", "(Dict, String) -> Any"),
    ("dict", "has", "(Dict, String) -> Bool"),
    ("dict", "delete", "(Dict, String) -> Bool"),
    ("dict", "keys", "(Dict) -> [String]"),
    ("dict", "values", "(Dict) -> [Any]"),
    ("dict", "length", "(Dict) -> Int"),
    ("dict", "clear", "(Dict) -> Nil"),
    ("dict", "free", "(Dict) -> Nil"),
    // env
    // process: run another program and get what it printed
    ("process", "run", "(String, [String], String?=, Num=) -> {code: Int, out: String, err: String}"),
    ("env", "get", "(String) -> String?"),
    ("env", "has", "(String) -> Bool"),
    ("env", "set", "(String, String) -> Nil"),
    // the program's arguments (`elysium run app.ely -- a b`, or a built program's)
    ("env", "args", "() -> [String]"),
    // the arguments as a record: {"_": [plain ones], "name": "value" or true/false}
    ("env", "flags", "([String]=) -> Any"),
    // exception
    ("exception", "create", "(String) -> exception"),
    ("exception", "message", "(exception) -> String"),
    ("exception", "stackTrace", "(exception) -> String"),
    ("exception", "print", "(exception) -> Nil"),
    // worker: the portable worker API
    ("worker", "create", "(String) -> String"),
    ("worker", "isRunning", "(String) -> Bool"),
    ("worker", "post", "(String, Any) -> Bool"),
    ("worker", "receive", "(String) -> Any"),
    ("worker", "send", "(String, Any) -> Any"),
    ("worker", "wait", "(String) -> Any"),
    ("worker", "activeCount", "() -> Int"),
    ("worker", "terminate", "(String) -> Nil"),
    ("worker", "terminateAll", "() -> Nil"),
    // game (decision 26): an immediate-mode 2D game. `run` calls the frame
    // function with the seconds since the last frame; it draws each time.
    // parent: in a background task, messages to and from its starter
    ("parent", "send", "(Any) -> Nil"),
    ("parent", "tryReceive", "() -> Any"),
    ("game", "run", "(String, Int, Int, Any) -> Nil"),
    ("game", "clear", "(String) -> Nil"),
    ("game", "rect", "(Num, Num, Num, Num, String) -> Nil"),
    ("game", "inspect", "(Any) -> Nil"),
    ("game", "circle", "(Num, Num, Num, String) -> Nil"),
    ("game", "line", "(Num, Num, Num, Num, String, Num=) -> Nil"),
    ("game", "text", "(Any, Num, Num, Num, String) -> Nil"),
    ("game", "tone", "(Num, Num, Num=) -> Nil"),
    ("game", "sound", "(String, Num=) -> Nil"),
    ("game", "image", "(String, Num, Num, Num=, Num=) -> Nil"),
    // A part of a picture (a frame of a sprite sheet): name, sx, sy, sw, sh, x, y, w=, h=.
    ("game", "sprite", "(String, Num, Num, Num, Num, Num, Num, Num=, Num=) -> Nil"),
    // Videos (decision 30): an MP4 from the assets, H.264 Baseline + AAC.
    ("game", "video", "(String, Num, Num, Num=, Num=) -> Nil"),
    ("game", "videoTime", "(String) -> Float"),
    ("game", "videoDone", "(String) -> Bool"),
    ("game", "keyDown", "(String) -> Bool"),
    ("game", "keyPressed", "(String) -> Bool"),
    ("game", "mouseX", "() -> Float"),
    ("game", "mouseY", "() -> Float"),
    ("game", "mouseDown", "() -> Bool"),
    ("game", "mousePressed", "() -> Bool"),
    ("game", "wheel", "() -> Float"),
    ("game", "drops", "() -> [{name: String, path: String, size: Int, x: Float, y: Float}]"),
    ("game", "filesOver", "() -> Int"),
    ("game", "frame", "() -> Int"),
    ("game", "keysDown", "() -> [String]"),
    ("game", "keysPressed", "() -> [String]"),
    ("game", "mouseButton", "(Int) -> Bool"),
    ("game", "mouseButtonPressed", "(Int) -> Bool"),
    ("game", "pads", "() -> Int"),
    ("game", "padName", "(Int) -> String"),
    ("game", "padButton", "(Int, Int) -> Float"),
    ("game", "padAxis", "(Int, Int) -> Float"),
    ("game", "padPressed", "(Int, Int) -> Bool"),
    ("game", "touches", "() -> Int"),
    ("game", "touchX", "(Int) -> Float"),
    ("game", "touchY", "(Int) -> Float"),
    ("game", "cursor", "(Any, Num=, Num=, Num=) -> Nil"),
    ("game", "viewport", "(Num=, Num=, Num=, Num=) -> Nil"),
    ("game", "minSize", "(Num, Num) -> Nil"),
    ("game", "font", "(String, Num=) -> Nil"),
    ("game", "textWidth", "(Any, Num) -> Float"),
    ("game", "snapshot", "(Any) -> Nil"),
    ("game", "scale", "() -> Float"),
    ("game", "width", "() -> Float"),
    ("game", "gpu", "() -> Bool"),
    ("game", "height", "() -> Float"),
    ("game", "time", "() -> Float"),
    ("game", "ui", "(String, Num=, Num=, Num=, Num=, Any=) -> Nil"),
    // 3D: a camera and a light, then shapes; 2D drawing goes on top
    ("game", "camera", "(Num, Num, Num, Num, Num, Num, Num=) -> Nil"),
    ("game", "light", "(Num, Num, Num, Num=, String=) -> Nil"),
    ("game", "addLight", "(Num, Num, Num, Num=, String=) -> Nil"),
    ("game", "lamp", "(Num, Num, Num, Num=, String=) -> Nil"),
    ("game", "spot", "(Num, Num, Num, Num, Num, Num, Num=, Num=, String=) -> Nil"),
    ("game", "shadows", "(Bool) -> Nil"),
    ("game", "shadowArea", "(Float, Float, Float, Float) -> Nil"),
    ("game", "bloom", "(Float) -> Nil"),
    ("game", "antialias", "(Bool) -> Nil"),
    ("game", "grade", "(Any) -> Nil"),
    ("game", "filtering", "(String) -> Nil"),
    ("game", "volumetric", "(Num) -> Nil"),
    ("game", "probe", "(Any, Num=, Num=) -> Nil"),
    ("game", "decal", "(String, Num, Num, Num, Num, Num=, Num=, Num=, Num=) -> Nil"),
    ("game", "sky", "(String) -> Nil"),
    ("game", "fog", "(String, Float, Float) -> Nil"),
    ("game", "occlusion", "(Float, Float) -> Nil"),
    ("game", "bounce", "(Float, Float) -> Nil"),
    ("game", "skyLight", "(String, String, Float) -> Nil"),
    ("game", "tonemap", "(String) -> Nil"),
    ("game", "exposure", "(Float) -> Nil"),
    ("game", "pose", "(String, Any, Num=) -> Nil"),
    ("game", "animations", "(String) -> [String]"),
    ("game", "cube", "(Num, Num, Num, Num, String, Num=) -> Nil"),
    ("game", "box", "(Num, Num, Num, Num, Num, Num, String, Num=) -> Nil"),
    ("game", "sphere", "(Num, Num, Num, Num, String) -> Nil"),
    ("game", "plane", "(Num, Num, Num, Num, Num, String) -> Nil"),
    ("game", "material", "(String, Any) -> Nil"),
    ("game", "model", "(String, Num, Num, Num, Num=, Num=, String=) -> Nil"),
    // Where the 3D shapes drawn next go: moved, turned (radians about x, then
    // y, then z) and sized; game.push keeps where they go now, game.pop
    // goes back to it.
    // Whether a model or picture of the assets has loaded (asking starts
    // loading it); preload starts loading several (the web fetches them).
    ("game", "loaded", "(String) -> Bool"),
    ("game", "preload", "([String]) -> Nil"),
    ("game", "push", "() -> Nil"),
    ("game", "pop", "() -> Nil"),
    ("game", "translate", "(Num, Num, Num) -> Nil"),
    ("game", "rotate", "(Num, Num, Num) -> Nil"),
    ("game", "scaleBy", "(Num, Num=, Num=) -> Nil"),
    // A shape of triangles: points (x, y, z after each other), triangles
    // (three point numbers each, counter-clockwise from the side it faces).
    ("game", "mesh", "([Num], [Int], String) -> Nil"),
    ("game", "uiLayout", "(String, Num=, Num=, Any=) -> [{view: String, x: Float, y: Float, w: Float, h: Float}]"),
    // server: answer HTTP requests (the handler gets {method, path, query, headers, body})
    // with a third function, requests that ask for a WebSocket become sockets
    // kept open: it gets {kind: "open"|"message"|"close", id, path, text}
    // the port, or {"port", "cert", "key"} for HTTPS
    ("server", "listen", "(Any, Any, Any=) -> Nil"),
    // a board's pins: a Raspberry Pi natively, an Arduino or ESP32 with --target arduino
    ("gpio", "output", "(Int) -> Nil"),
    ("gpio", "input", "(Int, String=) -> Nil"),
    ("gpio", "write", "(Int, Bool) -> Nil"),
    ("gpio", "read", "(Int) -> Bool"),
    ("gpio", "analogRead", "(Int) -> Int"),
    ("gpio", "pwm", "(Int, Float) -> Nil"),
    ("mqtt", "publish", "(String, String, String, Bool=, Int=) -> Bool"),
    ("mqtt", "receive", "(String, String, Int=) -> String?"),
    // tcp: a connection to another program ("host:port"), its bytes as [Int]
    ("tcp", "connect", "(String, Int=) -> Int?"),
    ("tcp", "send", "(Int, [Int]) -> Bool"),
    ("tcp", "receive", "(Int, Int=) -> [Int]?"),
    ("tcp", "close", "(Int) -> Nil"),
    // sqlite: a SQLite database (the sql module's own; use `sql.open`)
    // timer: run a function later (after) or again and again (every), on every target
    ("timer", "after", "(Int, Any) -> Int"),
    ("timer", "every", "(Int, Any) -> Int"),
    ("timer", "cancel", "(Int) -> Nil"),
    // Which screen an app shows, as a path, with a history to go back through.
    ("nav", "path", "() -> String"),
    ("nav", "go", "(String) -> Nil"),
    ("nav", "replace", "(String) -> Nil"),
    ("nav", "section", "() -> String?"),
    ("nav", "scrollTo", "(String) -> Nil"),
    ("nav", "jumpTo", "(String) -> Nil"),
    ("nav", "back", "() -> Bool"),
    ("nav", "canGoBack", "() -> Bool"),
    ("nav", "match", "(String) -> Any"),
    ("sqlite", "open", "(String) -> Int?"),
    ("sqlite", "exec", "(Int, String) -> Bool"),
    ("sqlite", "run", "(Int, String, [Any]) -> Any"),
    ("sqlite", "query", "(Int, String, [Any]) -> [Any]?"),
    ("sqlite", "error", "(Int) -> String"),
    ("sqlite", "close", "(Int) -> Nil"),
    ("bits", "and", "(Int, Int) -> Int"),
    ("bits", "or", "(Int, Int) -> Int"),
    ("bits", "xor", "(Int, Int) -> Int"),
    ("bits", "not", "(Int) -> Int"),
    ("bits", "shiftLeft", "(Int, Int) -> Int"),
    ("bits", "shiftRight", "(Int, Int) -> Int"),
    ("bits", "signed", "(Int, Int) -> Int"),
    ("spi", "transfer", "(Int, [Int], Int=, Int=) -> [Int]"),
    ("i2c", "write", "(Int, Any) -> Nil"),
    ("i2c", "read", "(Int, Int) -> [Int]"),
    ("i2c", "readRegister", "(Int, Int, Int) -> [Int]"),
    ("wifi", "connect", "(String, String=) -> Bool"),
    ("wifi", "connected", "() -> Bool"),
    ("server", "send", "(Int, Any) -> Bool"),
    ("server", "broadcast", "(Any) -> Int"),
    ("server", "close", "(Int) -> Bool"),
    ("server", "text", "(Any, Int=) -> Any"),
    ("server", "html", "(String, Int=) -> Any"),
    ("server", "json", "(Any, Int=) -> Any"),
    ("server", "response", "(Int, Any, Any=) -> Any"),
    ("server", "file", "(String) -> Any"),
    ("server", "route", "(String, String) -> Any"),
    // http / transport: a failed request gives nil
    ("http", "request", "(String, String, Any=, Any=) -> String?"),
    ("http", "get", "(String, Any=) -> String?"),
    ("http", "post", "(String, Any, Any=) -> String?"),
    ("transport", "get", "(String, Any=) -> String?"),
    ("transport", "post", "(String, Any, Any=) -> String?"),
    ("transport", "put", "(String, Any, Any=) -> String?"),
    ("transport", "patch", "(String, Any, Any=) -> String?"),
    ("transport", "delete", "(String, Any=) -> String?"),
    // auth (built in; the @elysium/auth package has the full set)
    ("auth", "jwtSign", "(String, String) -> String"),
    ("auth", "jwtVerify", "(String, String) -> Bool"),
    ("auth", "jwtDecode", "(String) -> String?"),
    ("auth", "hashPassword", "(String) -> String"),
    ("auth", "verifyPassword", "(String, String) -> Bool"),
    ("auth", "sha256", "(String) -> String"),
    ("auth", "md5", "(String) -> String"),
    ("auth", "createSession", "(Any) -> String"),
    ("auth", "getSession", "(String) -> Any"),
    ("auth", "destroySession", "(String) -> Bool"),
    ("auth", "grantRole", "(String, String) -> Bool"),
    ("auth", "revokeRole", "(String, String) -> Bool"),
    ("auth", "hasRole", "(String, String) -> Bool"),
    ("auth", "setRoles", "(String, ...Any) -> Bool"),
    ("auth", "grantPermission", "(String, String) -> Bool"),
    ("auth", "revokePermission", "(String, String) -> Bool"),
    ("auth", "checkPermission", "(String, String) -> Bool"),
    ("auth", "checkAccess", "(String, String) -> Bool"),
    ("auth", "setPermissions", "(String, ...Any) -> Bool"),
    ("auth", "hasScope", "(String, String) -> Bool"),
    ("auth", "generateApiKey", "(Any=) -> String"),
    ("auth", "validateApiKey", "(String) -> Bool"),
    ("auth", "createTenant", "(String) -> String"),
    ("auth", "getTenant", "(String) -> String?"),
    ("auth", "listTenants", "() -> [String]"),
    ("auth", "tenantContext", "(String) -> String?"),
];

fn parse_type(s: &str) -> StdType {
    let s = s.trim();
    if let Some(inner) = s.strip_suffix('?') {
        return match parse_type(inner) {
            StdType::Plain(t) => StdType::Plain(Type::Option(Box::new(t))),
            StdType::Num => StdType::Num,
        };
    }
    if let Some(inner) = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        return match parse_type(inner) {
            StdType::Plain(t) => StdType::Plain(Type::Array(Box::new(t))),
            StdType::Num => StdType::Plain(Type::Array(Box::new(Type::Unknown))),
        };
    }
    // A record: `{view: String, x: Float}` (its fields hold plain types).
    if let Some(inner) = s.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
        let fields = inner
            .split(',')
            .filter_map(|f| f.split_once(':'))
            .map(|(n, t)| {
                let t = match parse_type(t) {
                    StdType::Plain(t) => t,
                    StdType::Num => Type::Unknown,
                };
                (n.trim().to_string(), t)
            })
            .collect();
        return StdType::Plain(Type::Record(fields));
    }
    StdType::Plain(match s {
        "Int" => Type::Int,
        "Float" => Type::Float,
        "Bool" => Type::Bool,
        "String" => Type::String,
        "Nil" => Type::Nil,
        "Any" => Type::Unknown,
        "Num" => return StdType::Num,
        other => Type::Named(other.to_string(), vec![]),
    })
}

fn parse_sig(text: &str) -> StdSig {
    let (params, ret) = text.split_once("->").expect("signature has ->");
    let params = params.trim().trim_start_matches('(').trim_end_matches(')');
    let params = params
        .split(',')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .map(|p| {
            let rest = p.starts_with("...");
            let p = p.trim_start_matches("...");
            let optional = p.ends_with('=');
            let p = p.trim_end_matches('=');
            StdParam { ty: parse_type(p), optional, rest }
        })
        .collect();
    StdSig { params, ret: parse_type(ret) }
}

/// The signature of `module.function`, if the standard library has it.
pub fn signature(module: &str, function: &str) -> Option<StdSig> {
    TABLE
        .iter()
        .find(|(m, f, _)| *m == module && *f == function)
        .map(|(_, _, sig)| parse_sig(sig))
}

/// Is `module` a built-in module?
pub fn is_module(name: &str) -> bool {
    TABLE.iter().any(|(m, _, _)| *m == name)
        || matches!(name, "unique" | "jsobject" | "jsreflect" | "langchain" | "langgraph" | "webworker")
}

/// Every module function and its signature in the notation above (for an
/// editor's completion).
pub fn all() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    TABLE.iter().copied()
}

/// The functions of a module, for "did you mean" messages.
pub fn functions_of(module: &str) -> Vec<&'static str> {
    TABLE.iter().filter(|(m, _, _)| *m == module).map(|(_, f, _)| *f).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_signature_parses() {
        for (m, f, s) in TABLE {
            let sig = parse_sig(s);
            // Drawing takes the most: `game.sprite(name, sx, sy, sw, sh, x, y, w, h)`.
            assert!(sig.params.len() <= 9, "{}.{}", m, f);
        }
        let s = signature("fs", "readFile").unwrap();
        assert!(matches!(s.ret, StdType::Plain(Type::Option(_))));
        let s = signature("string", "substring").unwrap();
        assert!(s.params[2].optional);
    }
}
