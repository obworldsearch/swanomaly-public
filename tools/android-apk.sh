#!/usr/bin/env bash
# Android APK of the mobile app (ADR 0070), built locally in the Android build image. It is downloaded from the website, not
# from a store: see an internal working paper
#
#   ANDROID_SDK_LICENSE_ACCEPTED=yes EXPO_PUBLIC_SWANOMALY_NETWORK=testnet tools/android-apk.sh   (debug key, never for users)
#   ANDROID_SDK_LICENSE_ACCEPTED=yes EXPO_PUBLIC_SWANOMALY_NETWORK=mainnet \
#     SWANOMALY_ANDROID_KEYS="<folder of the release keystore>" ANDROID_KEYSTORE_PASSWORD=… tools/android-apk.sh
#
# ANDROID_SDK_LICENSE_ACCEPTED records the founder's acceptance of Google's Android SDK licence agreement (FOUNDER_QUEUE);
# without it the build stops before downloading the SDK. EXPO_PUBLIC_SWANOMALY_NETWORK (devnet, testnet or mainnet) says
# which network the APK is for. A mainnet APK is signed with the founder's release keystore only, which this never creates.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
case "${EXPO_PUBLIC_SWANOMALY_NETWORK:-}" in
  devnet | testnet | mainnet) ;;
  *)
    echo "Set EXPO_PUBLIC_SWANOMALY_NETWORK to devnet, testnet or mainnet: it is built into the app." >&2
    exit 2
    ;;
esac
KEYSTORE="${SWANOMALY_ANDROID_KEYS:+$SWANOMALY_ANDROID_KEYS/swanomaly-android-release.jks}"
if [ -n "$KEYSTORE" ] && [ ! -f "$KEYSTORE" ]; then
  echo "No release keystore at $KEYSTORE. Its owner creates it once (docs/runbooks/android-apk.md)." >&2
  exit 2
fi
if [ -z "$KEYSTORE" ] && [ "$EXPO_PUBLIC_SWANOMALY_NETWORK" = mainnet ]; then
  echo "A mainnet APK is signed with the release keystore: set SWANOMALY_ANDROID_KEYS (docs/runbooks/android-apk.md)." >&2
  exit 2
fi
# A relative context: on Git Bash, with path rewriting off, Docker does not understand "/c/...".
(cd "$ROOT" && docker build -t swanomaly-android:1 tools/android)
KEYS=()
if [ -n "${SWANOMALY_ANDROID_KEYS:-}" ]; then
  KEYS=(-v "$SWANOMALY_ANDROID_KEYS:/keys:ro" -e ANDROID_KEYSTORE_PASSWORD)
fi
mkdir -p "$ROOT/target/installers"
# A set of processors, not a share of them: the native build starts one compiler per processor it sees.
exec docker run --rm -i --cpuset-cpus "${SWANOMALY_ANDROID_CPUSET:-0-3}" --memory "${SWANOMALY_DEV_MEMORY:-4g}" \
  -e ANDROID_SDK_LICENSE_ACCEPTED \
  -e EXPO_PUBLIC_SWANOMALY_NETWORK -e EXPO_PUBLIC_SWANOMALY_API \
  "${KEYS[@]}" \
  -v "$ROOT:/src:ro" -v "$ROOT/target/installers:/out" -v swanomaly-android-cache:/cache -v swanomaly-android-sdk:/opt/android-sdk \
  swanomaly-android:1 bash /src/tools/android/build-apk.sh
