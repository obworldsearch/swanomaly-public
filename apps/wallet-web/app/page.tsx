// The wallet page. The network comes from the deployment (runtime SWANOMALY_NETWORK, devnet, testnet or mainnet);
// the mainnet opens only once its SLIP-0044 coin type is fixed (D-13, §25): `COIN_TYPE.mainnet` is no longer null.
import { cookies } from "next/headers";
import { connection } from "next/server";

import { COIN_TYPE, type Network } from "@swanomaly/wallet";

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
        <h1 className="t-headline">Not available on {raw}</h1>
        <p className="w-lead">{raw === "mainnet" ? "The mainnet key derivation needs a SLIP-0044 coin type, which is still open (D-13)." : `The network ${raw} is not one of devnet, testnet or mainnet.`}</p>
      </section>
    );
  }
  return (
    <>
      {/* Rendered on the server: the page has a title before the vault is read (LCP, §17.8). It steps aside once the wallet is open. */}
      <header className="w-intro">
        <span className="w-eyebrow">Swanomaly · {network}</span>
        <h1 className="t-headline">Your keys, sealed in this browser</h1>
        <p className="w-lead">Keys and signing never leave this device. The recovery phrase is encrypted before it is stored.</p>
      </header>
      <Wallet network={network} explorer={process.env.SWANOMALY_EXPLORER ?? null} hasVault={hasVault} />
    </>
  );
}
