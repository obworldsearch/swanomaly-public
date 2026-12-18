#!/usr/bin/env bash
# Android APK of the mobile app (ADR 0070), built locally in the Android build image.
#
#   ANDROID_SDK_LICENSE_ACCEPTED=yes tools/android-apk.sh                 (debug-keystore signed)
#   ANDROID_SDK_LICENSE_ACCEPTED=yes ANDROID_KEYSTORE_PASSWORD=… \
#     SWANOMALY_ANDROID_KEYS="$HOME/.swanomaly/android-keys" tools/android-apk.sh   (our release key)
#
# The first variable records the founder's acceptance of Google's Android SDK licence agreement
# (FOUNDER_QUEUE); without it the build stops before downloading the SDK.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
docker build -t swanomaly-android:1 "$ROOT/tools/android"
KEYS=()
if [ -n "${SWANOMALY_ANDROID_KEYS:-}" ]; then
  mkdir -p "$SWANOMALY_ANDROID_KEYS"
  KEYS=(-v "$SWANOMALY_ANDROID_KEYS:/keys" -e ANDROID_KEYSTORE_PASSWORD)
fi
exec docker run --rm -i --cpus "${SWANOMALY_DEV_CPUS:-3}" --memory "${SWANOMALY_DEV_MEMORY:-4g}" \
  -e ANDROID_SDK_LICENSE_ACCEPTED \
  "${KEYS[@]}" \
  -v "$ROOT:/work" -v swanomaly-android-cache:/cache \
  swanomaly-android:1 bash /work/tools/android/build-apk.sh
