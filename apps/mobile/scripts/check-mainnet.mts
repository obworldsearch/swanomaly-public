// Before a mainnet build of the mobile app is published (an internal working paper): does the server the app starts on
// answer as the mainnet? Read-only.
//   node apps/mobile/scripts/check-mainnet.mts [api=MAINNET_API of src/launch.ts]
import { fileURLToPath } from "node:url";

import { addressBytes, encodeAddress } from "../../../packages/wallet/src/address.ts";
import { MAINNET_API } from "../src/launch.ts";

/** A well-formed mainnet address that nobody uses (the key of 32 zero bytes): only the server's answer to it matters. */
export const PROBE = encodeAddress(addressBytes(new Uint8Array(32)), "mainnet");

/** Why the server at `url` is not the mainnet API the app needs; `null` when it is. */
export async function refusal(url: string, doFetch: typeof fetch = fetch): Promise<string | null> {
  if (!/^https:\/\/[a-z0-9.-]+(:\d+)?$/i.test(url)) return "give the API as https://host, with nothing after the host name";
  try {
    const network = await doFetch(`${url}/v1/network`);
    if (!network.ok) return `${url}/v1/network answers ${network.status}`;
    const node = ((await network.json()) as { node?: { chain_id: number; network: string } | null }).node;
    if (!node) return "the server does not say which chain its node follows";
    if (node.chain_id !== 1) return `the server is on chain ${node.chain_id} (${node.network}), not the mainnet (chain 1)`;
    const account = await doFetch(`${url}/v1/address/${PROBE}`);
    if (!account.ok) return `the server does not read a mainnet address: ${account.status} ${await account.text()}`;
  } catch (e) {
    return `the server cannot be reached: ${e instanceof Error ? e.message : String(e)}`;
  }
  return null;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const url = (process.argv[2] ?? MAINNET_API ?? "").replace(/\/+$/, "");
  const why = await refusal(url);
  if (why) {
    console.error(`NOT READY: ${why}.`);
    process.exit(1);
  }
  console.log(`${url} answers as the mainnet (chain 1, swnm addresses).`);
}
