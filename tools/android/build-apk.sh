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
: "${EXPO_PUBLIC_SWANOMALY_NETWORK:?say which network the app is for (devnet, testnet or mainnet)}"
export EXPO_PUBLIC_SWANOMALY_NETWORK
if [ -n "${EXPO_PUBLIC_SWANOMALY_API:-}" ]; then
  [ "$EXPO_PUBLIC_SWANOMALY_NETWORK" = devnet ] || { echo "EXPO_PUBLIC_SWANOMALY_API is for devnet trial builds only" >&2; exit 2; }
  export EXPO_PUBLIC_SWANOMALY_API
fi
# Not a pipe: "yes" dies of the broken pipe, and with pipefail that would end the build here.
sdkmanager --licenses < <(yes) >/dev/null
# The versions React Native 0.88 asks for (node_modules/react-native/gradle/libs.versions.toml; CMake: ReactAndroid's default).
sdkmanager --install "platform-tools" "platforms;android-37.0" "build-tools;37.0.0" "ndk;27.1.12297006" "cmake;3.30.5" >/dev/null

# The sources are mounted read-only and built from a copy: the checkout keeps its own node_modules, and the generated native
# project disappears with the container.
mkdir -p /build
tar -C /src --exclude=node_modules --exclude=target --exclude=.git --exclude=.next --exclude=.turbo --exclude=dist -cf - . | tar -C /build -xf -
cd /build
pnpm install --frozen-lockfile --filter "@swanomaly/mobile..."
pnpm --filter @swanomaly/design-tokens build
VERSION="$(node -p "require('./apps/mobile/app.json').expo.version")"
OUT="/out/$VERSION"
mkdir -p "$OUT"

cd apps/mobile
# The native project is generated, never committed (apps/mobile/android is ignored).
pnpm exec expo prebuild --platform android --no-install --clean
cd android

# A devnet build is a trial: it installs beside the real app under its own name and identifier, and it may talk to a test
# network over plain HTTP. Neither is ever true of a testnet or mainnet build.
if [ "$EXPO_PUBLIC_SWANOMALY_NETWORK" = devnet ]; then
  sed -i "s/applicationId ['\"]org\.swanomaly\.app['\"]/&\n        applicationIdSuffix '.test'/" app/build.gradle
  sed -i 's|<string name="app_name">[^<]*</string>|<string name="app_name">Swanomaly TEST</string>|' app/src/main/res/values/strings.xml
  sed -i 's|<application |<application android:usesCleartextTraffic="true" |' app/src/main/AndroidManifest.xml
  grep -q "applicationIdSuffix '.test'" app/build.gradle && grep -q "Swanomaly TEST" app/src/main/res/values/strings.xml &&
    grep -q 'usesCleartextTraffic="true"' app/src/main/AndroidManifest.xml || { echo "the generated project changed: the trial marks were not applied" >&2; exit 1; }
fi

SIGN=()
KEY_NOTE="-debugkey"
if [ -d /keys ]; then
  KS=/keys/swanomaly-android-release.jks
  [ -f "$KS" ] || { echo "no release keystore at $KS: it is never created here (docs/runbooks/android-apk.md)" >&2; exit 2; }
  : "${ANDROID_KEYSTORE_PASSWORD:?set ANDROID_KEYSTORE_PASSWORD for the release keystore}"
  KEY_NOTE=""
  SIGN=(
    "-Pandroid.injected.signing.store.file=$KS"
    "-Pandroid.injected.signing.store.password=$ANDROID_KEYSTORE_PASSWORD"
    "-Pandroid.injected.signing.key.alias=swanomaly"
    "-Pandroid.injected.signing.key.password=$ANDROID_KEYSTORE_PASSWORD"
  )
elif [ "$EXPO_PUBLIC_SWANOMALY_NETWORK" = mainnet ]; then
  echo "a mainnet APK is never signed with the debug key" >&2
  exit 2
fi
NAME="swanomaly-$VERSION-$EXPO_PUBLIC_SWANOMALY_NETWORK$KEY_NOTE.apk"
# Phones only (ARM): the x86 libraries of emulators would double the download.
# Memory stays within the container's 4 GB: two workers, Kotlin compiled inside Gradle. No Java is ever downloaded.
./gradlew --no-daemon -Dorg.gradle.jvmargs=-Xmx2g -Dorg.gradle.workers.max=2 -Dorg.gradle.java.installations.auto-download=false \
  -Pkotlin.compiler.execution.strategy=in-process assembleRelease -PreactNativeArchitectures=armeabi-v7a,arm64-v8a "${SIGN[@]}"
cp app/build/outputs/apk/release/app-release.apk "$OUT/$NAME"
"$ANDROID_HOME/build-tools/37.0.0/apksigner" verify --print-certs "$OUT/$NAME" | head -5
# Published next to the file: the SHA-256 a person compares after downloading.
(cd "$OUT" && sha256sum "$NAME" | tee "$NAME.sha256")
