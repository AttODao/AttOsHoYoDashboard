#!/usr/bin/env bash
# Layer A + Layer B visual regression & contact-sheet runner for AttOsHoYoDashboard.
# Must run on attodesk via `heavy run -- devenv shell -- bash dashboard-ui/tests/visual-check.sh ...`.
# Refuses local execution on the 8 GiB hermes container.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: dashboard-ui/tests/visual-check.sh [options]

Options:
  --out-dir <dir>           Output directory (default: target/visual-check)
  --baseline <dir>          Baseline PNG directory for `magick compare` diff + changed-contact-sheet.png
  --skip-build              Skip `dx build` if BUILD_DIR or release public/index.html already exists
  --normal-motion           Pass --normal-motion to browser.mjs (default: reduced motion)
  --sanity-threshold <num>  Minimum image std_dev to consider non-blank (default: 0.005)
  --rmse-threshold <num>    Normalized RMSE threshold to classify a screen as changed (default: 0.002)
  -h, --help                Show this help

Environment:
  BUILD_DIR                 Pre-built Dioxus web public/ directory
  MAGICK_BIN                Override ImageMagick `magick` binary
EOF
}

require_attodesk() {
  local h
  h="$(hostname -s 2>/dev/null || hostname)"
  if [ "${GUI_TEST_ALLOW_NON_ATTODESK:-0}" != "1" ] && [ "$h" != "attodesk" ]; then
    echo "ERROR: visual-check.sh must run on attodesk via 'heavy run -- devenv shell -- bash dashboard-ui/tests/visual-check.sh' (current host: $h)." >&2
    exit 2
  fi
}

run_magick() {
  if [ -n "${MAGICK_BIN:-}" ]; then
    "$MAGICK_BIN" "$@"
  elif command -v magick >/dev/null 2>&1; then
    magick "$@"
  else
    nix shell nixpkgs#imagemagick -c magick "$@"
  fi
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"

OUT_DIR="$ROOT_DIR/target/visual-check"
BASELINE_DIR=""
SKIP_BUILD=0
NORMAL_MOTION=0
SANITY_THRESHOLD="0.005"
RMSE_THRESHOLD="0.002"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    --baseline) BASELINE_DIR="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --normal-motion) NORMAL_MOTION=1; shift ;;
    --sanity-threshold) SANITY_THRESHOLD="$2"; shift 2 ;;
    --rmse-threshold) RMSE_THRESHOLD="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

require_attodesk

cd "$ROOT_DIR"

SCREENS_DIR="$OUT_DIR/screens"
REPORT_JSON="$OUT_DIR/layout-audit-report.json"
SANITY_JSON="$OUT_DIR/sanity.json"
DIFF_DIR="$OUT_DIR/diffs"
DIFF_JSON="$OUT_DIR/diff-report.json"
CONTACT_SHEET="$OUT_DIR/changed-contact-sheet.png"

mkdir -p "$SCREENS_DIR"

# 1. Unit-test layout-audit.mjs itself.
node --test dashboard-ui/tests/layout-audit.test.mjs

# 2. Build release UI unless skipped and already present.
PUBLIC_DIR="${BUILD_DIR:-$ROOT_DIR/target/dx/attos-dashboard-ui/release/web/public}"
if [ "$SKIP_BUILD" -eq 0 ] || [ ! -f "$PUBLIC_DIR/index.html" ]; then
  if command -v build-ui >/dev/null 2>&1; then
    build-ui
  else
    dx build --package attos-dashboard-ui --platform web --release
  fi
fi

# 3. Run browser.mjs with Layer A layout audit and Layer B PNG capture.
browser_args=()
[ "$NORMAL_MOTION" -eq 1 ] && browser_args+=(--normal-motion)
BUILD_DIR="$PUBLIC_DIR" \
  VISUAL_OUT_DIR="$SCREENS_DIR" \
  LAYOUT_AUDIT_REPORT="$REPORT_JSON" \
  node dashboard-ui/tests/browser.mjs "${browser_args[@]}"

[ -f "$REPORT_JSON" ] || { echo "ERROR: missing $REPORT_JSON after browser.mjs" >&2; exit 1; }

# 4. Pixel sanity check on every captured PNG (fail on blank/solid/corrupt captures).
mapfile -d '' PNG_FILES < <(find "$SCREENS_DIR" -maxdepth 1 -type f -name '*.png' -print0 | sort -z)
if [ "${#PNG_FILES[@]}" -eq 0 ]; then
  echo "ERROR: no PNG screenshots captured in $SCREENS_DIR" >&2
  exit 1
fi

TMP_SANITY_TSV="$(mktemp)"
TMP_DIFF_TSV="$(mktemp)"
trap 'rm -f "$TMP_SANITY_TSV" "$TMP_DIFF_TSV"' EXIT

for png in "${PNG_FILES[@]}"; do
  base="$(basename "$png")"
  bytes="$(wc -c < "$png" | tr -d ' ')"
  width=0
  height=0
  stddev=0
  status="fail"
  reason=""

  if [ "$bytes" -eq 0 ]; then
    reason="empty file"
  else
    if info="$(run_magick identify -format '%w %h %[fx:standard_deviation]\n' "$png" 2>/dev/null | head -n1)"; then
      read -r width height stddev <<< "$info"
      if [ -z "$width" ] || [ -z "$height" ] || [ -z "$stddev" ] || [ "$width" -le 0 ] || [ "$height" -le 0 ]; then
        reason="invalid image dimensions"
      elif awk -v sd="$stddev" -v th="$SANITY_THRESHOLD" 'BEGIN { exit !(sd + 0.0 >= th + 0.0) }'; then
        status="ok"
      else
        reason="blank or solid-color image (std_dev=${stddev} < ${SANITY_THRESHOLD})"
      fi
    else
      reason="unreadable or invalid PNG"
    fi
  fi

  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$base" "$png" "$bytes" "$width" "$height" "$stddev" "$status" "$reason" >> "$TMP_SANITY_TSV"
done

node - "$TMP_SANITY_TSV" "$SANITY_JSON" "$SANITY_THRESHOLD" <<'NODE'
const fs = require('node:fs');
const [tsvPath, outPath, thStr] = process.argv.slice(2);
const threshold = Number(thStr);
const results = fs.readFileSync(tsvPath, 'utf8')
  .split('\n')
  .filter(Boolean)
  .map((line) => {
    const [file, filePath, bytes, w, h, sd, status, reason] = line.split('\t');
    return {
      file,
      path: filePath,
      bytes: Number(bytes),
      width: Number(w) || 0,
      height: Number(h) || 0,
      std_dev: Number(sd) || 0,
      ok: status === 'ok',
      reason: reason || null,
    };
  });
const failed = results.filter((r) => !r.ok).length;
const report = { ok: results.length > 0 && failed === 0, threshold, total: results.length, failed, results };
fs.writeFileSync(outPath, JSON.stringify(report, null, 2) + '\n', 'utf8');
if (!report.ok) {
  console.error('Pixel sanity failed:', JSON.stringify(report.results.filter((r) => !r.ok), null, 2));
  process.exit(1);
}
console.log(`Pixel sanity passed: ${report.total} PNGs non-blank (threshold=${threshold}).`);
NODE

# 5. Optional baseline diff comparison + changed-contact-sheet.png generation.
if [ -n "$BASELINE_DIR" ]; then
  [ -d "$BASELINE_DIR" ] || { echo "ERROR: baseline directory not found: $BASELINE_DIR" >&2; exit 2; }
  mkdir -p "$DIFF_DIR"
  rm -f "$CONTACT_SHEET"

  mapfile -t ALL_NAMES < <(
    {
      find "$BASELINE_DIR" -maxdepth 1 -type f -name '*.png' -printf '%f\n'
      find "$SCREENS_DIR" -maxdepth 1 -type f -name '*.png' -printf '%f\n'
    } | sort -u
  )

  montage_inputs=()
  for name in "${ALL_NAMES[@]}"; do
    b="$BASELINE_DIR/$name"
    a="$SCREENS_DIR/$name"
    diff_img="$DIFF_DIR/${name%.png}.diff.png"
    status="identical"
    ae="0"
    rmse="0"
    note=""

    if [ ! -f "$b" ] && [ -f "$a" ]; then
      status="added"
      cp "$a" "$diff_img"
      montage_inputs+=("-label" "NEW: $name" "$a")
    elif [ -f "$b" ] && [ ! -f "$a" ]; then
      status="removed"
      note="missing in after-dir"
    else
      b_dim="$(run_magick identify -format '%wx%h' "$b" 2>/dev/null || echo '')"
      a_dim="$(run_magick identify -format '%wx%h' "$a" 2>/dev/null || echo '')"
      if [ -z "$b_dim" ] || [ -z "$a_dim" ]; then
        status="failed"
        note="unreadable PNG (before=$b_dim after=$a_dim)"
      elif [ "$b_dim" != "$a_dim" ]; then
        status="changed"
        rmse="1.0"
        ae="-1"
        note="dimensions changed ($b_dim -> $a_dim)"
        cp "$a" "$diff_img"
        montage_inputs+=("-label" "BEFORE ($b_dim): $name" "$b" "-label" "AFTER ($a_dim): $name" "$a")
      else
        set +e
        ae_out="$(run_magick compare -metric AE "$b" "$a" null: 2>&1)"
        cmp_rc=$?
        set -e
        if [ "$cmp_rc" -gt 1 ]; then
          status="failed"
          note="magick compare AE failed: $ae_out"
        else
          ae="$(printf '%s' "$ae_out" | awk '{print $1}')"
          set +e
          rmse_out="$(run_magick compare -metric RMSE "$b" "$a" "$diff_img" 2>&1)"
          cmp_rc=$?
          set -e
          if [ "$cmp_rc" -gt 1 ]; then
            status="failed"
            note="magick compare RMSE failed: $rmse_out"
          else
            rmse="$(printf '%s' "$rmse_out" | sed -n 's/.*(\([0-9.eE+-]*\)).*/\1/p')"
            [ -n "$rmse" ] || rmse="0"
            if awk -v r="$rmse" -v rt="$RMSE_THRESHOLD" 'BEGIN { exit !(r + 0.0 > rt + 0.0) }'; then
              status="changed"
              montage_inputs+=(
                "-label" "BEFORE: $name" "$b"
                "-label" "AFTER: $name" "$a"
                "-label" "DIFF (RMSE=$rmse): $name" "$diff_img"
              )
            else
              rm -f "$diff_img"
            fi
          fi
        fi
      fi
    fi

    printf '%s\t%s\t%s\t%s\t%s\t%s\n' \
      "$name" "$status" "$ae" "$rmse" \
      "$([ -f "$diff_img" ] && echo "$diff_img" || echo "")" \
      "$note" >> "$TMP_DIFF_TSV"
  done

  sheet_path=""
  if [ "${#montage_inputs[@]}" -gt 0 ]; then
    run_magick montage "${montage_inputs[@]}" \
      -tile 3x -geometry '480x480>+8+8' -background '#1e1e2e' -fill '#cdd6f4' \
      "$CONTACT_SHEET"
    sheet_path="$CONTACT_SHEET"
  fi

  node - "$TMP_DIFF_TSV" "$DIFF_JSON" "$RMSE_THRESHOLD" "$sheet_path" <<'NODE'
const fs = require('node:fs');
const [tsvPath, outPath, rtStr, sheet] = process.argv.slice(2);
const rmseThreshold = Number(rtStr);
const counts = { total: 0, identical: 0, changed: 0, added: 0, removed: 0, failed: 0 };
const screens = fs.readFileSync(tsvPath, 'utf8')
  .split('\n')
  .filter(Boolean)
  .map((line) => {
    const [name, status, aeS, rmseS, diffPath, note] = line.split('\t');
    counts.total += 1;
    if (status in counts) counts[status] += 1;
    return {
      name,
      status,
      ae: Number(aeS) || 0,
      rmse: Number(rmseS) || 0,
      diff_image: diffPath || null,
      note: note || null,
    };
  });
const report = {
  ok: counts.failed === 0,
  rmse_threshold: rmseThreshold,
  contact_sheet: sheet || null,
  summary: counts,
  screens,
};
fs.writeFileSync(outPath, JSON.stringify(report, null, 2) + '\n', 'utf8');
if (!report.ok) {
  console.error('Visual diff encountered failures:', JSON.stringify(report.screens.filter((s) => s.status === 'failed'), null, 2));
  process.exit(1);
}
console.log(`Visual diff complete: ${JSON.stringify(counts)}`);
NODE
else
  # No baseline: produce a compact overview contact sheet of captured screens.
  montage_inputs=()
  for png in "${PNG_FILES[@]}"; do
    montage_inputs+=("-label" "$(basename "$png" .png)" "$png")
  done
  run_magick montage "${montage_inputs[@]}" \
    -tile 3x -geometry '480x480>+8+8' -background '#1e1e2e' -fill '#cdd6f4' \
    "$CONTACT_SHEET"
fi

echo "Visual check complete:"
echo "  report:        $REPORT_JSON"
echo "  sanity:        $SANITY_JSON"
echo "  screens:       $SCREENS_DIR (${#PNG_FILES[@]} PNGs)"
if [ -f "$CONTACT_SHEET" ]; then
  echo "  contact-sheet: $CONTACT_SHEET"
fi
if [ -f "$DIFF_JSON" ]; then
  echo "  diff-report:   $DIFF_JSON"
fi
