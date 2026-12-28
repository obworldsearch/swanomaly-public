// The wallet page. The network comes from the deployment (runtime SWANOMALY_NETWORK, devnet, testnet or mainnet);
// the mainnet opens when its SLIP-0044 coin type is fixed (1,000,000): `COIN_TYPE.mainnet` is no longer null.
import { cookies } from "next/headers";
import { connection } from "next/server";

import { COIN_TYPE, type Network } from "@swanomaly/wallet";

import { Gate } from "../components/Frame.tsx";
import { VAULT_FLAG } from "../lib/vaultFlag.ts";
import { Wallet } from "../components/Wallet.tsx";

export default async function Page() {
  await connection();
  const hasVault = (await cookies()).has(VAULT_FLAG);
  const raw = process.env.SWANOMALY_NETWORK ?? "devnet";
  const network: Network | null = raw === "devnet" || raw === "testnet" || (raw === "mainnet" && COIN_TYPE.mainnet !== null) ? raw : null;
  if (network === null) {
    return (
      <section className="w-intro">
        <h1 className="v-h1 is-sm">Not available on {raw}</h1>
        <p className="v-lede">{`The network ${raw} is not one of devnet, testnet or mainnet.`}</p>
      </section>
    );
  }
  return (
    <div className="w-gate">
      {/* Rendered on the server: the page has a title before the vault is read (LCP, §17.8). It steps aside once the wallet is open. */}
      <Gate>
        <h1 className="v-h1 is-sm">Your keys, sealed in this browser</h1>
        <p className="v-lede">Two keys sign every payment, and both stay on this device. One of them is built to resist quantum computers.</p>
      </Gate>
      <Wallet network={network} explorer={process.env.SWANOMALY_EXPLORER ?? null} hasVault={hasVault} />
    </div>
  );
}
