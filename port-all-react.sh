#!/bin/bash
# Bulk-port all React JS files to Elysium .ely

set -e

ELYSIUM="./target/debug/elysium"
SRC_DIR="/tmp/react-src-tmp/packages/react"
OUT_DIR="/Users/stevetran/ellysium-pl/packages/react"
SHARED_SRC_DIR="/tmp/react-src-tmp/packages/shared"
SHARED_OUT_DIR="/Users/stevetran/ellysium-pl/packages/react/shared"

echo "=== Porting all React JS files ==="
echo "Source: $SRC_DIR"
echo "Output: $OUT_DIR"
echo ""

pass=0
fail=0
skipped=0

for jsfile in $(find "$SRC_DIR" -name "*.js" ! -path "*/__tests__/*" ! -name "*.d.ts" ! -name "*.d.js" | sort); do
    # Determine relative path
    rel="${jsfile#$SRC_DIR/}"
    # Replace .js with .ely
    elyfile="${rel%.js}.ely"
    outpath="$OUT_DIR/$elyfile"

    mkdir -p "$(dirname "$outpath")"

    if $ELYSIUM port-js "$jsfile" -o "$outpath" 2>/dev/null; then
        echo "✓ $rel → $elyfile"
        pass=$((pass + 1))
    else
        echo "✗ $rel → FAILED"
        fail=$((fail + 1))
    fi
done

# Also port shared utility files
echo ""
echo "=== Porting shared utility files ==="
for jsfile in $(find "$SHARED_SRC_DIR" -name "*.js" ! -path "*/__tests__/*" ! -path "*/forks/*" ! -name "*.d.ts" | sort); do
    rel="${jsfile#$SHARED_SRC_DIR/}"
    elyfile="${rel%.js}.ely"
    outpath="$SHARED_OUT_DIR/$elyfile"

    mkdir -p "$(dirname "$outpath")"

    if $ELYSIUM port-js "$jsfile" -o "$outpath" 2>/dev/null; then
        echo "✓ shared/$rel → shared/$elyfile"
        pass=$((pass + 1))
    else
        echo "✗ shared/$rel → FAILED"
        fail=$((fail + 1))
    fi
done

echo ""
echo "=== Summary ==="
echo "Pass: $pass | Fail: $fail | Skipped: $skipped"
echo ""

# Also count functions
echo "=== Function counts ==="
active=$(grep -r "^func " "$OUT_DIR" --include="*.ely" -c | awk -F: '{sum+=$2} END {print sum}')
commented=$(grep -r "^// func " "$OUT_DIR" --include="*.ely" -c | awk -F: '{sum+=$2} END {print sum}')
echo "Active func: $active | Commented func: $commented"
