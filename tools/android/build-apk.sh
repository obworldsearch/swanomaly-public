#!/usr/bin/env bash
# Builds the Android APK inside the Android build image (ADR 0070); called by tools/android-apk.sh.
# Signed with our own release keystore when /keys holds one (created there on first use, outside the
# repository), else with the debug keystore of the Expo template. No Google Play account involved.
set -euo pipefail
if [ "${ANDROID_SDK_LICENSE_ACCEPTED:-}" != "yes" ]; then
  echo "The Android SDK needs Google's licence agreement accepted first (FOUNDER_QUEUE, ADR 0070)." >&2
  echo "Read it with: sdkmanager --licenses, then run again with ANDROID_SDK_LICENSE_ACCEPTED=yes." >&2
  exit 3
fi
yes | sdkmanager --licenses >/dev/null
sdkmanager --install "platform-tools" "platforms;android-36" "build-tools;36.0.0" >/dev/null

cd /work
pnpm install --frozen-lockfile
pnpm --filter @swanomaly/design-tokens build
VERSION="$(node -p "require('./apps/mobile/app.json').expo.version")"
OUT="/work/target/installers/$VERSION"
mkdir -p "$OUT"

cd apps/mobile
# The native project is generated, never committed (apps/mobile/android is ignored).
pnpm exec expo prebuild --platform android --no-install --clean
cd android

SIGN=()
if [ -d /keys ]; then
  KS=/keys/swanomaly-android-release.jks
  : "${ANDROID_KEYSTORE_PASSWORD:?set ANDROID_KEYSTORE_PASSWORD for the release keystore}"
  if [ ! -f "$KS" ]; then
    keytool -genkeypair -noprompt -keystore "$KS" -storetype PKCS12 -alias swanomaly -keyalg RSA -keysize 4096 \
      -validity 10950 -dname "CN=Swanomaly" -storepass "$ANDROID_KEYSTORE_PASSWORD" -keypass "$ANDROID_KEYSTORE_PASSWORD"
    echo "created the release keystore $KS: back it up offline; losing it means users must reinstall"
  fi
  SIGN=(
    "-Pandroid.injected.signing.store.file=$KS"
    "-Pandroid.injected.signing.store.password=$ANDROID_KEYSTORE_PASSWORD"
    "-Pandroid.injected.signing.key.alias=swanomaly"
    "-Pandroid.injected.signing.key.password=$ANDROID_KEYSTORE_PASSWORD"
  )
fi
./gradlew --no-daemon -Dorg.gradle.jvmargs=-Xmx2g assembleRelease "${SIGN[@]}"
cp app/build/outputs/apk/release/app-release.apk "$OUT/swanomaly-$VERSION.apk"
"$ANDROID_HOME/build-tools/36.0.0/apksigner" verify --print-certs "$OUT/swanomaly-$VERSION.apk" | head -5
sha256sum "$OUT/swanomaly-$VERSION.apk"
