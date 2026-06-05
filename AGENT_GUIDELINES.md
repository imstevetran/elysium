

### GitHub Pages Documentation Site (added May 2026)
- Full documentation site in `core/docs/` (28+ static HTML pages)
- **Structure**:
  - `docs/index.html` — Home page with hero, feature grid, hello world, Todo app example
  - `docs/guide/index.html` — Complete language guide (variables, functions, types, control flow, error handling, memory, concurrency, human-centric constructs)
  - `docs/ui/index.html` — Declarative UI layer guide (components, state, conditional rendering, two-way binding, styling, built-in views)
  - `docs/std/index.html` — Standard library reference (console, fs, transport, string 30+ methods including crypto, regex, datetime)
  - `docs/spec/index.html` — Spec-driven development (spec/describe, feat/it, expect, todo, question, bench/bm)
  - `docs/tooling/index.html` — CLI compiler, npm package `elysium-lang`, EPM package manager, linter, syntax highlighter, doc generator, environment filtering
  - `docs/recipes/index.html` — Recipe hub with 16 cards linking to individual recipe pages
  - 16 individual recipe pages covering: hello-world, functions-imports, console-logging, switch-case, filesystem, http-requests, string-crypto, datetime, regex, async-parallel, spec-testing, benchmarking, classes, stub-env, ui-counter, discount
- **Branding**: Official gold logo at `docs/assets/brand/elysium-logo.png` (navbar + home hero); `favicon.png` / `logo-icon.png` derived for tab icon
- **Styling**: Dark theme inspired by Vercel/modern docs, responsive, with syntax highlighting classes, copy-to-clipboard on code blocks, mobile navigation, intersection-observer animations
- **Site location**: `core/docs/` (source of truth in this monorepo)
- **Public URL**: `https://elysiumlang.github.io/` via docs-only mirror repo `elysiumlang/elysiumlang.github.io`
- **Mirror workflow**: `.github/workflows/docs-mirror.yml` pushes `core/docs` to `elysiumlang/elysiumlang.github.io` on `main` when docs change; needs repo secret `DOCS_DEPLOY_TOKEN` (PAT with `contents: write` on the Pages repo)
- **Manual mirror**: `./scripts/mirror-docs.sh` (set `DOCS_REPO` if using SSH)
- **Pages repo setup**: (1) Create org/user `elysiumlang` + empty public repo `elysiumlang.github.io`, (2) Settings → Pages → Deploy from branch `main` / `/ (root)`, (3) Add `DOCS_DEPLOY_TOKEN` to `imstevetran/elysium` secrets, (4) push doc changes to `main` or run workflow manually
- **This repo does not host Pages** — only mirrors docs outward; language repo stays `imstevetran/elysium`
- **Package registry page** (`docs/packages/index.html`): loads live from `https://raw.githubusercontent.com/imstevetran/epm-registry/main/registry.json`; `docs/data/packages-meta.json` only supplies icons/categories/tags for known packages (presentation layer, not the source of truth)
- **EPM registry packages** (May 2026): official packages under `@elysium/*` (`auth`, `ble`, `zigbee`, `langchain`, `langgraph` @ 0.1.0); sources in `packages/@elysium/`; imports `#/@elysium/<name>`; compiler aliases legacy `#/langchain` → `@elysium/langchain`
- **EPM auth model** (May 2026): `epm login` → `gh` browser/device flow; `epm publish`/`org create`/`grant` require GitHub user; package `owner` is only account that can `epm grant`; org `owner` is only account that can create packages under `@org/*`
- **README updated**: Now points to documentation site, includes full project structure tree

### VS Code Extension (added May 2026)
- Extension created at `vscode-elysium/` — provides syntax highlighting, snippets, and language config for `.ely` and `.elyx` files
- **TextMate grammar** (`syntaxes/elysium.tmLanguage.json`): 15 pattern repositories covering all 57 keywords, type names, builtins, comments (///, //, /* */), strings with escapes, numbers, operators/arrows, XML tags (.elyx), import statements, function/class/component/enum/typealias definitions with entity-name scoping, and a variable catch-all
- **Keywords**: Scoped as `keyword.control`, `keyword.declaration`, `keyword.other`, `constant.language`
- **Operators**: Arrow `->`/`<-` before individual chars to prevent split matching
- **XML tags**: Handle attribute expressions via `meta.expression` inside `{...}` curly braces
- **Language config**: Bracket pairs, auto-closing, indentation rules, onEnter rules
- **21 snippets** for common constructs (func, let, var, for, if, if-else, while, match, try-catch, class, component, enum, typealias, spec, describe, import, async, parallel, print, bench)
- **Packaged**: Published to Cursor as `imstevetran.elysium-lang` from VSIX at `vscode-elysium/elysium-lang-0.1.0.vsix`
- **Verified**: Tokenization tested against all example files via vscode-textmate; `->` correctly scoped as arrow, `result` not mistaken for type, XML expression braces properly handled
- **To rebuild**: `cd vscode-elysium && npx @vscode/vsce package && code --install-extension elysium-lang-0.1.0.vsix --force`

### GitHub Actions CI/CD (added May 2026)
- Two workflows created in `.github/workflows/`:
  - **`ci.yml`**: Runs on push/PR to `main` across ubuntu/macos/windows. Installs LLVM 18 (required by inkwell), builds Rust workspace with `--release`, runs `cargo test`, and validates npm package structure via `npm pack --dry-run`.
  - **Ubuntu LLVM deps**: `llvm-18-dev` alone is not enough — `llvm-config --libnames --link-static` lists `libPolly.a` but Ubuntu splits it into `libpolly-18-dev`. Without it, `llvm-sys` fails with `could not find native static library Polly`.
  - **Windows LLVM**: `windows-latest` images preinstall LLVM 20 via Chocolatey; `choco install llvm --version=18.1.0` fails without uninstalling first (`choco uninstall llvm -y` then install 18.1.0).
  - **`release.yml`**: Triggered on `v*` tags. Four jobs:
    1. **build-binaries**: Matrix across ubuntu (linux x64), macos (arm64), windows (x64). Installs LLVM 18, runs `node scripts/build-binaries.js`, uploads gzipped binaries as artifacts.
    2. **create-release**: Downloads all binary artifacts and creates a GitHub Release with `softprops/action-gh-release`, attaching all `.gz` files and generating release notes.
    3. **publish-npm**: Uses npm Trusted Publishing (OIDC) with `id-token: write` permission. No `NPM_TOKEN` needed -- npm CLI >= 11.5.1 auto-detects OIDC. Publishes from `npm-package/` with automatic provenance attestation.
    4. **docs mirror** (separate workflow `docs-mirror.yml`): pushes `core/docs` to `elysiumlang/elysiumlang.github.io` when docs change on `main`
- **User setup needed**:
  1. Docs mirror: create `elysiumlang/elysiumlang.github.io`, enable Pages from `main`, add `DOCS_DEPLOY_TOKEN` secret on this repo
  2. npm Trusted Publisher: npmjs.com/package/elysium-lang/settings -> Trusted Publisher -> GitHub Actions: `imstevetran/elysium`, workflow `release.yml`, allow `npm publish`
  3. (Optional) Package settings -> Publishing access -> "Require two-factor authentication and disallow tokens"

### Release process (added May 2026)
- Use `./scripts/release.sh <version>` to cut a release. Example: `./scripts/release.sh 0.2.0`
- The script bumps the version in `Cargo.toml`, `npm-package/package.json`, and `vscode-elysium/package.json`, commits, and tags.
- After running the script, push both the commit and the tag:
  ```
  git push origin main
  git push origin v0.2.0
  ```
- The CI release workflow (`.github/workflows/release.yml`) then automatically:
  1. Builds native binaries for Linux x64, macOS ARM64, and Windows x64
  2. Creates a GitHub Release with those binaries attached + auto-generated release notes
  3. Publishes `elysium-lang@<version>` to npm via Trusted Publishing (OIDC) with provenance attestation
  4. (Docs deploy separately via `docs-mirror.yml` when `core/docs` changes on `main`)
- The release workflow triggers on tags matching `v*`. The tag must be an annotated/lightweight tag pushed to the remote.
- Version must follow semver (`<major>.<minor>.<patch>`). The script validates this.
- The script requires a clean working tree (no uncommitted changes).

### `core/src` layout (reorganized May 2026)
- **`lib.rs` + `main.rs`**: library root and thin CLI entry (`main.rs` ~300 lines)
- **`frontend/`**: `ast`, `lexer`, `parser`
- **`middle/`**: `hir`, `ownership`, `type_checker`
- **`backend/`**: `mir`, `codegen`, `codegen_tools`
- **`driver/`**: `cli`, `compile`, `imports`, `desugar`, `stubs`, `elyx_cmd`, `commands`, `source`
- **`epm/`**: package manager (`init`, `install`, `publish`, `update`, `manifest`, `module`, `port`, `migrate`, `extension`)
- **`ui/`**: `elyx` (.elyx parser)
- **`tools/`**: `highlighter`, `linter`, `debug`, `test_runner`
- **`error.rs`**: shared at crate root; `crate::ast` etc. re-exported from `lib.rs` for stable paths

### BLE (Bluetooth Low Energy) Package (added May 2026)
- BLE operations via `ble.` method-call syntax: scanning, connect/disconnect, read/write characteristics, RSSI
- Desugaring in `main.rs` (`desugar_builtin_calls`) converts `ble.method(...)` → `__ble_method(...)` (same pattern as fs/transport/regex/datetime)
- Type checker registers `__ble_*` builtins:
  - **Void** `→ Nil`: `scan`, `stopScan`, `disconnect(addr)`, `writeCharacteristic(addr, uuid, value)`
  - **String** `→ String`: `connect(addr)`, `readCharacteristic(addr, uuid)`, `readRssi(addr)`, `deviceName(addr)`
  - **Bool** `→ Bool`: `isConnected(addr)`, `isScanning`
- MIR: Uses `MirStmt::BleCall { result, method, args, dbg_line }` for both void and return-value contexts
- C backend codegen (`emit_ble_call`): emits `printf` stubs `[ble] method: ...` — real BLE requires platform-native frameworks (CoreBluetooth on macOS, BlueZ on Linux) that are impractical to embed in the compiled C binary
- JS runtime `npm-package/runtime/ble.js` provides full implementation:
  - **Browser**: Uses Web Bluetooth API (`navigator.bluetooth.requestDevice`, GATT service/characteristic access)
  - **Node.js**: Uses `@abandonware/noble` package for BLE scanning, connection, and characteristic operations
  - Falls back to stub logging if no BLE backend is available
  - Maintains internal device registry (`Map<address, { peripheral, name, rssi }>`)
- Exported via `require('elysium-lang').ble`
- Example: `examples/ble.ely` demonstrates scanning, connecting, reading/writing characteristics, RSSI, and disconnecting
- Type-checking verified: `cargo run -- check examples/ble.ely` passes

### LangChain Package (LLM, Chat, RAG, Agents, AI) — Elysium Source Package (Reworked May 2026)
- Spec-driven tests at `tests/test_langchain.ely` — uses `spec "LangChain" { feat "..." { expect <expr> } }` to verify all 14 langchain functions type-check correctly
- LangChain-style AI operations implemented as a pure Elysium source file at `packages/@elysium/langchain/langchain.ely`
- Uses Elysium's `import "#/@elysium/langchain" as langchain` syntax — no compiler-level builtin registration needed
- **Published to EPM registry** as `langchain@0.1.0` — installable via `epm install @elysium/langchain`
- Uses Elysium builtins (dict, json, math, http, env) instead of transport.post() URL hacks
- **Ollama/local model support**: No API key required. Set `OPENAI_BASE_URL` to your Ollama endpoint (default: `http://localhost:11434/v1`). Set `LLM_MODEL` for the default model (default: `qwen3.5:2b`).
- Environment variables: `OPENAI_BASE_URL`, `OPENAI_API_KEY` (optional for local), `LLM_MODEL`
- The `http.request()` response wrapper is parsed via `json.parse → json.get("body") → json.parse → json.get("choices.0.message.content")`
- API surface: `llm`, `chat`, `embed`, `similarity`, `template`, `rag`, `summarize`, `analyze`, `classify`, `translate`, `agent`, `agentStream`, `chain`, `extract`
- Example: `examples/langchain.ely` imports the package and exercises all operations
- Verified via `cargo run -- check examples/langchain.ely`, `cargo run -- check packages/@elysium/langchain/langchain.ely`

### Zigbee (Home Automation) Package (added May 2026)
- Zigbee home automation operations via `zigbee.` method-call syntax: network management, device control, attribute read/write, group management, binding
- Desugaring in `main.rs` (`desugar_builtin_calls`) converts `zigbee.method(...)` → `__zigbee_method(...)` (same pattern as fs/transport/regex/ble)
- Type checker registers `__zigbee_*` builtins:
  - **Void `→ Nil`**: `start`, `shutdown`, `permitJoin(seconds)`, `scan`, `on(dev, ep, cluster)`, `off(dev, ep, cluster)`, `toggle(dev, ep, cluster)`, `writeAttribute(dev, ep, cluster, attr, value)`, `addToGroup(dev, groupId)`, `removeFromGroup(dev, groupId)`, `bind(srcDev, srcEp, dstDev, dstEp)`
  - **String `→ String`**: `readAttribute(dev, ep, cluster, attr)`, `getDeviceName(dev)`, `getManufacturer(dev)`
  - **Int `→ Int`**: `getDeviceCount`, `getPanId`, `getChannel`
  - **Bool `→ Bool`**: `isJoined`, `isOnline(dev)`, `isPermittingJoin`
- MIR: Uses `MirStmt::ZigbeeCall { result, method, args, dbg_line }` for both void and return-value contexts
- C backend codegen (`emit_zigbee_call`): emits `printf` stubs `[zigbee] method: ...` — real Zigbee requires platform-specific serial/USB dongle integration (TI CC2531/CC2652, Conbee II, Elelabs)
- JS runtime `npm-package/runtime/zigbee.js` provides full implementation:
  - **Node.js**: Optionally uses `zigbee-herdsman` for real coordinator communication via USB dongle
  - Maintains in-memory device registry with state tracking
  - All device control functions (on/off/toggle) work via Zigbee On/Off cluster commands
  - Group management and binding operations supported
  - Falls back to stub logging if no Zigbee backend is available
- Exported via `require('elysium-lang').zigbee`
- Example: `examples/zigbee.ely` demonstrates start, permitJoin, device control, attribute reads, group management, and shutdown
- Type-checking verified via `cargo run -- check examples/zigbee.ely`

### LangGraph Package (Stateful Graph-Based Agent Orchestration) — Elysium Source Package (Reworked May 2026)
- Spec-driven tests at `tests/test_langgraph.ely` — uses `spec "LangGraph" { feat "..." { expect <expr> } }` to verify all 12 langgraph functions type-check correctly
- LangGraph-style stateful agent orchestration implemented as a pure Elysium source file at `packages/@elysium/langgraph/langgraph.ely`
- Uses Elysium's `import "#/@elysium/langgraph" as langgraph` syntax — no compiler-level builtin registration needed
- **Published to EPM registry** as `langgraph@0.1.0` — installable via `epm install @elysium/langgraph`
- All functions delegate to the JS runtime via `transport.post("__langgraph__/<method>", body)`:
  - The `__langgraph__/` URL prefix is intercepted by `npm-package/runtime/transport.js` and routed to `npm-package/runtime/langgraph.js`
  - Multi-argument functions encode parameters with `|||` delimiter
- API surface: `graph`, `addNode`, `addEdge`, `addConditionalEdges`, `compile`, `invoke`, `stream`, `getState`, `updateState`, `branch`, `interrupt`, `resume`
- JS runtime provides full implementation: state graphs, conditional routing, LLM nodes, streaming, interrupt/resume, parallel branching
- Falls back to mock responses if no API key is configured
- Example: `examples/langgraph.ely` imports the package and exercises all operations
- Verified via `cargo run -- check examples/langgraph.ely`

### `elysium test` Command (added May 2026)
- New CLI subcommand `elysium test [path]` — runs spec-driven tests
- Usage:
  - `elysium test` — scans `core/examples/` directory for `.ely` files with `spec` blocks
  - `elysium test core/examples/spec_simple.ely` — runs a single file
  - `elysium test core/examples/ --dry-run` — lists specs and feats without type-checking
  - `elysium test --env test` — use the "test" environment for stub filtering (default: "test")
- **Design**: Elysium's `spec`/`feat`/`expect` are compile-time constructs. `expect <expr>` validates that `<expr>` is well-typed. There is no runtime execution — if type-checking passes, all specs pass.
- **Implementation** (3 files): `src/cli.rs` — `Test` command with `path`, `--dry-run`, `--env` options; `src/test_runner.rs` — `run_tests_in_file()` and `list_tests()` functions; `src/main.rs` — `cmd_test()` dispatch with import resolution, stub filtering, and summary output
- Output format: per-file header, spec/tests count, checkmarks for each passing spec/feat, summary line
- When type-checking fails, the error is printed and the file is marked as failed
- Exit code is non-zero if any file has failures
- Currently has spec examples in `core/examples/spec_simple.ely`, `core/examples/spec_example.ely`

### Schedule (Cron) Keyword for Background Functions (added May 2026)
- New `schedule "expr" func name() { ... }` syntax for running functions on a timer in the background
- **Supports two formats**:
  - **Cron-style**: `*/5 * * * *`, `0 8 * * *`, `0 */2 * * *` (standard 5-field cron)
  - **Friendly formats**: `every 5 minutes`, `every hour`, `hourly`, `daily at 08:00`, `at 08:00 every day`, `every Monday at 09:00`, `every month on day 15 at 10:00`, `every 2 hours`, `every minute`, `minutely`, `daily`, `weekly`, `monthly`, `every Monday`
- **Implementation**:
  - `parse_schedule()` in `src/codegen.rs`: Detects cron vs friendly (5 fields without alphabetic chars = cron), dispatches accordingly
  - `parse_friendly()` handles: `every N <unit>`, `every <unit>`, `hourly`/`daily`/`weekly`/`monthly` aliases, `at HH:MM` extraction from anywhere in the string, day-of-week detection (e.g. `every Monday`)
  - Returns `ScheduleKind` enum: `Interval(u32)`, `DailyAt { hour, min }`, `WeeklyAt { dow, hour, min }`, `MonthlyAt { dom, hour, min }`
- **Runtime behavior**:
  - `Interval` schedules: compile-time constant `sleep(N)` in infinite loop (no `time()` needed)
  - Time-of-day schedules (`DailyAt`, `WeeklyAt`): runtime `time()` + arithmetic computes seconds-until-next-occurrence as the initial sleep, then `sleep(base_interval)` for subsequent iterations. Uses SSA-correct `select` instruction (no phi nodes needed)
- **Pipeline changes** (8 files):
  - `src/lexer.rs`: Added `Schedule` keyword token
  - `src/ast.rs`: Added `schedule_expr: Option<String>` to `Function`
  - `src/parser.rs`: Parse `schedule "cron" func ...` and `schedule "cron" async func ...`; added `parse_scheduled_func_def()` with `schedule_expr` param
  - `src/hir.rs`: Propagated `schedule_expr` through `HirFunction`
  - `src/mir.rs`: Propagated `schedule_expr` through `MirFunction`
  - `src/codegen.rs`: ~180 lines of schedule-parsing logic (cron + friendly), `ScheduleKind` enum, `parse_schedule()`, `parse_cron()`, `parse_friendly()`, `parse_every_n()`, `parse_every_unit()`, `schedule_base_interval()` free functions; thread wrapper emits interval-sleep or time-of-day wrapper; runtime `time()` call for initial offset with `select` for SSA; `call_scheduled_func()` helper; `_entry_block` unused var suppressed
  - `src/highlighter.rs`: Added `Schedule` to keyword rendering
  - `src/mir.rs`: Test `lower_hir_stmts` updated with `schedule_expr: None`
- Example: `examples/schedule.ely` with 5 scheduled functions using different formats
- Verified: `cargo test` — all 116 tests pass; `cargo run -- check examples/schedule.ely` passes; `cargo run -- build examples/schedule.ely` produces valid LLVM IR with `time()`, `select`, `sleep`, and `pthread_create`/`pthread_detach`

### Wait Keyword (added May 2026)
- New `wait <millis>` statement — pauses execution for N milliseconds
- Syntax: `wait 1000` (waits 1 second), `wait 500` (waits 500ms)
- **Implementation** (11 files):
  - `src/lexer.rs`: Added `Wait` token
  - `src/ast.rs`: Added `Wait` struct with `millis: u64` field and `Stmt::Wait(Box<Node<Wait>>)` variant
  - `src/parser.rs`: Added `parse_wait_stmt()` that consumes `wait <int>`; `Token::Wait` in `peek_is` and `token_eq`; dispatch in `parse_stmt`
  - `src/hir.rs`: Added `HirStmt::Wait(u64, u32)` variant and lowering from AST
  - `src/mir.rs`: Added `MirStmt::Wait(u64, u32)` variant; `stmt_line` and `lower_stmt` lowering from HIR
  - `src/codegen.rs`: Emits `usleep(millis * 1000)` LLVM call; `emit_wait_stmt` helper; `MirStmt::Wait` in `emit_stmt` dispatch and line extraction
  - `src/type_checker.rs`: `Stmt::Wait(_) => Type::Nil`
  - `src/ownership.rs`: `Stmt::Wait(_) => Ok(())`
  - `src/linter.rs`: `Stmt::Wait(_) => {}`
  - `src/highlighter.rs`: `Token::Wait => SpanKind::Keyword`
  - `src/main.rs`: `Stmt::Wait(_)` no-ops in both desugar functions
  - `src/codegen_tools.rs`: `Stmt::Wait(_)` no-op in `collect_calls_in_stmt`
- Codegen emits `declare i32 @usleep(i32)` and calls `usleep(millis * 1000)` (microseconds)
- Example: `examples/wait.ely` with `wait 1000` and `wait 500`
- Verified: `cargo test` — all 116 tests pass; `cargo run -- check examples/wait.ely` passes; IR shows `call i32 @usleep(i32 <micros>)`

### Auth Package (Session, JWT, Passkey, OAuth2, Authorization, Multi-tenant) (added May 2026)
- Comprehensive auth operations via `auth.` method-call syntax: JWT sign/verify/decode, session CRUD, password hashing/verification, permission/role/scope checks, OAuth2 authorization code flow, passkey (WebAuthn) registration/authentication, API key generation/validation, RBAC access control, and multi-tenant management
- Desugaring in `main.rs` (`desugar_builtin_calls`) converts `auth.method(...)` → `__auth_method(...)` (same pattern as langchain/ble/zigbee)
- Type checker registers `__auth_*` builtins:
  - **String `→ String`**: `jwtSign(payload, expiresIn)`, `jwtVerify(token)`, `jwtDecode(token)`, `createSession(userId, data)`, `getSession(sessionId)`, `hashPassword(password)`, `verifyPassword(password, hash)`, `checkPermission(user, perm)`, `hasRole(user, role)`, `hasScope(token, scope)`, `oauth2Authorize(clientId, redirectUri, scope)`, `oauth2Token(code, clientId, clientSecret)`, `oauth2Refresh(refreshToken, clientId)`, `passkeyRegister(userId, userName)`, `passkeyAuthenticate(userId)`, `tenantContext(tenantId)`, `getTenant()`, `listTenants()`, `createTenant(tenantId, config)`, `grantRole(user, role)`, `grantPermission(user, perm)`, `revokeRole(user, role)`, `revokePermission(user, perm)`, `generateApiKey(userId)`, `validateApiKey(apiKey)`, `checkAccess(userId, resource, action)`, `setRoles(userId, rolesJson)`, `setPermissions(userId, permsJson)`
  - **String `→ Nil`**: `destroySession(sessionId)`
- MIR: Uses `MirStmt::AuthCall { result, method, args, dbg_line }` for both void and return-value contexts
- C backend codegen (`emit_auth_call`): emits `printf` stubs `[auth] method: use JS runtime` — real auth operations require the Node.js runtime
- JS runtime `npm-package/runtime/auth.js` provides full implementation:
  - **JWT**: HMAC-SHA256 signing/verification with custom claims, expiration (`exp`), issuer (`iss`), not-before (`nbf`)
  - **Session**: In-memory session map with TTL-based expiry, create/get/destroy
  - **Password**: Salted PBKDF2-SHA256 hashing with salt:hash format
  - **Authorization**: Role/permission checks on in-memory user-role and user-permission maps
  - **OAuth2**: Authorization code flow with client registration, code generation (10-min TTL), token exchange, refresh token rotation
  - **Passkey**: WebAuthn-style registration and authentication option generation with challenge/credential management
  - **API Key**: `ely_`-prefixed key generation with SHA-256 lookup
  - **RBAC**: Role-based access control with role-permission matrix (admin/editor/viewer) and direct permission matching
  - **Multi-tenant**: Tenant CRUD, tenant context isolation, default tenant initialization
  - Configurable via environment variables: `AUTH_JWT_SECRET`, `AUTH_JWT_ISSUER`, `AUTH_SESSION_TTL_MS`, `AUTH_TENANT_ID`
- Exported via `require('elysium-lang').auth`
- Example: `examples/auth.ely` demonstrates JWT, sessions, passwords, permissions, RBAC, OAuth2, passkey, API keys, and multi-tenant operations
- Type-checking verified via `cargo run -- check examples/auth.ely`

### WASM Package (WebAssembly) (added May 2026)
- WebAssembly operations via `wasm.` method-call syntax: compile, instantiate, call, memory read/write, exports listing, destroy, reset
- Desugaring in `main.rs` (`desugar_builtin_calls`) converts `wasm.method(...)` → `__wasm_method(...)` (same pattern as fs/transport/langchain)
- Type checker registers `__wasm_*` builtins — all return String:
  - `compile(source)`, `instantiate(moduleId, importsJson)`, `call(instanceId, name, argsJson)`
  - `memory(instanceId)`, `writeMemory(instanceId, offset, data)`, `readMemory(instanceId, offset, length)`
  - `exports(instanceId)`, `destroy(instanceId)`, `reset()`
- MIR: Uses `MirStmt::WasmCall { result, method, args, dbg_line }` for both void and return-value contexts
- C backend codegen (`emit_wasm_call`): emits `printf` stubs `[wasm] method: use JS runtime` — real WASM requires WebAssembly runtime
- JS runtime `npm-package/runtime/wasm.js` provides full implementation:
  - Compiles WAT or raw wasm bytes, instantiates with optional imports
  - Calls exported functions with JSON-encoded args, reads/writes memory via base64
  - Lists exports, destroys instances, resets all state
  - Falls back to mock if WebAssembly not available
- Exported via `require('elysium-lang').wasm`
- Example: `examples/wasm.ely` demonstrates compile, instantiate, call, exports, destroy, reset
- Type-checking verified via `cargo run -- check examples/wasm.ely`

### WebWorker Package (added May 2026)
- WebWorker operations via `webworker.` method-call syntax: create, postMessage, onMessage, waitMessage, terminate, pool management
- Desugaring in `main.rs` converts `webworker.method(...)` → `__webworker_method(...)` (same pattern)
- Type checker registers `__webworker_*` builtins — all return String:
  - `create(scriptOrCode)`, `postMessage(workerId, message)`, `onMessage(workerId)`, `waitMessage(workerId)`
  - `terminate(workerId)`, `isRunning(workerId)`, `activeCount()`, `terminateAll()`
- MIR: Uses `MirStmt::WebWorkerCall { result, method, args, dbg_line }`
- C backend codegen (`emit_webworker_call`): emits `printf` stubs `[webworker] method: use JS runtime`
- JS runtime `npm-package/runtime/webworker.js` provides full implementation:
  - Creates real Workers in browser/Node.js (worker_threads) with inline code or script URL
  - Falls back to mock worker context when native workers unavailable
  - Maintains per-worker message queues for non-blocking reads
  - Supports waitMessage with 5s timeout polling, terminateAll for pool management
- Exported via `require('elysium-lang').webworker`
- Example: `examples/webworker.ely` demonstrates create, postMessage, onMessage, isRunning, activeCount, terminate, terminateAll
- Type-checking verified via `cargo run -- check examples/webworker.ely`

### `elysium update` and `elysium migrate` Commands (added May 2026)
- Two new CLI subcommands for dependency management and source-level migration.

**`elysium update [package]`** — Checks the EPM registry for newer versions of dependencies:
  - `package` — optional target package; omit to check all dependencies
  - `--apply` / `-a` — writes updated version constraints to `elysium.json`
  - `--latest` — upgrades to absolute latest version (ignores constraint range)
  - `--force` — allows downgrade if latest is lower than current
  - Reads `elysium.json` from the project root, queries the local EPM registry cache (`~/.epm/.epm-registry/`), compares constraints against available versions using semver (caret `^` resolution by default), and reports which packages can be updated
  - After `--apply`, run `epm install` to update the lockfile and installed packages

**`elysium migrate [path]`** — Applies automatic source-level transformations to `.ely` files:
  - `file` — optional path to `.ely` file or directory (defaults to recursive cwd scan, skips `target`, `.git`, `node_modules`, `elysium_modules`, `.epm`)
  - `--check` — exit non-zero if any file needs migration (CI mode)
  - `--dry-run` — show what would change without writing
  - `--force` — apply migrations marked as "requires manual review"
  - **Registered migrations**:
    1. `webworker-to-worker` — Renames `webworker.*` calls to `worker.*` (webworker API merged into worker). Automatic.
    2. `bm-to-bench` — Replaces `bm` keyword with `bench` for consistency. Automatic.
    3. `normalize-imports` — Prepends `./` to relative import paths missing a prefix. Automatic.
    4. `describe-to-spec` — Replaces `describe`→`spec` and `it("...")`→`feat("...")`. **Requires manual review** (enabled only with `--force`).
  - Mutations are applied sequentially and idempotently (running twice produces the same result)
  - All changes are reported with per-file, per-change granularity

**Implementation**: `src/cli.rs` — `Update` and `Migrate` command options; `src/update.rs` — registry query, semver comparison, manifest writing; `src/migrate.rs` — migration registry, apply functions, recursive file collection


## Elysium Language Skill (added May 30, 2026)
- Created project skill at `.cursor/skills/elysium-lang/` to teach agents how to read, write, compile, and understand Elysium 2.0 end-to-end
- **3 files**:
  - `SKILL.md` (230 lines) — Main skill with essential reference, CLI usage, all built-in packages (fs, transport, string, regex, datetime, ble, zigbee, auth, wasm, worker), langchain/langgraph source packages, UI components, schedule, stubs, spec/testing, error handling, conventions, and the 7-layer builtin package creation pattern
  - `reference.md` (309 lines) — Full syntax reference covering variables, functions, control flow, types, enums, classes, error handling, memory, concurrency, human-centric constructs (bc, only, ellipsis), doc comments, imports, UI components, specs, schedule, wait, stubs, complete keyword list (57 tokens), operators, built-ins, type names, and environments
  - `examples.md` (401 lines) — 21 practical code examples: hello world, discount with bc/only, switch/case, filesystem, HTTP transport, string crypto, datetime, regex, imports, async/parallel, specs, classes, UI components, LangChain, LangGraph, Auth, schedule/wait, workers, WebAssembly, Result error handling, stubs, plus CLI commands reference
- **Always consult**: CONTRIBUTION_GUIDELINES.md for conventions, and the skill files for language reference

### Multi-line / Backtick Strings (added May 2026)
- Backtick string support added to the lexer: `` `[^`]*` `` — strings delimited by backticks that CAN contain double quotes `"` but NOT backticks
- Useful for inline JSON, HTML snippets, or any string that needs embedded `"` characters
- **Lexer**: `Token::BacktickString(String)` variant added to `src/lexer.rs`
- **Parser**: `is_string_lit()` and `expect_string()` both match `BacktickString` — it's treated identically to `StringLiteral` throughout the pipeline
- **Highlighter**: `BacktickString` → `SpanKind::String` in `src/highlighter.rs`
- Syntax: `` let json = `{"key": "value"}` `` — no escaping needed for double quotes
- Works with multi-line content: `` let multi = `{
  "name": "Elysium"
}` ``

### Inline JSON / Record Object Literals (added May 2026)
- Elysium now supports inline JSON object literal syntax: `{ "key": value, ... }`
- **Parser**: `parse_block_expr()` detects the pattern (string-literal followed by colon after `{`) and delegates to `parse_record_literal()` which produces `Expr::Record(fields)`
- **Desugaring**: `desugar_builtin_in_expr()` transforms `Expr::Record` into `__json_buildObject("k1", v1, "k2", v2)` calls — this happens before type-checking, so the type checker only sees a normal function call
- **Type checker**: `__json_buildObject` registered with 20 params (10 pairs of `String, String`) as a varargs proxy
- **JS runtime**: `json.buildObject()` in `npm-package/runtime/json.js` already handles nested JSON strings
- Example: `let body = {"model": "gpt-4o", "temperature": "0.7"}`
- Backtick strings and Record literals can be combined for cleaner code

### Dict, JSON, Math, Env, HTTP Builtins (Reworked May 2026)
- Five new builtin packages added: `dict`, `json`, `math`, `env`, `http`
- **JS runtime modules** (all in `npm-package/runtime/`):
  - `dict.js` — mutable key-value string dictionaries with `create/set/get/has/delete/keys/length/clear`
  - `json.js` — JSON parsing (`parse`, `parseInline`, `get`, `stringify`, `free`), plus `buildObject`, `buildMessage`, `buildArray` for programmatic JSON construction
  - `math.js` — scalar (`sqrt`, `pow`, `abs`, `floor`, `ceil`, `round`, `sin`, `cos`, `tan`, `log`, `log2`, `log10`, `exp`, `max`, `min`) and vector (`sum`, `mean`, `dot`, `cosineSimilarity`, `euclidean`) math
  - `env.js` — `get(key)`, `set(key, value)` wrapping `process.env`
  - `http.js` — `request(method, url, headers, body)` async fetch-based, `requestSync` stub
- **Compiler changes**: Desugaring prefixes (`__dict_`, `__json_`, `__math_`, `__env_`, `__http_`), MIR variants (`DictCall`, `JsonCall`, `MathCall`, `EnvCall`, `HttpCall`), MIR lowering, type checker registration, codegen stubs
- All packages are automatically available via module name (no import needed)

### BLE and Zigbee Pure Elysium Packages (added May 2026)
- BLE and Zigbee operations now available as importable Elysium source packages
- **`packages/@elysium/ble/ble.ely`**: Wraps `__ble_*` builtins with clean API — `scan()`, `stopScan()`, `connect(address)`, `disconnect(deviceId)`, `readCharacteristic(devId, serviceUuid, charUuid)`, `writeCharacteristic(devId, serviceUuid, charUuid, value)`, `readRssi(deviceId)`, `deviceName(deviceId)`, `isConnected(deviceId)`, `isScanning()`
- **`packages/@elysium/zigbee/zigbee.ely`**: Wraps `__zigbee_*` builtins — `start()`, `shutdown()`, `permitJoin(seconds)`, `scan()`, `on(devId, ep, cluster)`, `off(devId, ep, cluster)`, `toggle(devId, ep, cluster)`, `readAttribute(devId, ep, cluster, attr)`, `writeAttribute(devId, ep, cluster, attr, value)`, `addToGroup(devId, groupId)`, `removeFromGroup(devId, groupId)`, `bind(srcDev, srcEp, dstDev, dstEp)`, `getDeviceName(devId)`, `getManufacturer(devId)`, `getDeviceCount()`, `getPanId()`, `getChannel()`, `isJoined()`, `isOnline(devId)`, `isPermittingJoin()`
- Import via: `import "#/@elysium/ble" as ble` or `import "#/@elysium/zigbee" as zigbee`
- Type-checking verified via `cargo run -- check packages/@elysium/ble/ble.ely` and `cargo run -- check packages/@elysium/zigbee/zigbee.ely`
- Examples: `examples/ble.ely`, `examples/zigbee.ely`

### `is` Operator — Runtime Type Checking (added May 30, 2026)
- New `is` keyword for runtime type checking: `expr is TypeName` returns `Bool`
- **Lexer**: `Token::Is` keyword token added to `src/lexer.rs`
- **AST**: `Expr::Is { value: Box<Node<Expr>>, type_name: String }` variant in `src/ast.rs`
- **Parser**: Parsed in `parse_cmp_expr()` — after comparison operators (`==`, `!=`, `<`, `>`, `<=`, `>=`) but before falling through. Expects `expr is Identifier` where Identifier is the type/class name
- **Desugaring**: `desugar_builtin_in_expr()` transforms `Expr::Is` → `__is_instanceof(expr, "TypeName")` call before type checking
- **Type checker**: `__is_instanceof(value, typeName)` registered as `(Infer, String) → Bool` in `self.functions`
- **MIR**: `MirStmt::IsCall { result, value, type_name, dbg_line }` variant — hands the value and type name runtime arguments to the backend
- **Codegen**: `emit_is_call()` prints `[is] instanceof: use JS runtime` stub for C/LLVM backend
- **JS runtime** (`npm-package/runtime/is.js`): `__is_instanceof(value, typeName)` walks the prototype chain using `constructor.name` to find a match. Exported as `__is_instanceof` on the runtime index.
- **Highlighter**: `Token::Is` → `SpanKind::Keyword`
- **Parser fixes**: `peek_is()` and `token_eq()` updated with `(Token::Is, Token::Is) => true` arm
- Syntax: `let isDog = animal is Dog` — returns `true` if `animal` is an instance of class `Dog` (or a subclass)
- Example: `examples/is_operator.ely`
- Verified: `cargo run -- check examples/is_operator.ely` passes; all 116 unit tests pass

## BLE & Zigbee: full Elysium packages (not compiler builtins)
- `ble.ely` and `zigbee.ely` are pure Elysium packages in `packages/`, imported via `import "#/@elysium/ble" as ble`
- They use `transport.post("__ble__/<method>", encodedArgs)` to delegate to JS runtime
- Compiler-level: no `__ble_*` / `__zigbee_*` prefixes; no special `MirStmt::BleCall`/`MirStmt::ZigbeeCall`; no codegen for these
- `transport.js` routes `__ble__/*` and `__zigbee__/*` URLs to `ble.js` and `zigbee.js` runtime modules (lazy-loaded)
- These packages **survive both UI and backend build** because they only use `transport.post()` — which is a compiler-level builtin
- All BLE/Zigbee builtins were removed from type_checker.rs, mir.rs, codegen.rs, and main.rs (desugaring prefix)
- Verified: `cargo run -- check examples/ble.ely` and `examples/zigbee.ely` pass; all 116 unit tests pass

## Test embedding pattern
- Tests for packages live **inside the package file itself** using `spec { ... }` blocks, not in `tests/`
- This keeps the package self-contained: `ely test packages/@elysium/langchain/langchain.ely` runs the specs
- Functions inside the package are called directly (no import alias needed): `llm(...)` not `langchain.llm(...)`
- Separate `tests/test_*.ely` files are for project-level integration tests (importing packages via `#/`)
- Verified: `ely test packages/@elysium/langchain/langchain.ely` passes 14 tests, `ely test packages/@elysium/langgraph/langgraph.ely` passes 12 tests

## WASM is a compilation target, not a runtime API
- WASM (`__wasm_*` builtins, `wasm.js`, `wasm.ely`) has been **removed entirely** from compiler and runtime
- WASM is now a **compilation target** for browser UI builds, configured in `elysium.json`:
  ```json
  { "ui": { "browser": { "target": "wasm" } } }
  ```
- No `wasm.*` runtime calls in source code — the compiler handles WASM output at the build level
- Future targets: `android`, `ios` for native mobile UI
- All `__wasm_*` references removed from: main.rs, type_checker.rs, mir.rs, codegen.rs, npm-package/runtime/

## VSCode extension (vscode-elysium/)
- **Syntax file**: `syntaxes/elysium.tmLanguage.json` — TextMate grammar for `.ely`/`.elyx`
- **Language config**: `language-configuration.json` — auto-closing pairs, brackets, indentation
- **Snippets**: `snippets/elysium.json` — code completion snippets
- When adding new syntax features, update all three files in sync with the compiler's lexer
- New keywords (`wait`, `schedule`, `worker`, `is`) must be added to keyword categories in `.tmLanguage.json`
- New string syntax (backtick strings `` ` ``) needs a string pattern in `.tmLanguage.json` and auto-closing pairs in `language-configuration.json`
- Verified: all 3 JSON files validate; all 116 tests pass

## `port_js.rs` — React JS to Elysium porting (78/78 files passing, 100%, active funcs: 139, commented funcs: 0)

### Current Status (June 5, 2026)
- **78/78 passing, 0 failing** (100%)
- **139 active functions, 0 commented** (down from 138 active / 2 commented)
- **`Object.defineProperty` / `Object.defineProperties` IS SUPPORTED** by the `jsobject` extension — these are no longer commented out or flagged for review. The porter keeps `Object.defineProperties(console, {...})` active and only comments the garbled inner lines (from JS spread syntax `{...props, value: prevLog}` mangled by type-annotation stripping).
- **`x--` / `x++` operators** are now converted to `x = x - 1` / `x = x + 1` in the final post-process pass `fix_inc_dec_define_property`.
- The `disabledLog()` and `disableLogs()` functions are now fully active (previously the last 2 commented functions).
- Key milestone: porter now includes **auto-generated review report** that flags each file's remaining commented patterns with reasons
- **Native destructuring support** — `let {X, Y} = obj` and `let [a, b] = list` are parsed natively by the Elysium compiler, desugared to individual `let` bindings

### Strategy
- **@flow / @noflow files**: Force text-based fallback (`port_source_raw_text`) since SWC's TypeScript/ES parsers can't handle Flow syntax (93% of files are @flow). SWC → text fallback pipeline: `port_source_raw_text` → `apply_inline_conversions` → `port_post_process`.
- **Non-flow files**: SWC parsing (Typescript/ES with `no_early_errors: true`), fall back to text if SWC fails
- **Pipeline**: `port_source` → SWC (TypeScript→ES→text fallback) → `apply_inline_conversions` → `port_post_process`
- **MANDATORY PRINCIPLE: Convert, don't comment**. The porter's first-order response must be producing *working Elysium code*. Commenting-out is the last resort, not the default. Never comment a pattern that has a valid Elysium equivalent.

### Pipeline architecture (`port_post_process`)
1. Phase 1: Fix import paths, comment bare imports, fix SWC garbled trailing
2. Main loop: Line-by-line pattern detection (50+ flags), continuation consumer for multi-line patterns
3. Post-loop: `remove_empty_else`, `convert_object_literals`, `convert_destructuring_lets`, `fix_export_body_lines`, `fix_dangling_bare_lines`, `fix_dangling_plus`
4. `fix_broken_functions` → `strip_decl_type_annotations` → `fix_depth_sweep` → `fix_broken_functions` (second pass) → `fix_orphaned_vars`
5. Final: `final_typeof_conversion` → `fix_js_switch` (second pass)

### Known cascade pattern
`// }` lines from `fix_broken_functions` closing a commented-out block → `fix_depth_sweep` sees unmatched active openers → comments them → orphan body → `expected expression`. The second `fix_broken_functions` pass catches some but not all orphan bodies.

### Key fixes
- **Object.defineProperty/defineProperties supported** (fixed via `jsobject` extension + porter). Removed from comment-out flags and review report in the porter. Added `fix_inc_dec_define_property` final pass that uncomments `Object.defineProperties`/`Object.defineProperty` headers (which earlier passes may have commented) and comments only the garbled inner lines from JS spread syntax. Runs at the very end of the pipeline.
- **`x--` / `x++` operators** → `x = x - 1` / `x = x + 1`. Handled by `fix_inc_dec_define_property`.
- **Orphaned closing paren clean-up**: Extended `fix_dangling_bare_lines` to catch single-quoted string continuations and orphaned `)` lines that belong to commented-out call headers.
- **Destructuring support** (native syntax + desugar): `let {X, Y} = obj` is now native Elysium syntax. The parser recognizes `let {X, Y} = expr` and `let [a, b] = list`. A new `desugar_destructuring` pass (runs before all other passes) converts `Stmt::LetDestruct` into individual `let` bindings. The porter emits native `let {X, Y} = obj` syntax. `has_let_destruct` removed from comment-out conditions.
- **`fix_orphaned_vars`** (+1 file): When a `let X = ...` or `let {X, Y} = ...` declaration is commented, subsequent active lines like `X.prop = ...` become orphan references. New pass comments them too.
- **`has_bare_close_paren` removal** (Major breakthrough, +5 files): Over-aggressively commented `})` lines that were valid closers for `({` pairs. `fix_depth_sweep` already handles genuine dangling closers.
- **`fix_broken_functions` second pass**: Added second call after `fix_depth_sweep` to consume bodies of headers that depth sweep later commented.
- **`fix_broken_functions` double-commenting fix**: Output loop checks if line already starts with `//` before adding `// ` prefix.
- **Flow return type stripping** (`translate_func_body`): `find_func_body_brace` helper to correctly handle object literal return types like `{current: T}`.
- **Switch statement commenting**: Added `"switch ("` to `find_js_runtime_pattern` start_patterns.
- **Nested Flow type assertion stripping** (`apply_inline_conversions`): Multi-pass scanner.
- **`in` operator**: Added `has_in_operator` detection.
- **Import path fixes**: `./src/` prefix stripping, `../DefaultPrepareStackTraceV8` path fix, bare module import expansion for `ReactNative`.

### Pattern flags in `port_post_process`
| Flag | Matches | Example |
|---|---|---|
| `has_eslint` | eslint-disable/enable lines | `// eslint-disable-next-line ...` |
| `has_increment` | ++ / -- operators | `i++` |
| `has_stack_trace` | Error.stackTraceLimit | `Error.stackTraceLimit = 100` |
| `dangling_plus` | line ending with `+` followed by commented line | `"prefix" +` |
| `has_arguments` | bare `arguments` keyword | `arguments.length` |
| `has_object_dot` | Object.keys/assign/freeze etc. | `Object.keys(obj)` |
| `has_js_function` | Function.prototype.bind/call | `fn.bind(ctx)` |
| `has_prototype` | .prototype access | `Klass.prototype` |
| `has_js_length` | .length on function param | `args.length` |
| `has_dangling_else` | `} else {` at line start | `} else {` |
| `has_regex_or_or` | `||` operator not in string | `a || b` |
| `js_pat` | JS runtime patterns (console, window, navigator) | `console.log` |
| `has_let_destruct` | destructured `let {a, b} =` | `let {x, y} = obj` |
| `has_pipe_line` | `|>` operator | `x |> f` |
| `has_colon_annotation` | `: string` / `: number` type annotations | `x: string` |
| `has_case_keyword` | `case X:` switch labels | `case "foo":` |
| `has_array_is` | Array.isArray() | `Array.isArray(x)` |
| `has_gt_flow_type` | `> =` garbled Flow type | `> = number` |
| `has_compound_assign` | `+= -= *= /=` operators | `x += 1` |
| `has_console_window_process` | console/window/process | `window.location` |
| `has_throw_error` | `throw Error(` or `throw new Error(` | `throw Error("msg")` |
| `has_render_keyword` | `render:` method shorthand | `render: function()` |
| `has_interface_block` | `interface X {` | `interface Props {` |
| `has_not_garbled` | `!not(` or `!!(` | `!not(cond)` from `!!cond` |
| `has_arrow_return_type` | `) => Type` bare return type | `) => string` |
| `has_error_dot` | `Error.` static access | `Error.prepareStackTrace` |
| `has_try_bare` | `try {` bare try block | `try {` |
| `has_js_runtime_post` | RunInRootFrame | `RunInRootFrame.ready()` |
| `has_optional_param` | `name?,` or `name?)` | `compare?,` |
| `has_dangling_brace` | lone `}` | standalone `}` |
| `has_return_type_brace` | `): Type {` | `): string {` |
| `has_js_builtin` | Uint8Array, Promise, Map, Set etc. | `new Map()` |
| `has_js_static_method` | String.fromCharCode etc. | `String.fromCodePoint()` |
| `has_bare_param` | lone `paramName,` continuation | `props,` |
| `has_stripped_type_annotation` | `?:` after param type stripping | `_ioInfo?` without `:` |
| `has_type_alias` | `type X =` | `type Props = {` |
| `has_jsx_generic_debris` | `..}>` or `...}>` | garbled generic closing |
| `has_gt_tail` | `,>` ending | `name,>` |
| `has_garbled_ternary` | `if ?` start | `if ? expr` |
| `has_break_keyword` | `break` or `continue` | `break` |
| `has_question_line` | `? ` at line start | `? expr` |
| `has_garbled_generic` | `let Name, Type> =` | `let cache, ReactCache> =` |
| `has_single_quote` | `'` at line start | `'string'` |
| `has_return_type_array` | `): [` | `func foo(): [` |
| `has_bare_decl` | `let x` without `=` | `let result` |
| `has_object_literal_parens` | `({` bare object start | `({key: val})` |
| `has_bare_close_paren` | `})` dangling | `})` |
| `has_empty_object` | ` = {}` | `let x = {}` |
| `has_dangling_assign` | `let x =` with commented RHS | `let ERR = // "msg"` |
| `has_shadow_assign` | `let x = true` above commented ternary | `let dev = true` |
| `has_dev_ternary` | `let x = true ? expr : nil` | `let x = true ? a : nil` |
| `has_typeof_js` | `typeof` runtime string comparison | `typeof x == "string"` |
| `has_bare_return_paren` | `return (` or lone `)` | `return (` |
| `has_continued_type_entry` | `number,`/`string,`/etc after `// }` | `number, // line` |
| `has_flow_variance` | `+` prefix (Flow variance) | `+end,` |
| `has_bare_gt` | lone `>` line | `>` |
| `has_type_body_continuation` | `Iterable<`/`Exclude<`/`SuspenseListRow` | `Iterable<React$Node> | ...` |

## Shared manifest.rs with ui/ssr config
- Created `src/manifest.rs` with a shared `Manifest` struct used by both `main.rs` and `update.rs`
- Fields:
  - `ui.browser.target`: `"js"` (default) or `"wasm"` — compilation target for browser UI
  - `ssr.enabled`: `bool` — enable server-side rendering when code targets a server runtime
  - `ssr.runtime`: optional string — `"node"`, `"deno"`, `"bun"`, `"elysium-server"`
- `find_project_root()` and `resolve_env_alias()` moved from `main.rs`/`update.rs` into `manifest.rs`
- `load_manifest()` utility loads and parses `elysium.json` from project root
- JSON serde is `#[serde(default)]` everywhere so existing projects without `ui`/`ssr` fields continue to work
- Example `elysium.json` updated with both `ui` and `ssr` sections
- Documented in SKILL.md (Project Configuration section) and examples.md (example 19)

## All builtins emit LLVM `printf` stubs (removed May 31, 2026)
- The original `core/src/runtime/runtime.c` was deleted — it was entirely dead code.
- **Every** builtin (env, json, http, math, dict, auth, worker, is) emits `printf("[xxx] method: use JS runtime\n")` in LLVM IR codegen.
- Only standard C library functions (`time`, `fopen`, `printf`, `curl` via popen, etc.) are called directly from LLVM IR — no `__ely_*` wrappers.
- Native C runtime code only lives in extension directories (`extensions/*/runtime/*.c`) where `extension` keyword declares platform-specific runtimes.

## JS→Elysium Porter Fixes (June 3, 2026) — Session 2: AST path + cascade

### Key Fixes Applied (all 226 tests pass)

**Root Cause**: The `Stmt::Expr` handler dumped multi-line `console.error(...)` expressions as a single output line via `span_str`. The post-processing continuation loop consumed all subsequent lines (including closing braces) when it encountered unbalanced parens from `console.error(` — cascading into commented function bodies.

6 cumulative fixes:

1. **`strip_flow_cast_pass` padding** — Replaced `((dispatcher: any): Dispatcher)` with `dispatcher` *plus spaces* to preserve byte offsets for SWC span extraction. Without this, SWC's `span_str` read garbage from shifted positions.

2. **Backward context guard (`is_param_list_context`)** — Prevents `try_strip_flow_cast` from matching `(` that are function parameter lists (preceded by `function`, `if`, `for`, `while`, `switch`, `catch`, `do`). This was corrupting function signatures like `resourceType: () => T)`.

3. **Pattern B strips `: Type` from inner content** — `((dispatcher: any): Dispatcher)` → Pattern B extracts `(dispatcher: any)`, then strips `: any` → returns just `dispatcher` in a single pass.

4. **`Stmt::Return` strips SWC leading comments** — SWC attaches comment lines to subsequent statements as leading spans. `span_str` included them, causing multi-line blobs. Now `Stmt::Return` emits only the `return expr` line, filtering out `//` lines.

5. **`fix_broken_functions` active header `// }` counting removed** — For active (non-commented) function headers, the code counted `// }` as brace closers. When `console.error(...)` was commented, its closing `)` produced a `// )` and the if-block's `}` became `// }`, which closed the function scope prematurely.

6. **`has_bare_return_paren` narrowed** — Changed from `stripped == "return ("` (matches any standalone `return (`) to `stripped.starts_with("return (") && !stripped.ends_with(')'` (only matches `return (` that doesn't close on the same line).

### Cascade Chain for resolveDispatcher()
```
original: return ((dispatcher: any): Dispatcher);
  → strip_flow_cast_pass: Pattern B extracts `dispatcher` (strips:any + )")
  → Stmt::Return emit: clean `return (dispatcher)` on single line
  → post_process: `return (dispatcher)` → has_bare_return_paren matches only if unclosed
  → with fix #6: NOT matched (ends with `)`) → line passes through
  → fix_depth_sweep: tracks brace matching correctly (no // } over-count)
  → result: return statement preserved, function body intact
```

### Remaining Issues with ReactHooks.js
- `resolveDispatcher`: trailing comments (`// Will result in...`) and `return (dispatcher)` are commented — the `// Will result...` comments come from SWC leading comments on a statement BETWEEN the last `}` and `return`. This intermediate statement's `span_str` picks up those comments.
- `getCacheForType`: fully commented — function has `function name<T>(param: () => T): T` signature with Flow `<T>` generic and `() => T` param type that both fail SWC parsing.
- `useEffectEvent`, `useOptimistic`, `useActionState`: fully commented — have Flow annotations in their source.
- `useSyncExternalStore`: params commented — Flow multi-line params with type annotations.


5 cumulative changes to `core/src/epm/port_js.rs` maintaining a **72/109 passing** baseline:

1. **`fix_commented_block_bodies` brace-only counting** — Changed from `opens-closes` (which counted `(`/`)` on same lookup) to specifically `{`/`}` only. This prevents premature loop exit on lines like `return dispatcher.useCacheRefresh()` whose `)` was lowering brace depth.

2. **`has_dangling_brace` disabled** — Renamed to `_has_dangling_brace = false`. The original pattern matched ANY lone `}` on its own line as a "dangling" brace, but many were legitimate closers for active `if`/`func` blocks. `fix_depth_sweep` handles truly stray `}` via its EOF handler.

3. **Second `fix_broken_functions` pass after `fix_depth_sweep`** — When `fix_depth_sweep` comments a `func`/`if` header, the body becomes orphaned. A second pass consumes the orphan.

4. **`is_split` for commented split func headers** — `fix_broken_functions` now tags split func headers (e.g. `// func useState(` with `): T {` on next line) for re-commenting even when body is fully commented. Otherwise the dangling `(` stays active.

5. **Double-comment guard in `fix_broken_functions` output** — When `to_comment[i]` is set for a line already starting with `//`, skip it instead of producing `// // func useState(`.

## Subagent Analysis of 37 Failures (June 3, 2026)

### Root Cause Collapse
37 failures collapse to **~8 root-cause files**. Most others fail transitively (they import a root-cause file that fails to parse).

### Three Root Patterns

**Pattern 1 — Dangling braces from partially-commented JS control flow (~10 files)**
`for`, `try`, `while`, `switch` keywords are commented, but their inner braces and nested `if/else` remain active, creating brace mismatch. Example: `DefaultPrepareStackTraceV8.ely` — `// for (...) {` with active `}` that prematurely closes the enclosing function.

**Pattern 2 — Incomplete `let x =` with RHS in comment (~5 files)**
JS `let x = value || default` where `default` is a string/expression that got commented. The `let x =` has no RHS value. Examples: `CheckStringCoercion.ely` line 28-31 (`let type = (...)[Symbol.toStringTag] || (value).constructor.name || // "Object"`), `ReactFlightPropertyAccess.ely` line 4 (`let OMITTED_PROP_ERROR = // 'comment'`).

**Pattern 3 — Active code referencing commented-out declarations (mostly handled)**
JS block declarations get commented, leaving active variable references to undeclared names. `fix_orphaned_vars` post-process pass handles this by collecting variable names from commented `let` declarations and commenting subsequent active lines that reference them. Examples: `ReactNoopUpdateQueue.ely` (`didWarnStateUpdateForUnmountedComponent` declared on line 4 but commented), `ReactBaseClasses.ely` (`deprecatedAPIs` and `fnName` from commented blocks), `ReactForwardRef.ely` (`elementType` from commented object literal), `ReactCacheImpl.ely` (`fnMap` from commented destructure), `ReactTaint.ely` (`TaintRegistryValues` from commented destructure).

### Cascade Dependency
- `DefaultPrepareStackTraceV8.ely` → 3 `.dom-*.ely` files + `DefaultPrepareStackTrace.ely`
- `CheckStringCoercion.ely`, `ReactFlightPropertyAccess.ely` → `ReactJSXElement.ely` → `ReactChildren.ely` → cascade to server/client files
- `ReactNoopUpdateQueue.ely` and `ReactBaseClasses.ely` → `ReactClient.ely` and `index.fb.ely`
- `ReactCacheImpl.ely` → `ReactCacheClient.ely` / `ReactCacheServer.ely` → all `ReactServer.ely` variants
- `ReactForwardRef.ely`, `ReactTaint.ely` → `ReactServer.experimental.ely` variants

### Fix Priority Order
1. DefaultPrepareStackTraceV8 (dangling brace, unblocks 4 files)
2. CheckStringCoercion (incomplete RHS, unblocks cascade tree)
3. ReactFlightPropertyAccess (incomplete RHS)
4. ReactNoopUpdateQueue (commented var decl)
5. ReactBaseClasses (dangling brace + commented vars)
6. ReactCacheImpl (commented var decl, unblocks server files)
7. ReactForwardRef (commented var decl)
8. ReactTaint (commented destructure)

### Patterns That Must CONVERT (Not Comment)

These JS patterns have valid Elysium equivalents and MUST be converted by the porter, not commented out:

| JS Pattern | Elysium Equivalent | Location |
|-----------|-------------------|----------|
| `a || b` | `a || b` (keep as-is — already valid) | `has_regex_or_or` |
| `x += N` | `x = x + N` | `has_compound_assign` |
| `typeof x == "y"` | `"typeof-x" == "y"` | `has_typeof_js` |
| `foo.length` | `foo.length()` | `has_js_length` |
| `let x = {}` | `let x = dict.create()` | `has_empty_object` |
| `!!x` | `not(not(x))` (already handled) | `has_not_garbled` |

The porter MUST never comment these — it must either keep them as-is (if valid) or convert them. The current approach of "pattern matched → comment the line" is wrong. Fix: either split the OR condition into separate convertible vs commentable branches, or add pre-loop conversion passes that rewrite these patterns before the commenting loop runs.

### fix_depth_sweep EOF Handler Fix (June 2026)
- **Problem**: `fix_depth_sweep`'s EOF handler scans backward for lines with unmatched `(` to comment. This catches split-function headers (`func name(\n){` has `(` on one line, `)` on the next).
- **Fix**: Skip `func ` headers in the backward scan. A tagged `continue` prevents them from being commented.
- **Lesson**: Split-function headers with dangling open parens are valid Elysium and must be excluded from EOF paren-balance correction.

### fix_broken_functions cs.contains("func ") Bug (June 2026)
- **Problem**: `fix_broken_functions` used `cs.contains("func ")` to detect commented func headers. This matched English text inside string literals (e.g., `// '...inside of the body of a func component...'`), treating the line as a split-function header and cascading the comment through the next active function.
- **Fix**: Changed to `cs[2..].trim_start().starts_with("func ")` and `cs[2..].trim_start().starts_with("if (")` so `func ` / `if (` must appear at the **start** of commented content, not mid-string.
- **Also**: Removed `active_count > 0` from the condition for commenting already-commented function bodies. SWC path produces valid body code even when the header is commented for runtime patterns like `console.error`. Commenting the whole body just because it has active lines destroys perfectly ported code.
- **Lesson**: `contains("func ")` is too broad — use `starts_with` or look for `func ` at content-start for commented lines. And bodies of already-commented headers from SWC path should not be re-commented just because they have active lines.

### Batch Port Status (June 4, 2026) — Fixed 28/30 commented functions
- **Status**: Active: 138 functions | Commented: 2 functions (down from 30!)
- **Root causes fixed:**
  1. **`fix_broken_functions` over-flagging**: Had `Object.` blanket check, narrowed to only truly unportable patterns (`Object.defineProperty`, `Object.getOwnPropertyDescriptor`, `Object.setPrototypeOf`, `AggregateError`, `new WeakMap/Map/Set/...`)
  2. **Main loop `has_object_dot`**: Same blanket check, narrowed to match `fix_broken_functions`'s specific patterns
  3. **`convert_object_literals` greedy brace scan**: Was scanning past `}` into subsequent `func` declarations — added guard to stop at `func [...] {` lines
  4. **`fix_depth_sweep` backward sweep**: Was commenting `func` headers as brace-balance fix — added guard to skip `func` lines
- **Remaining 2 commented**: `ReactLazy.ely` — `lazyInitializer` and `lazy` have garbled SWC output from Flow generics (`<T>`, `Payload<T>`) that TS-mode SWC can't parse
- All 3 lib tests pass

### Exception Runtime with Stack Trace (June 4, 2026)
- Created `extensions/exception/` with `exception.ely` extension definition linking to `runtime/exception.c`
- **C runtime** (`extensions/exception/runtime/exception.c`):
  - `Exception` struct with `message` and `stackTrace` fields (both heap-allocated)
  - `__exception_create(msg)` — creates Exception, captures stack trace via `backtrace()` / `backtrace_symbols()` from `<execinfo.h>`
  - `__exception_message(ex)`, `__exception_stackTrace(ex)` — field accessors
  - `__exception_free(ex)`, `__exception_print(ex)` — cleanup and diagnostic printing
  - Max 64 stack frames, allocated string per exception
- **JS runtime** (`npm-package/runtime/exception.js`):
  - `Exception` class with `message` and `stackTrace` properties
  - `createException(message, opts)` — factory function
  - Uses `Error.captureStackTrace` on V8, falls back to `new Error().stack` parsing
  - Configurable `stackTraceLimit` (default 10, matches `Error.stackTraceLimit`)
  - `getMessage(ex)`, `getStackTrace(ex)`, `printException(ex)` accessors
  - Exported via `require('elysium-lang').Exception` and individual functions
- **Porter changes** (`core/src/epm/port_js.rs`):
  - `apply_inline_conversions`: `new Error(` commented lines now show `new Exception(` for readability
  - `Error.` patterns (stackTraceLimit, prepareStackTrace) stay commented (JS-only semantics)
  - `throw Error(` stays commented (Elysium has try/catch but no throw keyword)
- **Desugaring cleanup**: Removed `Error` → `__error_` from desugaring prefix (handled at porter level)
- **Deleted** obsolete `extensions/error/` extension
- All 226 tests pass

### Built-in Keyword `seal` (June 4-5, 2026)
- **Purpose**: Replaces `Object.freeze(obj)` from JavaScript in Elysium-style syntax: `seal obj`
- **Compiler pipeline** (follows `wait` keyword pattern end-to-end):
  1. **Lexer**: Added `#[token("seal")] Seal` variant
  2. **AST**: Added `Seal` struct (with `value: Box<Node<Expr>>`) and `Stmt::Seal` variant
  3. **Parser**: `parse_seal_stmt` function + dispatch + `token_eq` + identifier fallback
  4. **Desugar**: Pass-through
  5. **Type Checker**: Checks inner expression, returns `Type::Nil`
  6. **HIR**: `HirStmt::Seal(HirExpr, u32)` with AST→HIR lowering
  7. **Ownership**: Pass-through
  8. **Linter**: Pass-through
  9. **MIR**: `MirStmt::Seal { value: Box<MirValue>, dbg_line: u32 }` with HIR→MIR lowering
  10. **C Codegen** (June 5 fix): `emit_seal_stmt` is now a **silent no-op** — dicts are string-handle based in C backend, no property graph to freeze. Previously was a `printf` stub.
  11. **JS Runtime** (June 5 fix): Added `dict.seal(handle)` that calls `Object.freeze()` on the underlying JS store, plus `seal` export in `runtime/index.js`
  12. **Codegen tools**: Pass-through
  13. **Highlighter**: `Token::Seal` as `SpanKind::Keyword`
- **Porter**: `apply_inline_conversions` converts `Object.freeze(x)` → `seal x`
  - Simple string-based: finds `Object.freeze(`, extracts arg up to matching `)`, rewrites as `seal <arg>`
  - Runs before `has_object_dot` check, so freeze lines won't be incorrectly commented
- **Cleanup**: Removed `Object.seal` from `extensions/jsobject/jsobject.ely` and updated comments in `jsobject.c`
- **C codegen** for `seal` uses `_value` and `_builder` prefix (no unused var warnings)
- All 229 tests pass (226 `--lib` + 3 runtime UI tests)

### Documentation Updates & Batch Port (June 4, 2026)

### Documentation Updates & Batch Port (June 4, 2026)
- **SYNTAX.md**: Added `Exception` type documentation (create, `.message`, `.stackTrace`) in §7.2; added `seal` keyword with examples in §10.4; both in quick reference table
- **guide/index.html**: Added `Exception` type section with code examples under Error Handling; added `seal` statement under Schedule & Wait; added both to TOC and quick reference
- **std/index.html**: Added `Exception` section with API signatures and code example; added to TOC
- **Batch port** (`port-all-react.sh`): **78/78 passed (100%)**, 0 failures — **138 active funcs**, 2 commented (was 70/113)
|- **Auto-review reporting**: `port_js_file()` now calls `generate_review_report()` after writing output, which scans ported code for commented functions, commented `throw` statements, commented `for`/`while` loops, `Object.defineProperty`, `.prototype`, `this.`, and `export type/interface` patterns. Each file gets a `📋 Manual review needed` section with line-numbered reasons.
|- **Remaining 2 commented functions**: `disabledLog()` and `disableLogs()` in `ConsolePatchingDev.ely` — these interact with `Object.defineProperties()` on the global `console` object, which has no Elysium equivalent.
- `Object.freeze()` → `seal` verified working across all React files


### Generic Type Parameters (Added June 5, 2026)
|- **Elysium compiler now supports generic type parameters** on functions: `func name<T>(x: T) -> T`
|- **Full pipeline changes** (9 files):
  1. **AST** (`ast.rs`): Added `type_params: Vec<String>` field to `Function` struct
  2. **Parser** (`parser.rs`): `parse_func_def`, `parse_async_func_def` now parse `<T, U>` after function name via new `parse_type_params()` helper; all `Function` construction sites (synthetic `main`, `init` constructor) pass `type_params: Vec::new()`
  3. **HIR** (`hir.rs`): Added `type_params` to `HirFunction`; lowering propagates from AST
  4. **MIR** (`mir.rs`): Added `type_params` to `MirFunction`; lowering propagates from HIR; test construction updated
  5. **Codegen**: `type_params` field passes through silently (C/LLVM IR doesn't support generics)
  6. **Porter** (`port_js.rs`, 3 fixes):
     - `strip_flow_generics`: Now keeps simple `<T>` after function names; only strips bounded Flow generics `<T: Bound>`
     - `strip_generic_type_params`: Changed from active stripping to no-op (Elysium supports generics natively)
     - `emit_fn_decl`: SWC AST path now emits `f.function.type_params` as `<T, U>` in output
|- **Porter output**: `function identity<T>(x: T)` `func identity<T>(x: T)` (generic preserved)
|- **Syntax**: `func identity<T>(x: T) -> T { x }` -- documented in SYNTAX.md S5.4
|- **Limitation**: Type checker recognizes generic parameters as named types but monomorphization (instantiation with concrete types) is not yet implemented. `type_params` is informational/preserved at the source level.
|- **Example**: `core/examples/generic.ely`
|- **Verified**: All 245 tests pass; `cargo run -- check core/examples/generic.ely` passes; porter correctly emits `<T>` in output

### Unique C Runtime (Added June 5, 2026)
|- **Unique now has a full C runtime** (was just a `printf` stub):
  - Created `extensions/unique/runtime/unique.c` — provides `__unique_create_nil()` and `__unique_create(desc)` that return string handles (e.g. `"unique_1"`, `"unique_2:myKey"`)
  - Created `extensions/unique/unique.ely` extension manifest listing C runtime functions
  - Registered `extensions/unique` in `elysium.json`
  - Updated `emit_unique_call` in `codegen.rs` to call the C runtime functions directly (same pattern as Set C runtime)
  - Updated JS runtime (`npm-package/runtime/unique.js`) to return string handles instead of objects (matching C runtime output format)
  - Updated `SYNTAX.md` to note C runtime support instead of "stub message"
|- **Pattern**: Same as Set/Exception — extension with `runtime: { other: "./runtime/unique.c" }`, LLVM codegen calls the C functions directly with `get_or_add_function`
|- **Verified**: All 268 tests pass; `cargo run -- check core/examples/unique.ely` passes

## Reactive Field Hooks & Computed Properties (Design Capture, June 5, 2026)

### Design Principles
- **before/after set** separates *validation/observation* from *computed properties*
- Reads like English: "Before setting age, validate. After setting age, react."
- An LLM can infer semantics immediately from the syntax

### Reactive Field Hooks

```elysium
var age = 18

before set age(value) {
    bc value >= 0, "Age cannot be negative"
}

after set age(value) {
    log("Age changed to ", value)
}
```

Shorthand:
```elysium
before set age(value) =>
    bc value >= 0, "Age cannot be negative"
```

### Computed Properties

```elysium
class User {
    var firstName
    var lastName

    property fullName {
        get -> firstName + " " + lastName

        set(value) {
            let parts = value.split(" ")
            firstName = parts[0]
            lastName = parts[1]
        }
    }
}
```

The `get -> expr` syntax fits perfectly with Elysium's existing `(x) -> x * x` and `func add(a, b) -> Int { a + b }`.

### Improvement: Attach Hooks Directly to Fields

```elysium
var age = 18 {
    before set(value) {
        bc value >= 0, "Age cannot be negative"
    }

    after set(value) {
        log("Age changed to ", value)
    }
}
```

Keeps everything about `age` in one place — scales better with many properties.

### Getter Hooks

```elysium
before get fullName {
    log("Reading full name")
}

after get fullName(value) {
    log("Returned ", value)
}
```

Useful for caching, lazy loading, telemetry. Gives the complete property lifecycle:

| before get | after get | before set | after set |

### Formalized `property` Block

```elysium
property fullName {
    get -> firstName + " " + lastName

    before set(value) {
        bc value != ""
    }

    set(value) { ... }

    after set(value) { ... }
}
```

Everything related to `fullName` lives in one place — human-readable and LLM-friendly.

### Status
- **Not yet implemented** — design capture for future implementation

### Wrongfully-Commented Code in React Port (June 5, 2026)
- **Analysis**: 78 .ely files compared against JS sources; **1,353 lines of functional code wrongfully commented across 57 files**
- **Pattern A** (`window.` at start): 0 occurrences — Elysium port correctly handles `window.*` references
- **Pattern B** (`process.` at start): 1 occurrence — `shared/reportGlobalError.ely:34` (`process.emit(...)`)
- **Pattern C** (quoted strings → comments): **163 occurrences across 21 files** — error message strings, function call string arguments, and string concatenation lines were left as `//` comments. Heaviest files: `ReactPerformanceTrackProperties.ely` (24 lines), `ReactJSXElement.ely` (20), `ReactAct.ely` (18), `CheckStringCoercion.ely` (15)
- **Pattern D** (for/while loops garbled): **27 occurrences across 8 files** — loops commented out with merged text artifacts (`lengti = i + 1` from `length; i++` → `lengti = i + 1`). Affected files: `ReactSerializationErrors.ely` (6 loops), `ReactPerformanceTrackProperties.ely` (5), `ReactJSXElement.ely` (5), `ReactComponentStackFrame.ely` (5), `ReactChildren.ely` (1), `ReactCacheImpl.ely` (1), `ReactAct.ely` (1)
- **Pattern E** (other structural code): **1,162 occurrences across 56 files** — commented-out assignments, braces, function declarations, control flow, imports. Top files: `ReactPerformanceTrackProperties.ely` (206), `ReactJSXElement.ely` (130), `ReactSerializationErrors.ely` (128), `ReactComponentStackFrame.ely` (112), `ReactChildren.ely` (91)
- **Most impactful to fix first**: Pattern C (broken error messages = user-facing regressions) and Pattern D (broken loops = logic regressions)
