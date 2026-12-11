#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Run the app's device tests on a connected emulator against a Navidrome on this machine.
# The emulator reaches this machine's 127.0.0.1 as 10.0.2.2. Screenshots end up in
# android/app/build/outputs/connected_android_test_additional_output.
#
#   scripts/android-device-test.sh      (starts the servers with scripts/e2e-servers.sh)
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -z "${INFRASONIC_E2E_SERVERS:-}" ]; then
  exec scripts/e2e-servers.sh "$0" "$@"
fi
url=$(tr ';' '\n' <<<"$INFRASONIC_E2E_SERVERS" | sed -n 's/^navidrome=//p' | sed 's#//127\.0\.0\.1:#//10.0.2.2:#')
abi=$(adb shell getprop ro.product.cpu.abi | tr -d '\r')
cd android
# The visualizer logs a lot; a larger buffer keeps what a crash said until the end.
adb logcat -G 16M || true
adb logcat -c || true
# What used this machine's memory, and how busy it was: the emulator dropped the connection
# ("device offline", "status -1") when the machine swapped.
mkdir -p app/build/reports
ps -eo rss,comm --sort=-rss | head -12 >app/build/reports/host-vmstat.txt || true
vmstat -t 5 >>app/build/reports/host-vmstat.txt 2>&1 &
vmstat=$!
status=0
./gradlew :app:connectedGithubDebugAndroidTest --console=plain \
  -Pinfrasonic.abis="$abi" \
  -Pandroid.testInstrumentationRunnerArguments.server="$url" "$@" || status=$?
kill "$vmstat" 2>/dev/null || true
if [ "$status" -ne 0 ]; then
  # All of the device's log, in the artifact next to the test report.
  timeout 120 adb logcat -d -b all -v threadtime >app/build/reports/device-logcat.txt 2>&1 || true
  echo "--- this machine, every 5 s until the end (host-vmstat.txt) ---"
  tail -25 app/build/reports/host-vmstat.txt || true
  # Show which test failed and why in the log; the HTML report is only in the artifact.
  find app/build/outputs/androidTest-results -name '*.xml' -exec \
    sed -n -e '/<testcase/p' -e '/<failure/,/<\/failure>/p' {} + | grep -v '<testcase.*/>$' | head -120 || true
  # adb waits for a device without end; an emulator that crashed is gone for good.
  # The end of the app's log: what it did last, and the screen's tree a failed test printed.
  echo "--- logcat (app) ---"
  timeout 60 adb logcat -d -v brief 'infrasonic:*' '*:S' | grep -v -e 'wgpu' -e 'hyper_util' -e 'reqwest' | tail -300 || true
  echo "--- logcat (what had the focus when a TV test failed, the screen when AppTest failed) ---"
  timeout 60 adb logcat -d -v brief 'TvRemoteTest:*' 'TvPlayerTest:*' 'AppTest:*' '*:S' | tail -400 || true
  echo "--- logcat (crashes, ANRs, the app's process) ---"
  timeout 60 adb logcat -d -v brief 'AndroidRuntime:E' 'DEBUG:*' 'libc:*' 'ActivityManager:*' 'ActivityTaskManager:W' \
    'TestRunner:*' 'lowmemorykiller:*' 'lmkd:*' '*:S' |
    grep -E -e 'AndroidRuntime|DEBUG|libc|TestRunner|ANR|infrasonic|lowmemorykiller|lmkd' | grep -v -E '^E/TestRunner.*\s+at ' |
    tail -150 || true
fi
exit "$status"
