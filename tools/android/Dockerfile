# Android build image for the mobile app's APK (ADR 0070). Separate from the dev image: the
# Android SDK is large and only this build needs it. Debian's OpenJDK 17 (GPL-2.0 with the
# Classpath Exception) builds with Gradle: React Native asks for Java 17, which trixie no longer has, so it comes from bookworm; Google's command-line tools download the SDK packages.
#
# The Android SDK is distributed under Google's Android Software Development Kit License
# Agreement, which must be accepted before `sdkmanager` installs anything. That acceptance is the
# founder's decision (FOUNDER_QUEUE): this image installs nothing from the SDK until the build is
# run with ANDROID_SDK_LICENSE_ACCEPTED=yes, set by him (tools/android-apk.sh passes it through).
FROM node:26.13.1-trixie-slim

# bookworm at a low priority: only what trixie does not have (Java 17) is taken from it.
RUN printf 'deb http://deb.debian.org/debian bookworm main\ndeb http://deb.debian.org/debian-security bookworm-security main\n' > /etc/apt/sources.list.d/bookworm.list \
 && printf 'Package: *\nPin: release n=bookworm\nPin-Priority: 100\n\nPackage: *\nPin: release n=bookworm-security\nPin-Priority: 100\n' > /etc/apt/preferences.d/bookworm \
 && apt-get update \
 && apt-get install -y --no-install-recommends openjdk-17-jdk-headless unzip curl ca-certificates git \
 && rm -rf /var/lib/apt/lists/*

ENV ANDROID_HOME=/opt/android-sdk \
    JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64 \
    GRADLE_USER_HOME=/cache/gradle \
    EXPO_NO_TELEMETRY=1 \
    CI=1
ENV PATH="${ANDROID_HOME}/cmdline-tools/latest/bin:${ANDROID_HOME}/platform-tools:${PATH}"

# Command-line tools (Linux), pinned by the SHA-256 published on developer.android.com/studio (read 2026-11-25).
ARG CMDLINE_TOOLS=commandlinetools-linux-15859902_latest.zip
ARG CMDLINE_TOOLS_SHA256=4e4c464f145a7512b57d088ac6c278c03c9eea610886b35a5e0804e74eedf583
RUN mkdir -p "${ANDROID_HOME}/cmdline-tools" \
 && curl -fsSLo /tmp/tools.zip "https://dl.google.com/android/repository/${CMDLINE_TOOLS}" \
 && echo "${CMDLINE_TOOLS_SHA256}  /tmp/tools.zip" | sha256sum -c - \
 && unzip -q /tmp/tools.zip -d "${ANDROID_HOME}/cmdline-tools" \
 && mv "${ANDROID_HOME}/cmdline-tools/cmdline-tools" "${ANDROID_HOME}/cmdline-tools/latest" \
 && rm /tmp/tools.zip

RUN npm install -g pnpm@12.21.0 && pnpm config --global set store-dir /cache/pnpm-store
WORKDIR /work
