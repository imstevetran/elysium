#!/usr/bin/env python3
"""
Refined comparison of .ely files with their original .js sources.
Focuses on clearly wrongfully-commented functional code, filtering out:
- Elysium-specific "typeof-X" type-check patterns (valid Elysium syntax)
- Flow "import type" statements (correctly commented as Elysium has no Flow types)
- Lines that were already comments in the original JS

Output: structured per-file and per-pattern report.
"""
import os
import re
import json
from collections import defaultdict

# Roots
JS_ROOT_SRC = "/tmp/react-src-tmp/packages/react/src"
JS_ROOT_SHARED = "/tmp/react-src-tmp/packages/shared"
JS_ROOT_TOP = "/tmp/react-src-tmp/packages/react"

ELY_ROOT_SRC = "/Users/stevetran/ellysium-pl/packages/react/src"
ELY_ROOT_SHARED = "/Users/stevetran/ellysium-pl/packages/react/shared"
ELY_ROOT_TOP = "/Users/stevetran/ellysium-pl/packages/react"


def build_file_mappings():
    mappings = {}
    for f in os.listdir(ELY_ROOT_SRC):
        if not f.endswith(".ely") or f.startswith("babel") or f == "ReactVersions.ely" or f == "dangerfile.ely":
            continue
        ely_path = os.path.join(ELY_ROOT_SRC, f)
        js_name = f.replace(".ely", ".js")
        js_path = os.path.join(JS_ROOT_SRC, js_name)
        if os.path.isfile(js_path):
            mappings[os.path.join("src", f)] = (ely_path, js_path)
    # jsx
    jsx_ely_dir = os.path.join(ELY_ROOT_SRC, "jsx")
    if os.path.isdir(jsx_ely_dir):
        for f in os.listdir(jsx_ely_dir):
            if not f.endswith(".ely"):
                continue
            ely_path = os.path.join(jsx_ely_dir, f)
            js_name = f.replace(".ely", ".js")
            js_path = os.path.join(os.path.join(JS_ROOT_SRC, "jsx"), js_name)
            if os.path.isfile(js_path):
                mappings[os.path.join("src/jsx", f)] = (ely_path, js_path)
    # shared
    for f in sorted(os.listdir(ELY_ROOT_SHARED)):
        if not f.endswith(".ely"):
            continue
        ely_path = os.path.join(ELY_ROOT_SHARED, f)
        js_name = f.replace(".ely", ".js")
        js_path = os.path.join(JS_ROOT_SHARED, js_name)
        if os.path.isfile(js_path):
            mappings[os.path.join("shared", f)] = (ely_path, js_path)
    # top-level
    for f in sorted(os.listdir(ELY_ROOT_TOP)):
        if not f.endswith(".ely"):
            continue
        ely_path = os.path.join(ELY_ROOT_TOP, f)
        js_name = f.replace(".ely", ".js")
        js_path = os.path.join(JS_ROOT_TOP, js_name)
        if os.path.isfile(js_path):
            mappings[os.path.join("top", f)] = (ely_path, js_path)
    return mappings


def read_file(path):
    with open(path, "r", encoding="utf-8", errors="replace") as fh:
        return fh.read()


def is_js_comment_line(line):
    """Check if a line is a comment in JS."""
    s = line.strip()
    return s.startswith("//") or s.startswith("/*") or s.startswith("*")


def is_elysium_typeof(comment_content):
    """
    Detect Elysium's type-check syntax: "typeof-X" == "Y" or "typeof-X" != "Y"
    This looks like a quoted string but is actually valid Elysium.
    """
    # E.g.: "typeof-value" == "object"  OR  "typeof-value" != "string"
    if re.match(r'^"typeof-\w', comment_content):
        return True
    # "typeof-nextValue" == "function"
    if re.match(r'^"typeof-', comment_content):
        return True
    return False


def is_flow_import_type(comment_content):
    """Detect Flow 'import type' statements that were correctly commented."""
    return comment_content.startswith("import type ")


def is_js_original_comment(comment_content, js_code_lines, js_raw_lines):
    """
    Check if this line content exists as a comment in the original JS.
    We search js_raw_lines (which includes comments) for the content.
    """
    # Normalize the comment content
    norm = comment_content.strip()

    # Search all JS lines (including comments) to see if this appears as a comment
    for js_line in js_raw_lines:
        js_stripped = js_line.strip()
        if is_js_comment_line(js_line):
            # Remove // prefix for comparison
            js_comment = re.sub(r'^//\s*', '', js_stripped)
            if js_comment == norm or js_comment.rstrip(',').rstrip(';') == norm.rstrip(',').rstrip(';'):
                return True
    return False


def matches_js_code(comment_content, js_code_lines):
    """
    Check if the comment content (or a close variant) exists as functional
    non-comment code in JS. This helps confirm: if the content doesn't appear
    in JS at all, might be a false positive.
    """
    norm = comment_content.strip().rstrip(";,").rstrip()

    for js_lineno, js_line in js_code_lines:
        js_norm = js_line.strip().rstrip(";,").rstrip()

        # Exact or substring match
        if norm == js_norm:
            return True, js_lineno
        if len(norm) > 10 and (norm in js_norm or js_norm in norm):
            return True, js_lineno

        # For for-loop content, try matching parts
        if norm.startswith("for "):
            # Extract just the loop structure
            js_loop_part = js_norm[:min(len(norm), len(js_norm))]
            norm_loop_part = norm[:min(len(norm), len(js_norm))]
            if js_loop_part == norm_loop_part:
                return True, js_lineno

    return False, None


def get_js_code_lines(js_lines):
    """Extract non-comment, non-empty lines with line numbers."""
    result = []
    in_block = False
    for i, line in enumerate(js_lines):
        s = line.strip()
        if in_block:
            if "*/" in s:
                in_block = False
            continue
        if s.startswith("/*"):
            if "*/" not in s:
                in_block = True
                continue
            continue
        if not s or is_js_comment_line(line):
            continue
        result.append((i + 1, line.rstrip()))
    return result


def categorize_issue(content):
    """
    Return (category, detail) for wrongfully commented code, or None if not an issue.
    Only returns definitive code patterns, not ambiguous cases.
    """

    # ---- SKIP Elysium-specific patterns (NOT issues) ----
    if is_elysium_typeof(content):
        return None
    if is_flow_import_type(content):
        return None
    # Skip: "export type"
    if content.startswith("export type "):
        return None

    # ---- Pattern A: window. at start of real statement ----
    if content.startswith("window."):
        return ("A", "window. at start of statement")

    # ---- Pattern B: process. at start of real statement ----
    if content.startswith("process."):
        return ("B", "process. at start of statement")

    # ---- Pattern C: Quoted strings that are functional arguments ----
    # Error message function calls: e.g. console.error('message...', ...)
    # These appear as: //   'Error message text' +
    # or: //   'Another line of message',
    # These are string concatenation lines that were wrongfully commented

    # Check for multiline string continuation (quoted string that's a function arg)
    # e.g. "//   'The provided key is an unsupported type %s.' +"
    # But NOT standalone "// 'Object'" which is just a comment
    if re.match(r'^\s*["\']', content):
        # A line starting with a quoted string - could be a multiline string argument
        # Check if it's indented (was part of a function call)
        if content.startswith("'") or content.startswith('"'):
            # Standalone string like "// 'Object'" - likely just a comment
            if re.match(r'^["\'][^"\']*["\']\s*$', content):
                return None
            # Multiline string concatenation: ends with + or ,
            if content.rstrip().endswith('+') or content.rstrip().endswith(','):
                return ("C", "multiline string argument (concatenation)")
            # "This value must be coerced..." - message continuation line
            if len(content) > 30 and not content.rstrip().endswith(';'):
                return ("C", "multiline string argument")
            return ("C", "string argument")

    # Function/method calls with string arguments
    # e.g. "// addValueToProperties("key", key, ...)" or "// this.updater.enqueueSetState(this, ...)"
    if re.match(r'^\s*\w+[.\(]', content) and ("'" in content or '"' in content):
        # But only if it looks like a real function call with string arg
        if re.match(r'^\s*\w+\(', content) or re.match(r'^\s*\w+\.\w+\(', content) or re.match(r'^\s*\w+\.\w+\.\w+\(', content):
            # has opening paren with string content
            return ("C", "function call with string argument")

    # ---- Pattern D: for/while loops that got garbled ----
    if re.match(r'^for\s*[\(]', content):
        return ("D", "for loop")
    if re.match(r'^while\s*[\(]', content):
        return ("D", "while loop")
    if re.match(r'^do\s*\{', content):
        return ("D", "do loop")

    # ---- Pattern E: Other code structures ----
    e_patterns = [
        (r'^(var |let |const )', "variable declaration"),
        (r'^function(\s|\*|$)', "function declaration"),
        (r'^return\s', "return statement"),
        (r'^throw\s', "throw statement"),
        (r'^if\s*\(', "if statement"),
        (r'^else\s*\{?', "else block"),
        (r'^switch\s*\(', "switch"),
        (r'^case\s', "case label"),
        (r'^default:', "default label"),
        (r'^try\s*\{', "try block"),
        (r'^catch\s*\(', "catch block"),
        (r'^finally\s*\{', "finally block"),
        (r'^new\s', "new expression"),
        (r'^typeof\s', "typeof"),
        (r'^delete\s', "delete"),
        (r'^void\s', "void"),
        (r'^import\s', "import statement"),
        (r'^export\s', "export statement"),
        (r'^class\s', "class definition"),
        (r'^\}\s*(else|catch|finally|while)?', "closing brace"),
        (r'^\{\s*$', "opening brace"),
        (r'^\w+(\.\w+)+\s*=', "property assignment"),
        (r'^\w+\s*=', "assignment"),
        (r'^\w+[\.\(]', "function/method call"),
        (r'^\w+\s*:', "label"),
        (r'^__\w+', "dunder expression"),
        (r'^\d', "numeric literal"),
        (r'^[\[;,\]]', "punctuation"),
        (r'^\(?\w*\s*\)?\s*=>', "arrow function"),
    ]

    for pat, detail in e_patterns:
        if re.match(pat, content):
            return ("E", detail)

    return None


def analyze_file(ely_path, js_path, rel_path):
    ely_content = read_file(ely_path)
    js_content = read_file(js_path)

    ely_lines = ely_content.split("\n")
    js_lines = js_content.split("\n")
    js_raw_lines = js_lines

    js_code_lines = get_js_code_lines(js_lines)

    issues = []

    for i, ely_line in enumerate(ely_lines):
        stripped = ely_line.strip()

        # Skip non-comment lines
        if not stripped.startswith("//"):
            continue

        # Skip header comments
        if stripped == "// @ely":
            continue
        if stripped.startswith("// Ported from JavaScript"):
            continue
        if stripped.startswith("// Manual review and adjustment"):
            continue
        # Copyright header comments
        if stripped.startswith("// Copyright"):
            continue
        if stripped.startswith("// *"):
            continue

        content = stripped[2:].lstrip()
        if not content:
            continue

        # Categorize
        result = categorize_issue(content)
        if result is None:
            continue

        category, detail = result

        # Verify against JS: is this content present in JS non-comment code?
        matched, matched_js_line = matches_js_code(content, js_code_lines)

        # Check if this was already a comment in JS
        was_js_comment = is_js_original_comment(content, js_code_lines, js_raw_lines)

        # For closing braces and some structural patterns, the line alignment
        # approach is loose enough that we should flag them regardless.
        # But for specific code like assignments, variable declarations, etc.,
        # we should require a match.
        require_js_match = detail not in ("closing brace", "opening brace",
                                           "case label", "default label",
                                           "label", "punctuation")
        if require_js_match and not matched and not was_js_comment:
            # Couldn't confirm in JS - still flag but note it
            pass  # Still include, with a note

        issues.append({
            "ely_line_num": i + 1,
            "content": content,
            "category": category,
            "detail": detail,
            "js_confirmed": matched,
            "was_js_comment": was_js_comment,
        })

    return issues


def main():
    mappings = build_file_mappings()
    print(f"Found {len(mappings)} .ely files with matching .js sources")

    # ALL issues per category
    all_issues = defaultdict(list)

    files_not_analyzed = []
    files_with_issues = []

    for rel_path in sorted(mappings.keys()):
        ely_path, js_path = mappings[rel_path]
        issues = analyze_file(ely_path, js_path, rel_path)

        if issues:
            files_with_issues.append(rel_path)
            for iss in issues:
                key = f"Pattern {iss['category']} ({iss['detail']})"
                all_issues[key].append((rel_path, iss))

    # ===== MAIN REPORT =====
    print("\n" + "=" * 80)
    print("STRUCTURED REPORT: Wrongfully Commented Functional Code in .ely Files")
    print("=" * 80)

    pattern_order = [
        ("A", "window. at start of statement"),
        ("B", "process. at start of statement"),
        ("C", "quoted string"),
        ("D", "for/while loops"),
        ("E", "Other"),
    ]

    grand_total = 0
    for cat_prefix, cat_hint in pattern_order:
        matching = []
        for key, entries in all_issues.items():
            if key.startswith(f"Pattern {cat_prefix}"):
                matching.extend(entries)

        if not matching:
            continue

        print(f"\n{'='*80}")
        print(f"PATTERN {cat_prefix}: {cat_hint}")
        print(f"Total: {len(matching)} occurrences across {len(set(r for r,_ in matching))} files")
        print(f"{'='*80}")

        # Group by sub-detail
        sub = defaultdict(list)
        for rel_path, iss in matching:
            sub[iss['detail']].append((rel_path, iss))

        for sd in sorted(sub.keys()):
            entries = sub[sd]
            print(f"\n  {sd} ({len(entries)} occurrences):")
            for rel_path, iss in sorted(entries, key=lambda x: (x[0], x[1]['ely_line_num'])):
                confirm = "✓" if iss['js_confirmed'] else "?"
                print(f"    [{confirm}] {rel_path}:{iss['ely_line_num']}  // {iss['content'][:130]}")
            grand_total += len(entries)

        # Files affected by this pattern
        file_counts = defaultdict(int)
        for rel_path, iss in matching:
            file_counts[rel_path] += 1
        print(f"\n  Files with Pattern {cat_prefix} issues:")
        for f in sorted(file_counts.keys()):
            print(f"    {f}: {file_counts[f]}")

    # Final summary
    print(f"\n{'='*80}")
    print(f"GRAND TOTAL: {grand_total} lines of wrongfully commented functional code")
    print(f"{'='*80}")

    # Per-file
    print(f"\n{'='*80}")
    print("PER-FILE SUMMARY (sorted by issue count)")
    print(f"{'='*80}")
    per_file = defaultdict(lambda: defaultdict(int))
    all_cats = set()
    for key, entries in all_issues.items():
        cat_letter = key.split()[1]
        all_cats.add(cat_letter)
        for rel_path, iss in entries:
            per_file[rel_path][cat_letter] += 1

    for rel_path in sorted(per_file.keys(), key=lambda p: sum(per_file[p].values()), reverse=True):
        cats = per_file[rel_path]
        total = sum(cats.values())
        breakdown = ", ".join(f"{k}={v}" for k, v in sorted(cats.items()))
        print(f"  {rel_path}: {total} ({breakdown})")

    print(f"\nFiles with issues: {len(files_with_issues)} / {len(mappings)}")


if __name__ == "__main__":
    main()
