#!/usr/bin/env bash
# Builds and runs "RustyCode Buddy Test", an isolated copy of RustyCode for the desktop buddy's live checks
# (plans/rustycode-desktop-buddy.md, Task 1.2). The user's daily RustyCode and its OpenCode service must never be
# connected to, restarted, quit or written to, so every step here fails closed:
#   - its own identifier (dev.iandrummond.rustycode.buddytest): its own single-instance lock, app data and WebKit storage;
#   - its own OpenCode service, on its own port, under four XDG folders in /private/tmp/rustycode-buddy-test;
#   - the login shell is checked before launch, because the app drops XDG_STATE_HOME when the shell fails, and would
#     then find the daily service (src-tauri/src/service/shell_env.rs);
#   - after launch the test registration must exist and differ from the daily one in URL and process id, or it stops;
#   - stop ends only the process ids this script recorded. It never runs any `opencode service` command.
#
# Usage:
#   bash scripts/buddy-test-app.sh build                build the test bundle (run build-web.sh first; this does not)
#   bash scripts/buddy-test-app.sh start [KEY=VALUE..]  start the fake model and the test app
#   bash scripts/buddy-test-app.sh stop [clean]         stop what start recorded; "clean" also deletes the test data
#   bash scripts/buddy-test-app.sh status               show what runs, the daily app and service, and the log paths
#
# Environment passed to the test app: every RUSTYCODE_BUDDY_* variable, RUST_LOG and RUST_BACKTRACE from the caller,
# plus any KEY=VALUE given after start, e.g.
#   RUSTYCODE_BUDDY_DEMO=1 bash scripts/buddy-test-app.sh start
#   bash scripts/buddy-test-app.sh start RUSTYCODE_BUDDY_PROBE=live RUST_LOG=debug
# Ports: BUDDY_FAKE_PORT (default 47831) for the fake model, BUDDY_SERVICE_PORT (default 47832) for the test service.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NAME="RustyCode Buddy Test"
IDENT="dev.iandrummond.rustycode.buddytest"
DAILY_IDENT="dev.iandrummond.rustycode"
BIN_NAME="rustycode-buddytest"
TEST_ROOT="/private/tmp/rustycode-buddy-test"
XDG_ROOT="$TEST_ROOT/xdg"
T_STATE="$XDG_ROOT/state"
T_DATA="$XDG_ROOT/data"
T_CONFIG="$XDG_ROOT/config"
T_CACHE="$XDG_ROOT/cache"
RUN="$TEST_ROOT/run"
PROJECT="$TEST_ROOT/project"
APP="$ROOT/src-tauri/target/debug/bundle/macos/$NAME.app"
TEST_REG="$T_STATE/opencode/service.json"
DAILY_REG="$HOME/.local/state/opencode/service.json"
APP_SUPPORT="$HOME/Library/Application Support/$IDENT"
APP_LOG_DIR="$HOME/Library/Logs/$IDENT"
FAKE_PORT="${BUDDY_FAKE_PORT:-47831}"
SERVICE_PORT="${BUDDY_SERVICE_PORT:-47832}"
SHELL_LIMIT_TENTHS=30 # the app gives the login shell 5 s; this check wants it well inside that

say() { printf 'buddy-test: %s\n' "$*"; }
die() { printf 'buddy-test: REFUSED: %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || die "macOS only"

# --- small readers -------------------------------------------------------------------------------------------------

# One field of a registration file (plutil reads JSON). Never used for the password.
reg_field() { # file key
  [ -f "$1" ] || return 1
  plutil -extract "$2" raw -o - "$1" 2>/dev/null
}

alive() { [ -n "${1:-}" ] && kill -0 "$1" 2>/dev/null; }
cmd_of() { ps -p "$1" -o command= 2>/dev/null || true; }

daily_app_pids() { pgrep -f 'RustyCode\.app/Contents/MacOS/rustycode$' 2>/dev/null | tr '\n' ' ' || true; }

port_busy() { lsof -nP -iTCP:"$1" -sTCP:LISTEN >/dev/null 2>&1; }

pidfile() { printf '%s/%s.pid' "$RUN" "$1"; }
read_pid() { [ -f "$(pidfile "$1")" ] && tr -dc '0-9' <"$(pidfile "$1")" || true; }

daily_snapshot() { # prints "app=<pids> service_pid=<pid> service_url=<url>"
  printf 'app=[%s] service_pid=%s service_url=%s' "$(daily_app_pids)" "$(reg_field "$DAILY_REG" pid || echo none)" \
    "$(reg_field "$DAILY_REG" url || echo none)"
}

executable() { # the bundle's executable, read from its Info.plist, after checking it is the test identifier
  local plist="$APP/Contents/Info.plist" id exe
  [ -f "$plist" ] || die "no test bundle at $APP; run: bash scripts/buddy-test-app.sh build"
  id="$(plutil -extract CFBundleIdentifier raw -o - "$plist")"
  [ "$id" = "$IDENT" ] || die "bundle identifier is '$id', expected $IDENT"
  exe="$(plutil -extract CFBundleExecutable raw -o - "$plist")"
  [ -x "$APP/Contents/MacOS/$exe" ] || die "bundle executable $exe is missing"
  printf '%s' "$APP/Contents/MacOS/$exe"
}

# --- build ---------------------------------------------------------------------------------------------------------

cmd_build() {
  [ -f "$ROOT/dist/renderer/index.html" ] || die "dist/renderer is missing; run bash scripts/build-web.sh first"
  mkdir -p "$TEST_ROOT"
  local conf="$TEST_ROOT/tauri.buddytest.conf.json"
  printf '{"productName":"%s","mainBinaryName":"%s","identifier":"%s"}\n' "$NAME" "$BIN_NAME" "$IDENT" >"$conf"
  bash "$ROOT/scripts/tauri.sh" build --debug --bundles app --config "$conf"
  executable >/dev/null
  say "built $APP"
}

# --- start ---------------------------------------------------------------------------------------------------------

# The environment the test app starts with. A clean one, like launchd gives an app, so nothing from this terminal
# (another tool's session variables, a stray OPENCODE_* variable) reaches the test service.
APP_ENV=()
build_env() {
  local shell_path="${SHELL:-/bin/zsh}"
  APP_ENV=(
    "HOME=$HOME" "USER=${USER:-$(id -un)}" "LOGNAME=${LOGNAME:-$(id -un)}" "SHELL=$shell_path"
    "PATH=/usr/bin:/bin:/usr/sbin:/sbin" "TMPDIR=${TMPDIR:-/tmp/}" "LANG=${LANG:-en_US.UTF-8}"
    "XDG_STATE_HOME=$T_STATE" "XDG_DATA_HOME=$T_DATA" "XDG_CONFIG_HOME=$T_CONFIG" "XDG_CACHE_HOME=$T_CACHE"
    "OPENCODE_DISABLE_MODELS_FETCH=1" "OPENCODE_DISABLE_FREE_MODELS=1"
  )
  local var
  while IFS= read -r var; do
    APP_ENV+=("$var=${!var}")
  done < <(compgen -e | grep -E '^(RUSTYCODE_BUDDY_[A-Z0-9_]*|RUST_LOG|RUST_BACKTRACE)$' || true)
  local kv key
  for kv in "$@"; do
    [[ "$kv" == *=* ]] || die "start takes KEY=VALUE arguments, got '$kv'"
    key="${kv%%=*}"
    [[ "$key" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || die "bad variable name '$key'"
    case "$key" in
      XDG_*|HOME|SHELL|PATH|OPENCODE_CONFIG_DIR|OPENCODE_TEST_HOME) die "$key is fixed by this script" ;;
    esac
    APP_ENV+=("$kv")
  done
}

# Run the login shell exactly as the app will ("$SHELL" -il -c 'env -0', stdin closed, under the test environment)
# and refuse unless it finishes in time and hands back exactly the four test folders.
check_login_shell() {
  local shell_path="${SHELL:-/bin/zsh}" name out="$RUN/login-shell.env" i pid rc
  name="${shell_path##*/}"
  case "$name" in *nu*) die "\$SHELL is $name; the app skips such shells and would drop XDG_STATE_HOME" ;; esac
  [ -x "$shell_path" ] || die "\$SHELL ($shell_path) is not executable"
  : >"$out"
  env -i "${APP_ENV[@]}" "$shell_path" -il -c 'env -0' </dev/null >"$out" 2>/dev/null &
  pid=$!
  for ((i = 0; i < SHELL_LIMIT_TENTHS; i++)); do
    alive "$pid" || break
    sleep 0.1
  done
  if alive "$pid"; then
    kill -9 "$pid" 2>/dev/null || true
    rm -f "$out"
    die "the login shell took over $((SHELL_LIMIT_TENTHS / 10)) s; the app would time out at 5 s and fall back to the daily service"
  fi
  rc=0
  wait "$pid" || rc=$?
  [ "$rc" -eq 0 ] || { rm -f "$out"; die "the login shell exited with $rc; the app would fall back to the daily service"; }
  local entry key val seen_state="" seen_data="" seen_config="" seen_cache="" bad=""
  while IFS= read -r -d '' entry; do
    key="${entry%%=*}"
    val="${entry#*=}"
    case "$key" in
      XDG_STATE_HOME) [ "$val" = "$T_STATE" ] && seen_state=1 || bad="$bad $key" ;;
      XDG_DATA_HOME) [ "$val" = "$T_DATA" ] && seen_data=1 || bad="$bad $key" ;;
      XDG_CONFIG_HOME) [ "$val" = "$T_CONFIG" ] && seen_config=1 || bad="$bad $key" ;;
      XDG_CACHE_HOME) [ "$val" = "$T_CACHE" ] && seen_cache=1 || bad="$bad $key" ;;
      OPENCODE_CONFIG_DIR|OPENCODE_TEST_HOME) bad="$bad $key" ;;
    esac
  done <"$out"
  rm -f "$out"
  [ -z "$bad" ] || die "the login shell changes or adds:$bad (it would point the test service at real data)"
  [ -n "$seen_state" ] && [ -n "$seen_data" ] && [ -n "$seen_config" ] && [ -n "$seen_cache" ] \
    || die "the login shell did not return all four test XDG folders"
  say "login shell ($name -il) returned the four test folders in time"
}

write_configs() {
  mkdir -p "$T_STATE" "$T_DATA" "$T_CONFIG/opencode" "$T_CACHE" "$RUN" "$PROJECT"
  # The service's own settings: its own port (the daily service holds the default 49374) and environment.
  cat >"$T_CONFIG/opencode/service.json" <<EOF
{
  "port": $SERVICE_PORT,
  "env": { "OPENCODE_DISABLE_MODELS_FETCH": "1", "OPENCODE_DISABLE_FREE_MODELS": "1" }
}
EOF
  # The fake model is the only usable provider, under two model IDs so a real model switch can be checked; shell
  # commands ask, so buddy:approval waits on the user.
  # Code Mode is denied so tools are offered directly, the way the fake model calls them.
  cat >"$T_CONFIG/opencode/opencode.json" <<EOF
{
  "\$schema": "https://opencode.ai/config.json",
  "model": "buddy/fake",
  "providers": {
    "buddy": {
      "name": "Buddy fake model",
      "package": "@opencode/ai/providers/openai-compatible",
      "settings": { "baseURL": "http://127.0.0.1:$FAKE_PORT/v1", "apiKey": "unused-local-fake" },
      "models": {
        "fake": {
          "name": "Buddy fake (scripted)",
          "modelID": "buddy-fake",
          "capabilities": { "tools": true, "input": ["text"], "output": ["text"] },
          "limit": { "context": 32768, "output": 8192 }
        },
        "fake-2": {
          "name": "Buddy fake 2 (scripted)",
          "modelID": "buddy-fake-2",
          "capabilities": { "tools": true, "input": ["text"], "output": ["text"] },
          "limit": { "context": 32768, "output": 8192 }
        }
      }
    }
  },
  "policies": [
    { "action": "provider.use", "resource": "*", "effect": "deny" },
    { "action": "provider.use", "resource": "buddy", "effect": "allow" }
  ],
  "permissions": [
    { "action": "execute", "resource": "*", "effect": "deny" },
    { "action": "shell", "resource": "*", "effect": "ask" },
    { "action": "question", "resource": "*", "effect": "allow" },
    { "action": "subagent", "resource": "*", "effect": "allow" }
  ]
}
EOF
  # migrate::copy_from_old skips when desktop.sqlite exists, so the daily drafts and settings are never copied in.
  mkdir -p "$APP_SUPPORT"
  [ -e "$APP_SUPPORT/desktop.sqlite" ] || : >"$APP_SUPPORT/desktop.sqlite"
}

start_fake_model() {
  local pid i
  pid="$(read_pid fake)"
  if alive "$pid" && [[ "$(cmd_of "$pid")" == *buddy-fake-model.ts* ]]; then
    say "fake model already running (pid $pid)"
    return
  fi
  port_busy "$FAKE_PORT" && die "port $FAKE_PORT is in use; set BUDDY_FAKE_PORT"
  nohup bun "$ROOT/scripts/buddy-fake-model.ts" --port "$FAKE_PORT" >>"$RUN/fake-model.log" 2>&1 </dev/null &
  pid=$!
  echo "$pid" >"$(pidfile fake)"
  for ((i = 0; i < 50; i++)); do
    curl -fsS "http://127.0.0.1:$FAKE_PORT/health" >/dev/null 2>&1 && { say "fake model up on 127.0.0.1:$FAKE_PORT (pid $pid)"; return; }
    alive "$pid" || break
    sleep 0.1
  done
  die "the fake model did not answer; see $RUN/fake-model.log"
}

# Stop on a failed post-launch check: the app, and a service only if it is provably not the daily one.
abort_after_launch() {
  say "FAILED after launch: $*"
  cmd_stop
  echo "daily now: $(daily_snapshot)" >&2
  exit 1
}

cmd_start() {
  local exe pid i daily_before test_url test_pid daily_url daily_pid
  exe="$(executable)"
  mkdir -p "$RUN"
  pid="$(read_pid app)"
  alive "$pid" && die "the test app is already running (pid $pid); stop it first"
  pgrep -f "$APP/Contents/MacOS/" >/dev/null 2>&1 && die "a test app this script did not record is running; quit it by hand"
  [ -e "$TEST_REG" ] && { alive "$(reg_field "$TEST_REG" pid || true)" && die "a test service is still running; run stop first"; rm -f "$TEST_REG"; }
  port_busy "$SERVICE_PORT" && die "port $SERVICE_PORT is in use; set BUDDY_SERVICE_PORT"
  daily_url="$(reg_field "$DAILY_REG" url || true)"
  daily_pid="$(reg_field "$DAILY_REG" pid || true)"
  case "$daily_url" in *":$SERVICE_PORT"|*":$SERVICE_PORT/"*) die "the daily service uses port $SERVICE_PORT" ;; esac
  daily_before="$(daily_snapshot)"
  echo "$daily_before" >"$RUN/daily-before.txt"
  say "daily before: $daily_before"

  build_env "$@"
  write_configs
  check_login_shell
  start_fake_model

  (cd "$PROJECT" && exec env -i "${APP_ENV[@]}" "$exe") >>"$RUN/app.log" 2>&1 </dev/null &
  pid=$!
  echo "$pid" >"$(pidfile app)"
  say "test app started (pid $pid); waiting for its own service"

  for ((i = 0; i < 120; i++)); do
    [ -f "$TEST_REG" ] && break
    alive "$pid" || abort_after_launch "the test app exited; see $RUN/app.log"
    sleep 1
  done
  [ -f "$TEST_REG" ] || abort_after_launch "no registration at $TEST_REG after 120 s"
  test_url="$(reg_field "$TEST_REG" url || true)"
  test_pid="$(reg_field "$TEST_REG" pid || true)"
  [ -n "$test_url" ] && [ -n "$test_pid" ] || abort_after_launch "the test registration has no url or pid"
  [ "$test_url" != "$daily_url" ] || abort_after_launch "the test service URL equals the daily service's"
  [ "$test_pid" != "$daily_pid" ] || abort_after_launch "the test service pid equals the daily service's"
  echo "$test_pid" >"$(pidfile service)"
  # The app logs each service it probes; it must never have probed the daily one.
  sleep 2
  if [ -n "$daily_url" ] && grep -qsF "service probe: url=$daily_url " "$RUN/app.log" "$APP_LOG_DIR"/*.log; then
    abort_after_launch "the app log shows a probe of the daily service"
  fi
  local daily_after
  daily_after="$(daily_snapshot)"
  [ "$daily_after" = "$daily_before" ] || say "WARNING: daily state changed: before {$daily_before} after {$daily_after}"
  say "test service $test_url (pid $test_pid), daily $daily_url (pid ${daily_pid:-none}): separate"
  say "app stdout and stderr: $RUN/app.log"
  say "app debug log (tauri-plugin-log): $APP_LOG_DIR/$NAME.log"
  say "fake model log: $RUN/fake-model.log; try a prompt such as buddy:help"
  say "test project folder: $PROJECT"
}

# --- stop ----------------------------------------------------------------------------------------------------------

stop_pid() { # label pid pattern
  local label="$1" pid="$2" pattern="$3" i
  alive "$pid" || { say "$label: not running"; return 0; }
  [[ "$(cmd_of "$pid")" == *"$pattern"* ]] || { say "$label: pid $pid is now a different program; left alone"; return 0; }
  kill -TERM "$pid" 2>/dev/null || true
  for ((i = 0; i < 50; i++)); do alive "$pid" || break; sleep 0.1; done
  alive "$pid" && kill -KILL "$pid" 2>/dev/null || true
  say "$label: stopped pid $pid"
}

cmd_stop() {
  local daily_pid app_pid svc_pid reg_pid pgid
  daily_pid="$(reg_field "$DAILY_REG" pid || true)"
  app_pid="$(read_pid app)"
  stop_pid "test app" "$app_pid" "$APP/Contents/MacOS/"
  # The test service: the recorded pid, and the current test registration's pid if the app restarted it. Neither is
  # ever the daily service's pid.
  svc_pid="$(read_pid service)"
  reg_pid="$(reg_field "$TEST_REG" pid || true)"
  local p
  for p in $svc_pid $reg_pid; do
    [ -n "$p" ] || continue
    if [ "$p" = "$daily_pid" ]; then
      say "test service: pid $p is the daily service; left alone"
      continue
    fi
    # The service runs in its own process group (service/mod.rs); end that group so its children go with it.
    pgid="$(ps -p "$p" -o pgid= 2>/dev/null | tr -d ' ' || true)"
    if [ -n "$pgid" ] && [ "$pgid" = "$p" ] && [[ "$(cmd_of "$p")" == *serve* ]]; then
      kill -TERM -- "-$pgid" 2>/dev/null || true
    fi
    stop_pid "test service" "$p" "serve"
  done
  stop_pid "fake model" "$(read_pid fake)" "buddy-fake-model.ts"
  local label
  for label in app service fake; do
    alive "$(read_pid "$label")" || rm -f "$(pidfile "$label")"
  done
  if [ "${1:-}" = "clean" ]; then
    if pgrep -f "$APP/Contents/MacOS/" >/dev/null 2>&1 || alive "$(read_pid fake)"; then
      die "a test process still runs; not cleaning"
    fi
    # Only folders named for the test identifier, and the test root. Never the daily identifier's.
    [ "$IDENT" != "$DAILY_IDENT" ] && [[ "$IDENT" == *.buddytest ]] || die "identifier guard failed"
    local d
    for d in "$HOME/Library/Application Support/$IDENT" "$HOME/Library/Caches/$IDENT" "$HOME/Library/WebKit/$IDENT" \
      "$HOME/Library/HTTPStorages/$IDENT" "$HOME/Library/Logs/$IDENT" "$HOME/Library/Saved Application State/$IDENT.savedState" \
      "$HOME/Library/Preferences/$IDENT.plist" "$TEST_ROOT"; do
      if [ -e "$d" ]; then rm -rf -- "$d"; say "removed $d"; fi
    done
  fi
  if [ -f "$RUN/daily-before.txt" ]; then
    say "daily at start: $(cat "$RUN/daily-before.txt")"
  fi
  say "daily now:      $(daily_snapshot)"
}

# --- status --------------------------------------------------------------------------------------------------------

cmd_status() {
  local label pid
  for label in app service fake; do
    pid="$(read_pid "$label")"
    if alive "$pid"; then say "$label: running (pid $pid)"; else say "$label: not running${pid:+ (recorded pid $pid)}"; fi
  done
  if [ -f "$TEST_REG" ]; then
    say "test registration: url=$(reg_field "$TEST_REG" url || echo ?) pid=$(reg_field "$TEST_REG" pid || echo ?)"
  else
    say "test registration: none"
  fi
  say "daily: $(daily_snapshot)"
  say "bundle: $APP"
  say "logs: $RUN/app.log, $APP_LOG_DIR/$NAME.log, $RUN/fake-model.log"
}

case "${1:-}" in
  build) shift; cmd_build "$@" ;;
  start) shift; cmd_start "$@" ;;
  stop) shift; cmd_stop "${1:-}" ;;
  status) cmd_status ;;
  *) sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
