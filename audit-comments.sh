#!/usr/bin/env bash
# Audit .ely file comments against original .js files
# Runs the Python audit script and saves output to /tmp/comment_audit_report.txt

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PY_SCRIPT="/tmp/audit_comments.py"

echo "Running comment audit..."
python3 "$PY_SCRIPT"
echo ""
echo "Done. Report: /tmp/comment_audit_report.txt"
