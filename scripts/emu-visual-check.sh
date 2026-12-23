#!/usr/bin/env bash
# AttOsHoYoDashboard Android emulator visual & WebView CDP layout audit helper (attodesk only).
# - Enforces ANDROID_ADB_SERVER_PORT=5038 (never touches attodao's 5037)
# - Selects a free AVD (ahd/5554, ahd2/5556, ahd3/5558) and boots headless (-no-window)
# - Runs a phone + tablet density & font_scale matrix
# - Forwards WebView DevTools socket and runs dashboard-ui/tests/layout-audit.mjs over CDP
# - Guarantees `emu kill` and cleanup on EXIT/INT/TERM so attodesk shutdown-hold is never stuck
set -euo pipefail

export ANDROID_ADB_SERVER_PORT=5038

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
LAYOUT_AUDIT_MJS="$ROOT_DIR/dashboard-ui/tests/layout-audit.mjs"

AHD_EMU_DIR="${AHD_EMU_DIR:-$HOME/ahd-emu}"
if [ -L "$AHD_EMU_DIR/sdk" ] || [ -d "$AHD_EMU_DIR/sdk" ]; then
  SDK_BASE="$(readlink -f "$AHD_EMU_DIR/sdk")/libexec/android-sdk"
  export ANDROID_SDK_ROOT="$SDK_BASE"
  export ANDROID_HOME="$SDK_BASE"
fi
export ANDROID_AVD_HOME="${ANDROID_AVD_HOME:-$AHD_EMU_DIR/avd}"
export ANDROID_USER_HOME="${ANDROID_USER_HOME:-$AHD_EMU_DIR/user}"

ADB_BIN="${ADB_BIN:-}"
if [ -z "$ADB_BIN" ]; then
  if [ -n "${ANDROID_SDK_ROOT:-}" ] && [ -x "$ANDROID_SDK_ROOT/platform-tools/adb" ]; then
    ADB_BIN="$ANDROID_SDK_ROOT/platform-tools/adb"
  else
    ADB_BIN="$(command -v adb || true)"
  fi
fi

EMU_BIN="${EMU_BIN:-}"
if [ -z "$EMU_BIN" ] && [ -n "${ANDROID_SDK_ROOT:-}" ] && [ -x "$ANDROID_SDK_ROOT/emulator/emulator" ]; then
  EMU_BIN="$ANDROID_SDK_ROOT/emulator/emulator"
fi

usage() {
  cat <<'EOF'
Usage: scripts/emu-visual-check.sh [options]

Options:
  --out-dir <dir>         Output directory for screenshots & CDP layout reports (default: target/emu-visual-check)
  --apk <path>            Optional debug APK to install before launching the app
  --pkg <package>         Android application ID (default: cc.attodao.ahd)
  --avd <name>            Specific AVD name to boot (default: first free among ahd/ahd2/ahd3)
  --port <port>           Emulator console port (default: paired with selected AVD: 5554/5556/5558)
  --serial <serial>       Attach to an already-running emulator serial instead of booting a new one
  --backend-port <port>   Local backend port on attodesk to expose as tcp:18080 inside emulator via adb reverse
  --cdp-port <port>       Localhost port for WebView DevTools CDP forward (default: 9333)
  --profiles <csv>        Comma-separated <name>:<density>:<font_scale> profiles
                          (default: phone-360:480:1.0,phone-412:420:1.0,phone-412-font13:420:1.3,tablet-768:240:1.0)
  --wipe-data             Boot AVD with -wipe-data
  --timeout <sec>         Boot timeout in seconds (default: 180)
  -h, --help              Show this help
EOF
}

require_attodesk() {
  local h
  h="$(hostname -s 2>/dev/null || hostname)"
  if [ "${GUI_TEST_ALLOW_NON_ATTODESK:-0}" != "1" ] && [ "$h" != "attodesk" ]; then
    echo "ERROR: scripts/emu-visual-check.sh must run on attodesk (current host: $h)." >&2
    exit 2
  fi
}

adb_cmd() {
  "$ADB_BIN" "$@" </dev/null
}

run_node() {
  if command -v node >/dev/null 2>&1; then
    node "$@"
  else
    nix shell nixpkgs#nodejs -c node "$@"
  fi
}

select_free_avd() {
  local active
  active="$(adb_cmd devices 2>/dev/null | awk '/^emulator-[0-9]+[[:space:]]/{print $1}' || true)"
  local candidates=("ahd:5554" "ahd2:5556" "ahd3:5558")
  for entry in "${candidates[@]}"; do
    local name="${entry%%:*}"
    local port="${entry##*:}"
    local serial="emulator-$port"
    if ! printf '%s\n' "$active" | grep -qx "$serial"; then
      printf '%s %s %s\n' "$name" "$port" "$serial"
      return 0
    fi
  done
  echo "ERROR: all AVDs (ahd/5554, ahd2/5556, ahd3/5558) are currently busy on adb port 5038" >&2
  return 1
}

wait_boot_ready() {
  local serial="$1"
  local timeout="$2"
  local deadline=$(( $(date +%s) + timeout ))
  while [ "$(date +%s)" -lt "$deadline" ]; do
    local state
    state="$(adb_cmd -s "$serial" get-state 2>/dev/null | tr -d '\r\n' || true)"
    if [ "$state" = "device" ]; then
      local boot anim
      boot="$(adb_cmd -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r\n' || true)"
      anim="$(adb_cmd -s "$serial" shell getprop init.svc.bootanim 2>/dev/null | tr -d '\r\n' || true)"
      if [ "$boot" = "1" ] && { [ "$anim" = "stopped" ] || [ -z "$anim" ]; }; then
        return 0
      fi
    fi
    sleep 2
  done
  echo "ERROR: timed out after ${timeout}s waiting for $serial to boot" >&2
  return 1
}

wait_app_pid() {
  local serial="$1"
  local pkg="$2"
  local timeout="${3:-30}"
  local deadline=$(( $(date +%s) + timeout ))
  while [ "$(date +%s)" -lt "$deadline" ]; do
    local pid
    pid="$(adb_cmd -s "$serial" shell pidof "$pkg" 2>/dev/null | tr -d '\r\n' | awk '{print $1}' || true)"
    if [ -n "$pid" ]; then
      printf '%s\n' "$pid"
      return 0
    fi
    sleep 1
  done
  return 1
}

OUT_DIR="$ROOT_DIR/target/emu-visual-check"
APK_PATH=""
APP_PKG="cc.attodao.ahd"
AVD_NAME=""
EMU_PORT=""
ATTACH_SERIAL=""
BACKEND_PORT=""
CDP_PORT="9333"
PROFILES="phone-360:480:1.0,phone-412:420:1.0,phone-412-font13:420:1.3,tablet-768:240:1.0"
WIPE_DATA=0
BOOT_TIMEOUT=180

while [ "$#" -gt 0 ]; do
  case "$1" in
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    --apk) APK_PATH="$2"; shift 2 ;;
    --pkg) APP_PKG="$2"; shift 2 ;;
    --avd) AVD_NAME="$2"; shift 2 ;;
    --port) EMU_PORT="$2"; shift 2 ;;
    --serial) ATTACH_SERIAL="$2"; shift 2 ;;
    --backend-port) BACKEND_PORT="$2"; shift 2 ;;
    --cdp-port) CDP_PORT="$2"; shift 2 ;;
    --profiles) PROFILES="$2"; shift 2 ;;
    --wipe-data) WIPE_DATA=1; shift ;;
    --timeout) BOOT_TIMEOUT="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

require_attodesk
[ -n "$ADB_BIN" ] && [ -x "$ADB_BIN" ] || { echo "ERROR: adb binary not found" >&2; exit 2; }
[ -f "$LAYOUT_AUDIT_MJS" ] || { echo "ERROR: layout-audit.mjs not found at $LAYOUT_AUDIT_MJS" >&2; exit 2; }

mkdir -p "$OUT_DIR"

SERIAL="$ATTACH_SERIAL"
STARTED_BY_US=0
FORWARDED_CDP=0
REVERSED_BACKEND=0
EMU_LOG="$OUT_DIR/emulator.log"

cleanup() {
  local rc=$?
  set +e
  if [ -n "$SERIAL" ]; then
    adb_cmd -s "$SERIAL" shell wm density reset >/dev/null 2>&1 || true
    adb_cmd -s "$SERIAL" shell settings put system font_scale 1.0 >/dev/null 2>&1 || true
    if [ "$FORWARDED_CDP" -eq 1 ]; then
      adb_cmd -s "$SERIAL" forward --remove "tcp:$CDP_PORT" >/dev/null 2>&1 || true
    fi
    if [ "$REVERSED_BACKEND" -eq 1 ]; then
      adb_cmd -s "$SERIAL" reverse --remove tcp:18080 >/dev/null 2>&1 || true
    fi
    if [ "$STARTED_BY_US" -eq 1 ]; then
      adb_cmd -s "$SERIAL" emu kill >/dev/null 2>&1 || true
      local deadline=$(( $(date +%s) + 30 ))
      while [ "$(date +%s)" -lt "$deadline" ]; do
        if ! adb_cmd devices 2>/dev/null | awk '/^emulator-[0-9]+[[:space:]]/{print $1}' | grep -qx "$SERIAL"; then
          break
        fi
        sleep 1
      done
      # Stop adb server on 5038 ONLY when no other emulators remain attached.
      local remaining
      remaining="$(adb_cmd devices 2>/dev/null | awk '/^emulator-[0-9]+[[:space:]]/{print $1}' || true)"
      if [ -z "$remaining" ]; then
        adb_cmd kill-server >/dev/null 2>&1 || true
      fi
    fi
  fi
  exit "$rc"
}
trap cleanup EXIT INT TERM

if [ -z "$SERIAL" ]; then
  [ -n "$EMU_BIN" ] && [ -x "$EMU_BIN" ] || { echo "ERROR: Android emulator binary not found (checked $AHD_EMU_DIR/sdk)" >&2; exit 2; }
  if [ -z "$AVD_NAME" ] || [ -z "$EMU_PORT" ]; then
    read -r sel_avd sel_port sel_serial <<< "$(select_free_avd)"
    [ -n "$AVD_NAME" ] || AVD_NAME="$sel_avd"
    [ -n "$EMU_PORT" ] || EMU_PORT="$sel_port"
  fi
  SERIAL="emulator-$EMU_PORT"
  emu_args=(
    -avd "$AVD_NAME"
    -port "$EMU_PORT"
    -no-window
    -no-audio
    -no-boot-anim
    -gpu swiftshader_indirect
    -no-snapshot
    -cores 4
    -memory 2048
  )
  [ "$WIPE_DATA" -eq 1 ] && emu_args+=(-wipe-data)
  STARTED_BY_US=1
  nohup "$EMU_BIN" "${emu_args[@]}" >"$EMU_LOG" 2>&1 </dev/null &
  wait_boot_ready "$SERIAL" "$BOOT_TIMEOUT"
else
  wait_boot_ready "$SERIAL" "$BOOT_TIMEOUT"
fi

if [ -n "$BACKEND_PORT" ]; then
  adb_cmd -s "$SERIAL" reverse tcp:18080 "tcp:$BACKEND_PORT"
  REVERSED_BACKEND=1
fi

if [ -n "$APK_PATH" ]; then
  [ -f "$APK_PATH" ] || { echo "ERROR: APK not found: $APK_PATH" >&2; exit 2; }
  adb_cmd -s "$SERIAL" install -r "$APK_PATH"
fi

# Launch the app and ensure it stays running (handles freshly wiped AVDs where FontsProvider may restart the app once).
adb_cmd -s "$SERIAL" shell monkey -p "$APP_PKG" -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1 || true
sleep 2
APP_PID="$(wait_app_pid "$SERIAL" "$APP_PKG" 20 || true)"
if [ -z "$APP_PID" ]; then
  adb_cmd -s "$SERIAL" shell monkey -p "$APP_PKG" -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1 || true
  APP_PID="$(wait_app_pid "$SERIAL" "$APP_PKG" 30)"
fi

adb_cmd -s "$SERIAL" forward "tcp:$CDP_PORT" "localabstract:webview_devtools_remote_${APP_PID}"
FORWARDED_CDP=1

IFS=',' read -r -a PROFILE_LIST <<< "$PROFILES"
FAILED_PROFILES=0

for spec in "${PROFILE_LIST[@]}"; do
  IFS=':' read -r pname density font_scale <<< "$spec"
  if [ -z "$pname" ] || [ -z "$density" ] || [ -z "$font_scale" ]; then
    echo "ERROR: invalid profile spec '$spec' (expected name:density:font_scale)" >&2
    exit 2
  fi

  adb_cmd -s "$SERIAL" shell wm density "$density"
  adb_cmd -s "$SERIAL" shell settings put system font_scale "$font_scale"
  sleep 2

  # Re-verify PID in case configuration change restarted WebView process.
  cur_pid="$(adb_cmd -s "$SERIAL" shell pidof "$APP_PKG" 2>/dev/null | tr -d '\r\n' | awk '{print $1}' || true)"
  if [ -n "$cur_pid" ] && [ "$cur_pid" != "$APP_PID" ]; then
    APP_PID="$cur_pid"
    adb_cmd -s "$SERIAL" forward "tcp:$CDP_PORT" "localabstract:webview_devtools_remote_${APP_PID}"
  fi

  shot_path="$OUT_DIR/${pname}.png"
  audit_path="$OUT_DIR/layout-audit-${pname}.json"

  "$ADB_BIN" -s "$SERIAL" exec-out screencap -p </dev/null >"$shot_path"
  [ -s "$shot_path" ] || { echo "ERROR: screencap failed for $pname" >&2; exit 1; }

  set +e
  run_node "$LAYOUT_AUDIT_MJS" \
    --cdp-http "http://127.0.0.1:${CDP_PORT}" \
    --touch \
    --out "$audit_path" >/dev/null
  audit_rc=$?
  set -e

  if [ "$audit_rc" -ne 0 ]; then
    echo "FAIL: CDP layout audit failed for profile $pname (see $audit_path)" >&2
    FAILED_PROFILES=$((FAILED_PROFILES + 1))
  else
    echo "OK: profile=$pname density=$density font_scale=$font_scale screenshot=$shot_path"
  fi
done

run_node - "$OUT_DIR" "$SERIAL" "$PROFILES" "$FAILED_PROFILES" <<'NODE'
const fs = require('node:fs');
const path = require('node:path');
const [outDir, serial, profilesCsv, failedStr] = process.argv.slice(2);
const failed = Number(failedStr);
const profiles = profilesCsv.split(',').filter(Boolean).map((spec) => {
  const [name, density, fontScale] = spec.split(':');
  const auditPath = path.join(outDir, `layout-audit-${name}.json`);
  let report = null;
  if (fs.existsSync(auditPath)) {
    report = JSON.parse(fs.readFileSync(auditPath, 'utf8'));
  }
  return {
    name,
    density: Number(density),
    font_scale: Number(fontScale),
    screenshot: path.join(outDir, `${name}.png`),
    audit_report: auditPath,
    ok: Boolean(report?.ok),
    violationCount: report?.summary?.violationCount ?? null,
    byRule: report?.summary?.byRule ?? {},
  };
});
const summary = {
  ok: failed === 0,
  serial,
  adb_port: 5038,
  profiles,
};
const outPath = path.join(outDir, 'emu-visual-report.json');
fs.writeFileSync(outPath, JSON.stringify(summary, null, 2) + '\n', 'utf8');
console.log(`Emulator visual report written to ${outPath}`);
NODE

[ "$FAILED_PROFILES" -eq 0 ]
