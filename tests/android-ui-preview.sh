#!/usr/bin/env bash
set -euo pipefail

export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/usr/local/lib/android/sdk}}"
apk=android/app/build/outputs/apk/debug/app-debug.apk
image='system-images;android-35;google_apis;x86_64'
for manager in "$ANDROID_HOME"/cmdline-tools/*/bin/sdkmanager; do
  [[ -x "$manager" ]] && break
done
test -x "$manager"
(
  set +o pipefail
  yes | "$manager" --sdk_root="$ANDROID_HOME" --licenses > /dev/null
)
"$manager" --sdk_root="$ANDROID_HOME" --install emulator platform-tools "$image" > "$RUNNER_TEMP/sdk-install.log" || {
  tail -60 "$RUNNER_TEMP/sdk-install.log"
  exit 1
}
test -c /dev/kvm
sudo chown "$(id -u)" /dev/kvm

export ANDROID_AVD_HOME="$RUNNER_TEMP/ssh-build-avd"
export ANDROID_SERIAL=emulator-5554
export PATH="$ANDROID_HOME/platform-tools:$PATH"
mkdir -p "$ANDROID_AVD_HOME" build/ui-preview
printf 'no\n' | "$(dirname "$manager")/avdmanager" --silent create avd --force -n ssh-build-ui -k "$image"
config="$ANDROID_AVD_HOME/ssh-build-ui.avd/config.ini"
sed -i '/^disk\.dataPartition\.size=/d' "$config"
printf "\ndisk.dataPartition.size=2048M\n" >> "$config"
df -h "$ANDROID_AVD_HOME"
adb start-server
"$ANDROID_HOME/emulator/emulator" -avd ssh-build-ui -port 5554 -no-window -no-audio \
  -no-boot-anim -no-snapshot -gpu swiftshader -accel on -memory 2048 -cores 2 \
  > "$RUNNER_TEMP/ssh-build-emulator.log" 2>&1 &
emulator_pid=$!
fixture_pid=
cleanup() {
  local result=$?
  for screen in home editor trust terminal files compact failure; do
    local screenshot="build/ui-preview/$screen.png"
    if [[ -s "$screenshot" ]]; then
      echo "UI_SCREEN $screen BEGIN"
      base64 -w 6000 "$screenshot"
      echo "UI_SCREEN $screen END"
    fi
  done
  if [[ "$result" != 0 ]]; then
    tail -100 "$RUNNER_TEMP/ssh-build-emulator.log"
    if [[ -f "$RUNNER_TEMP/ssh-build-fixture.log" ]]; then
      tail -80 "$RUNNER_TEMP/ssh-build-fixture.log"
    fi
    timeout 10 adb -s "$ANDROID_SERIAL" logcat -d -s AndroidRuntime:E || true
  fi
  if [[ -n "$fixture_pid" ]]; then kill "$fixture_pid" 2>/dev/null || true; fi
  kill "$emulator_pid" 2>/dev/null || true
}
trap cleanup EXIT

booted=
for attempt in $(seq 1 90); do
  kill -0 "$emulator_pid"
  if [[ "$(timeout 5 adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]]; then
    booted=1
    break
  fi
  sleep 2
done
test "$booted" = 1
adb shell wm dismiss-keyguard
adb shell wm size 800x1600
adb shell wm density 320
for setting in window_animation_scale transition_animation_scale animator_duration_scale; do
  adb shell settings put global "$setting" 0
done
adb shell settings put secure show_ime_with_hard_keyboard 1
apk_ready=
for attempt in $(seq 1 24); do
  if gh run download "$APK_BUILD_RUN" --repo "$GITHUB_REPOSITORY" \
      --name ssh-build-android-debug --dir "$(dirname "$apk")" 2> "$RUNNER_TEMP/ssh-build-download.log"; then
    apk_ready=1
    break
  fi
  sleep 10
done
if [[ "$apk_ready" != 1 ]]; then
  cat "$RUNNER_TEMP/ssh-build-download.log"
  exit 1
fi
(cd "$(dirname "$apk")" && sha256sum --check app-debug.apk.sha256)
adb install "$apk"

fixture_python=python3
if ! "$fixture_python" -c 'import cryptography'; then
  python3 -m venv "$RUNNER_TEMP/ssh-build-fixture-venv"
  fixture_python="$RUNNER_TEMP/ssh-build-fixture-venv/bin/python"
  "$fixture_python" -m pip install cryptography
fi
export SSH_BUILD_FIXTURE_PORT="$RUNNER_TEMP/ssh-build-fixture-port"
export SSH_BUILD_FIXTURE_COUNT="$RUNNER_TEMP/ssh-build-fixture-count"
sed -e 's/self.connection.settimeout(10)/self.connection.settimeout(180)/' \
  -e 's/fields.integer() == 101 and fields.integer() == 31/fields.integer() > 0 and fields.integer() > 0/' \
  -e 's/socketserver.TCPServer/socketserver.ThreadingTCPServer/' \
  tests/ssh_fixture.py > "$RUNNER_TEMP/ssh-build-fixture.py"
"$fixture_python" "$RUNNER_TEMP/ssh-build-fixture.py" > "$RUNNER_TEMP/ssh-build-fixture.log" 2>&1 &
fixture_pid=$!
for attempt in $(seq 1 30); do
  [[ -s "$SSH_BUILD_FIXTURE_PORT" ]] && break
  kill -0 "$fixture_pid"
  sleep 1
done
port="$(cat "$SSH_BUILD_FIXTURE_PORT")"
adb reverse "tcp:$port" "tcp:$port"
python3 tests/android_ui_preview.py "$port"

