// Reads every public route of a Swanomaly API with @swanomaly/sdk, then waits for one block on the stream. Read-only: no key, no
// transaction (sending one is tools/exchange-demo.mts). Run from a checkout of the repository:
//   node packages/sdk/examples/quickstart.ts [api=http://127.0.0.1:38550]
import { fetchAiHistory } from "../src/ai-history.ts";
import { ApiError, createClient, networkHistory, oneIn, parseStreamMessage } from "../src/index.ts";

const api = process.argv[2] ?? "http://127.0.0.1:38550";
const client = createClient({ baseUrl: api });
const say = (name: string, value: string) => console.log(`${name.padEnd(14)}${value}`);
const coins = (cygnets: number) => `${(cygnets / 100_000_000).toFixed(8)} SWNM`;

const status = await client.status();
say("status", `height ${status.height}, tip ${status.hash.slice(0, 16)}…`);
const network = await client.network();
say("network", network.node ? `${network.node.network}, chain id ${network.node.chain_id}, ${network.node.peers} peers` : "the node did not answer");

const blocks = await client.blocks({ limit: 5 });
const latest = blocks[0];
if (!latest) throw new Error("no block yet");
const detail = await client.block(latest.height);
say("block", `${latest.height} by ${latest.miner.slice(0, 20)}…, rarity ${oneIn(latest.rarity_bits)}, ${detail.transactions.length} transactions`);

const account = await client.account(latest.miner);
say("account", `balance ${coins(account.balance)}, spendable ${coins(account.spendable)}`);
say("history", `${(await client.addressTransactions(latest.miner, 5)).length} transactions of the miner (mining rewards are not transactions)`);
const rewards = await client.rewards(latest.miner, { limit: 5 });
say("rewards", `${rewards.blocks.length} blocks, ${rewards.shares.length} share payments`);

const supply = await client.supply();
say("supply", `${coins(supply.total_supply)} of ${coins(supply.max_supply)}`);
say("tables", `${(await client.tables()).length} in the registry`);
say("proofs", `${(await client.proofs(latest.height, 1)).length} block to re-check`);
say("sponsorships", `${(await client.sponsorships()).length} running`);
say("contribution", (await client.contribution()).published ? "published" : "not published");
const history = await networkHistory(api);
say("addresses", `${history.total} seen on the chain`);

say("ai history", (await fetchAiHistory(api)) ? "read" : "not served");
const ai = await client.ai();
const model = ai.models[0];
if (model) {
  const weights = await client.aiWeights(model.table_id);
  say("ai", `${ai.models.length} models; ${model.code} version ${model.version}, ${weights.weights.length} weights at block ${weights.height}`);
}

try {
  await client.transaction("0".repeat(64));
} catch (e) {
  if (!(e instanceof ApiError)) throw e;
  say("errors", `an unknown transaction answers ${e.status} "${e.message}"`);
}

// The stream replays from a height, then goes live.
const message = await new Promise<string>((resolve, reject) => {
  const socket = new WebSocket(client.streamUrl(latest.height));
  const timer = setTimeout(() => reject(new Error("no message on the stream within 30 s")), 30_000);
  socket.onmessage = (m) => {
    clearTimeout(timer);
    socket.close();
    resolve(String(m.data));
  };
  socket.onerror = () => reject(new Error("the stream could not be opened"));
});
const first = parseStreamMessage(message);
say("stream", first.kind === "block" ? `block ${first.block.height}` : `rolled back to ${first.height}`);
console.log("ALL ANSWERED");
