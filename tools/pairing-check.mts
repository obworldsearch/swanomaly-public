// Pairs @swanomaly/pairing (the phone side, TypeScript) with a rig through a running relay: handshake,
// statistics, a stop command and its result, then statistics showing the rig stopped (ADR 0044).
//
//   node tools/pairing-check.mts <relay ws url> <pairing code>
import { Initiator, Kind, RelayClient, decodeEnvelope, keyPairFrom, parseCode, peerFromCode, toHex } from "../packages/pairing/src/index.ts";

const [relay, uri] = process.argv.slice(2);
if (!relay || !uri) {
  console.error("usage: pairing-check.mts <relay ws url> <pairing code>");
  process.exit(2);
}
const code = parseCode(uri);
const client = await RelayClient.connect(relay, crypto.getRandomValues(new Uint8Array(32)));
const peer = peerFromCode(code);
const init = new Initiator(client.mailbox, keyPairFrom(crypto.getRandomValues(new Uint8Array(32))), peer);
client.send(code.mailbox, init.hello);
const { session, finish } = init.finish(decodeEnvelope(await client.receive()));
client.send(code.mailbox, finish);
console.log(`paired with rig ${toHex(code.mailbox)}; pinned key ${toHex(peer.pinned!).slice(0, 16)}…`);

const next = async () => {
  for (;;) {
    const env = decodeEnvelope(await client.receive(10_000));
    if (env.kind === Kind.Data) return session.open(env);
  }
};
const first = await next();
console.log("rig -> phone:", JSON.stringify(first));
client.send(code.mailbox, session.seal({ type: "command", id: 7, action: "stop" }));
let m = await next();
while (m.type !== "command_result") m = await next();
console.log("rig -> phone:", JSON.stringify(m));
m = await next();
while (m.type !== "stats") m = await next();
console.log("rig -> phone:", JSON.stringify(m));
if (m.type !== "stats" || m.status !== "stopped") throw new Error("the rig did not stop");
client.close();
console.log("pairing check passed");
