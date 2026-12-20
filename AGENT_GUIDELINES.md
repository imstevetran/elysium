# Agent Guidelines & Dev Log

## Key Fixes to port_js.rs

### fix_js_switch - Nested Switch Handling
- **Problem**: `case_brace_depth` double-counted case braces since body collector consumed the matching `}` but outer loop also counted the `{`.
- **Fix**: `case_brace_depth -= opens` after each case body collection to compensate. Body collector skips past the `}` (j+1) and depth is manually corrected.
- **Switch detection**: Second pass `fix_js_switch` call skips already-converted Elysium switches by checking `!lines.iter().skip(i+1).take(10).any(|l| l.trim().contains(" then {"))`.
- **Fallthrough cases**: Cases like `case "bigint":` followed by `case "string":` (no body) are handled by not emitting a `then { }` for them - they just fall through naturally.

### convert_not_operator - Space After `not()`
- **Fix**: `format!("not({}) {}", negated, rest)` — added space between `)` and the remainder operator.

### Has_object_literal_parens - False Positive
- **Problem**: `})` was incorrectly flagged as object literal bare parens.
- **Fix**: Only match `stripped.starts_with("({") || stripped == "({"` — not `})`.

### add_func_to_methods - Method Shorthand False Positives
- Excluded lines containing `func (`, `func(`, `function(`, `function (`, starting with `switch `, or containing `, () {`.

### clean_func_params - Strip Extra Whitespace in Func Params
- After type assertions are removed, params can have leading spaces like `func foo(   a,   b,   c )`.
- Normalizes by collapsing multiple consecutive spaces inside parens.

### fix_dangling_operator_chain - FlowFixMe Comments
- `&&`/`||` chain detection looks past intermediate comment lines (like `$FlowFixMe`).

### Return Type Annotation Stripper - `=>` Arrow Function Collision
- **Problem**: The Flow return type annotation stripper (removes `): Type {` → `) {`) was also consuming `=>` from arrow function syntax like `(error) => {`, producing `(error) {`.
- **Fix**: Skip lines containing `=>` (arrow function syntax) before attempting return type stripping.

### Method Shorthand Detection - `(`-Prefix False Positive
- **Problem**: After return type stripper consumed `=>`, lines like `(error) {` matched the method shorthand pattern and got converted to `func (error) {`.
- **Fix**: Exclude lines starting with `(` from method shorthand detection, since these are arrow function params/callbacks, not method definitions.

### has_in_operator - False Positive from Inline Comments
- **Problem**: `let subtreeCount = 0; // Count of children found in the current subtree.` had ` in ` inside the `//` inline comment, causing `has_in_operator` to match and comment the entire `let` declaration. This then cascaded via `fix_orphaned_vars` to comment all `subtreeCount` references.
- **Fix**: Strip inline `//` comments from the line before checking for ` in `, so only the actual code (before `//`) is tested.

### default: Body Collection in fix_js_switch
- **Problem**: The `default:` body collector used an indent-based heuristic (`bj_indent.len() <= body_indent.len()`) that could break prematurely when encountering `}` at the same indent level (e.g., closing an if/else block inside the default body).
- **Fix**: Replaced with proper brace depth tracking, matching the approach used by the `case` handler. Also fixed `i = j + 1` to `i = j` to prevent skipping the outer switch's closing `}`.

### fix_dangling_plus - False Positive on `++`/`--`
- **Problem**: `n++` line ended with `+` and the next line was a comment (`// Don't return anything`), so `fix_dangling_plus` incorrectly flagged it as a dangling string concatenation continuation.
- **Fix**: Exclude lines ending with `++` or `--` from the `dangling_plus` check, both in the main loop and in the `fix_dangling_plus` post-processing function.

### fix_depth_sweep - `=> {` Lines Being Commented as Unbalanced Openers
- **Problem**: In the EOF (reverse scan) handler, `mapChildren(children, () => {` has opens_b=1 > closes_b=0 but doesn't match `ends_with(") {")` (it ends with `=> {`), so it gets flagged as an unbalanced `{` opener and commented. This causes the entire `countChildren` function body to be commented.
- **Fix**: Added `cs.ends_with("=> {")` to the `is_balanced_opener` check in the reverse scan. Also added `cs.contains(") => {")` to the forward-scan protection list.

## Common Issues in Elysium Porting

1. **Flow @types**: Text-fallback path (SWC fails on Flow syntax). Post-process step removes type annotations.
2. **for loops**: Text-fallback can produce `for (let i = 0; ...)` which stays raw. Convert to `for i in ...` after fundamental-type conversion.
3. **arrow functions**: `() => {` → `() {` via `convert_anon_func_to_lambda`.
4. **throw Error**: `throw new Error(...)` or `throw Error(...)` → `throw exception.create(...)` via loop in `apply_inline_conversions`.
5. **switch/case**: `switch(x) { case y: body; break; default: body; }` → `switch x { case y then { body } else { body } }` via `fix_js_switch`.
6. **template literals**: `` `text ${expr} text` `` → string concatenation with escaped quotes via `convert_template_literal`.
7. **ternary operators**: Multi-line ternaries converted to `if ... then ... else` via `fix_multiline_ternary`.
8. **! negation**: `!x` → `not(x)` via `convert_not_operator`. Complex conditions like `if (!a || b)` → `if (not(a) || b)`.

## Porter Issues Found by the Safety Checks (Phase 5)

The stricter type checker rejects some ported code. Fix these in `port_js.rs`, not by loosening the checker.

1. **Multi-line Flow union types lose the initializer.** `let x: | "off" | "all" = "off"` spread over several lines is ported as `let x` followed by commented-out type lines, so the `= "off"` value is lost. The checker now reports `can't work out the type of x`. Seen in `packages/react/shared/ReactFeatureFlags*.ely` (`eprh_enableExhaustiveEffectDependenciesCompilerLint`).
2. **JavaScript `let` becomes Elysium `let`, but JavaScript `let` can change.** Port JavaScript `let` as `var` when it's reassigned, and JavaScript `const` as `let`. Seen in `packages/react/shared/formatProdErrorMessage.ely` (`url`).
3. **JavaScript `a || "default"` is a value, not a condition.** In Elysium `||` / `or` only take Bools. Port it with the default operator `a ?? "default"` once it exists (planned with code generation), or as `if a != nil then a else "default"`. Seen in `packages/react/shared/DefaultPrepareStackTrace*.ely`.
4. **JavaScript truthiness (`if (x)`, `!x` on non-Bools) needs an explicit comparison:** `x != nil`, `x != 0`, `x != ""`, `xs.length > 0`.
5. **JavaScript `switch` without `default` must get an `else`** (Elysium requires every case to be handled).
6. **Functions that throw must be marked `throws`** (`func f(x) throws { ... }`), and their callers must handle the error with try/catch or be `throws` too.
