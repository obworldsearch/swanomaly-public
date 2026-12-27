// Storage and confirmation per platform (ADR 0044). iOS and Android: the recovery phrase in the
// Keychain or Keystore behind biometrics or the device passcode, commands confirmed with
// biometrics. Web (screen checks only): the phrase in the @swanomaly/wallet password vault.
import * as LocalAuthentication from "expo-local-authentication";
import * as SecureStore from "expo-secure-store";
import { Platform } from "react-native";

import { type VaultRecord, deviceLockRequired, lockWithPassword, unlock } from "@swanomaly/wallet";

export const isWeb = Platform.OS === "web";

/** Plain settings and non-wallet keys (relay and Noise keys, paired rigs). */
export const kv = {
  async get(key: string): Promise<string | null> {
    if (isWeb) {
      try {
        return globalThis.localStorage?.getItem(`swanomaly.${key}`) ?? null;
      } catch {
        return null;
      }
    }
    return SecureStore.getItemAsync(key);
  },
  async set(key: string, value: string): Promise<void> {
    if (isWeb) {
      try {
        globalThis.localStorage?.setItem(`swanomaly.${key}`, value);
      } catch {
        // Storage blocked: settings last for this visit only.
      }
      return;
    }
    // The rig keys stay on this device: not in a backup that another device could restore (review 2026-12-19, F9).
    await SecureStore.setItemAsync(key, value, { keychainAccessible: SecureStore.WHEN_UNLOCKED_THIS_DEVICE_ONLY });
  },
  async remove(key: string): Promise<void> {
    if (isWeb) {
      try {
        globalThis.localStorage?.removeItem(`swanomaly.${key}`);
      } catch {
        // Nothing stored.
      }
      return;
    }
    await SecureStore.deleteItemAsync(key);
  },
};

const PHRASE = (network: string) => `phrase-${network}`;

const LOCK = (network: string) => `lock-${network}`;

/** Whether opening the wallet asks for the device's biometrics or passcode (a phone); on the web the password is always asked. */
export async function deviceLockOn(network: string): Promise<boolean> {
  return isWeb ? true : deviceLockRequired(await kv.get(LOCK(network)));
}

/**
 * Saves the phrase: behind biometrics or the passcode on a phone (optional: `deviceLock` false stores it in the secure storage
 * without the prompt), under a password on the web.
 */
export async function savePhrase(network: string, phrase: string, password: string | null, deviceLock = true): Promise<void> {
  if (isWeb) {
    if (!password) throw new Error("a password is needed on the web");
    await kv.set(PHRASE(network), JSON.stringify(await lockWithPassword(phrase, password)));
    return;
  }
  await kv.set(LOCK(network), deviceLock ? "on" : "off");
  await SecureStore.setItemAsync(PHRASE(network), phrase, {
    requireAuthentication: deviceLock,
    keychainAccessible: SecureStore.WHEN_UNLOCKED_THIS_DEVICE_ONLY,
    authenticationPrompt: "Protect your Swanomaly wallet",
  });
}

/** Reads the phrase: the system asks for biometrics on a phone; the web asks for the password. */
export async function readPhrase(network: string, password: string | null): Promise<string | null> {
  if (isWeb) {
    const raw = await kv.get(PHRASE(network));
    if (!raw) return null;
    if (!password) throw new Error("enter the password");
    return unlock(JSON.parse(raw) as VaultRecord, password);
  }
  return SecureStore.getItemAsync(PHRASE(network), { requireAuthentication: await deviceLockOn(network), authenticationPrompt: "Unlock your Swanomaly wallet" });
}

export async function hasPhrase(network: string): Promise<boolean> {
  if (isWeb) return (await kv.get(PHRASE(network))) !== null;
  // Reading would prompt; the address saved at creation tells that a wallet exists.
  return (await kv.get(`address-${network}`)) !== null;
}

export async function forgetPhrase(network: string): Promise<void> {
  await kv.remove(PHRASE(network));
  await kv.remove(`address-${network}`);
  await kv.remove(LOCK(network));
}

/** Whether this phone can keep the phrase behind a fingerprint or face (a password does it on the web). */
export const canDeviceLock = (): boolean => isWeb || SecureStore.canUseBiometricAuthentication();

/** Biometric confirmation before a rig command or a payment (§17.4). On the web: always true. */
export async function confirmWithBiometrics(reason: string): Promise<boolean> {
  if (isWeb) return true;
  const r = await LocalAuthentication.authenticateAsync({ promptMessage: reason, disableDeviceFallback: false });
  return r.success;
}
