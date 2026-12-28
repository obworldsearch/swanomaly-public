# Swanomaly (SWNM): proof of work made of scientific simulations

**White paper, version 1.0, 28 December 2026**

This paper describes the rules of the Swanomaly mainnet, which has been running since 27 December 2026, as they stand at the date above, and what the project
plans next. Its numbers come from the protocol parameters, from the project's decision records or from the public chain. Where something is not decided or not
measured, the text says so. Nothing in this paper is an offer to sell anything, a promise of a price, a return or a listing, or investment advice.

---

## 1. Summary

Swanomaly is a blockchain secured by proof of work. In most proof-of-work systems the work is a hash search whose only purpose
is to be expensive. In Swanomaly the work is a scientific simulation.

Each block, the protocol draws one simulation table at random. A table is a simulator of one scenario: a tropical cyclone, a geomagnetic
storm, a stellar superflare, a market crash and so on. A miner starts an attempt from a seed derived from the block template and a
nonce, and runs the simulator. The run gives a score, which says how extreme the simulated event is, and a trace digest, which is the
fingerprint of the whole run. The digest becomes a lottery ticket: a block is won when the ticket is low enough. A ticket cannot be had
without running the simulation, every valid run has the same chance, and more computing power means more simulated events.

Everything that decides whether a block is valid can be recomputed by anyone. The simulators use fixed-point integer
arithmetic and are designed to give identical results on every machine. The winning attempt is public: its nonce is in the block header, and
every full node replays it, and every paid share, before it accepts the block. No trusted third party sits in the validity path:
any node checks any block itself.

The coin, SWNM, is capped at 20,000,000 units. It is created only by mining, block by block, with a subsidy that starts at
10 SWNM and halves every 1,000,000 blocks. Ten per cent of each subsidy goes to a Development Fund that pays for the project;
ninety per cent goes to miners. One per cent of the supply is set aside for people who help test the network.

Each block also advances two small machine-learning models by one step each: the model of the table it was won on, and one model that belongs to no
mined table. Training is deterministic and part of block
validity: every full node computes the same steps while it checks the block. The mining work does not compute them. A model never decides anything: it does not change which blocks are valid,
who is paid, or what counts as a discovery.

Simulations are not forecasts. A simulated event is a statement about a model, not about the real world.

Where the project is going: organizations that need simulations will be able to sponsor research campaigns in SWNM, and the miners who run them will earn more for
it (section 11).

## 2. The idea

A proof-of-work chain needs work that is hard to produce and cheap to check. Swanomaly keeps that property and changes what the
work is.

- **The work is a deterministic scientific simulation.** One attempt is one run of a table's simulator, started from a seed
  that is a function of the block template and a nonce. The run is deterministic: the same seed gives the same trace, the same
  score and the same trace digest on every machine.
- **The score is how extreme the simulated event is.** Each table defines one extreme statistic, for example the largest
  24-hour rain accumulation in any cell, or the largest one-day drawdown of a market.
- **Anyone can replay and re-check.** A block header carries the winning nonce and the trace digest. A node, or any curious
  reader with the table's engine, runs the simulator on that nonce and compares the result with the header. A replay costs one
  simulator run.
- **Attempts are public by design.** Because anyone can replay a winning attempt, a table whose output should not be published
  is not mined. Health, biology, chemistry and cyber subjects stay at population, system or aggregate level; no table
  gives instructions or content that could help anyone cause harm.

What the network produces is a public, reproducible stream of simulated extreme events, drawn across many scientific domains,
together with a ledger that pays the people who computed them. What the project does with those events is described in
section 8 and is deliberately kept outside the protocol.

## 3. The tables

The catalogue holds 228 tables across 29 domains. The genesis opened seven of them to mining: the tables whose small model learns a modest pattern on real public
data (section 7.4). The Table Council withdrew one, extreme rainfall (ATM-03), at block 302, so six are drawn today. Each has a processor engine and an NVIDIA GPU
engine, and the miner packages carry both. The six have the same base draw weight, 100, so each is drawn about one block in six.

| Code | Scenario | What is simulated | Extreme statistic |
| --- | --- | --- | --- |
| ATM-03 (withdrawn) | Extreme rainfall | A statistical space-time rain generator (storms and rain cells), not convective physics | Largest 24-hour accumulation in any cell |
| ATM-04 | Tropical cyclone intensity | A reduced model of cyclone intensity in a synthetic random environment | Maximum sustained wind |
| SWX-01 | Geomagnetic superstorm | Solar wind coupling to the magnetosphere with stochastic coronal mass ejections | Deepest value of a geomagnetic storm index |
| SWX-04 | Ionospheric blackout | Radio absorption in the ionosphere caused by random solar flares | Outage area times duration over a window |
| SPA-06 | Superflare | A stochastic model of a star that stores magnetic energy steadily and releases it in random flares | Flare energy |
| FIN-01 | Market crash | A synthetic index with two switching groups of traders; no order book and no real market | Largest one-day drawdown |
| PHY-12 | Dimuon bump search | A binned spectrum of dimuon invariant mass with a smooth background | Largest local significance of an excess |

The six tables span five domains: atmosphere, space weather, space, finance and particle physics. No table helps anyone cause harm. Because winning attempts are public,
each table's output is reviewed with that in mind, and a table that fails the review is not mined. The simulators are not the learning tasks: SWX-04 and SPA-06
carry vetting tasks on public candidate lists that are not the physics of their tables (section 7.4). A withdrawn table is no longer drawn, its blocks stay on the chain
and can still be replayed, and its model stops training.

The registry holds one more entry, SPA-10, which is not a mined table. It has a draw weight of 0, so it is never drawn: it has no simulator, no engine, no
package, no attempts, no shares, no reward and no sponsorship. It exists only to train a model of its own (section 7.4).

The set of tables was written at the genesis. No transaction adds a table or a new version of one, not even one signed with the Table Council keys
(section 9): a table can only be played with its simulator and rarity curve, which are node software, so a table drawn on a node that lacks them would stop
the chain. A new table, or a new version, takes a coordinated software upgrade (section 9). A table is a
signed package: its manifest hash and package hash are named in the registry entry, so a node can tell whether an engine is
the one the chain names. The simulators forbid floating-point arithmetic and draw their randomness only from the project's own
deterministic generator. Each table has 1,000 golden test vectors that every engine must reproduce bit for bit. In the project's checks before the launch, the reference simulator and the processor and NVIDIA engines of every launch table reproduced all 1,000 vectors on one Linux machine and on one Windows laptop (the NVIDIA engines on one RTX 50 card). The project has not run them on other hardware, operating systems or GPU generations (section 12). The processor
reference engine is the only one that decides validity, and a GPU engine is a miner-side accelerator that never decides
anything.

## 4. How a block is mined and verified

### 4.1 The draw

The table for block h is fixed as soon as block h-1 is known. The protocol hashes the six previous block hashes into a beacon,
derives a uniform integer from it, and picks a table in proportion to its draw weight. Miners cannot choose the table, and the
miner of block h-1 cannot steer the draw of block h. Every miner in the world works on the same table for that block, and the
next block draws again.

Draw weight is the base weight of the table plus any weight bought through table sponsorship (section 6.7). Sponsorship is
capped: the weight added to one table by sponsors is at most 5% of the total draw weight, and all sponsorships together at most 40%.

### 4.2 An attempt

1. A miner fetches a block template from a node. The template names the miner's own reward address, so work cannot be
   redirected to another address.
2. For each attempt the miner picks a nonce. The seed is a keyed hash (BLAKE3) of the template hash and the nonce.
3. The table's simulator runs from the seed and returns a score S (how extreme the event is) and a trace digest D, the hash of
   the run's checkpoints.
4. The ticket is the hash of D and the template hash, read as a number.

### 4.3 Winning a block, and shares

The ticket decides. Every valid run, that is every run whose score is above zero, is one ticket, and a block is won when the ticket is
below a target set by the block's difficulty L, in bits. The probability that one ticket wins is about 2^-L, whichever table is drawn, so a
miner wins blocks in proportion to the simulations it runs.

This rule applies from block 300. In blocks 1 to 299 the difficulty was split in two: the score also had to reach a rarity threshold of
the table, and the ticket carried the rest. Nodes still check those blocks with the rule they were mined under (section 9).

A **share** is a near-winning attempt: its ticket may be 6 bits easier than a block's, so shares are 2^6 = 64 times easier to find. Shares
let a miner be rewarded without finding a block, with or without a pool. Shares of a round are not on the chain until a block includes them.
A block lists at most 128 shares of its own round (the same height and the same parent block), and every listed share is
checked. Each listed share is worth 1/1,024 of the share pool: half of it goes to the miner who computed the share and half to
the builder of the block that lists it. What is not paid stays in the pool. A share that the block of its round does not list is
never paid.

### 4.4 Replay: how a node accepts a block

A full node accepts a block at height h only when the ordinary structural, transaction, fee, timestamp and difficulty checks
pass and the replay succeeds:

1. the nonce in the header gives the seed, the node runs the engine of the drawn table and version, and obtains D and S;
2. S is above zero (for a block before block 300, S reaches the rarity threshold of its table);
3. the ticket is below the target of the block's difficulty;
4. D equals the trace digest in the header;
5. every paid share named in the block is replayed the same way, against the template of its own round; a block that carries
   more than 128 shares is invalid before any replay.

The node never trusts anyone's claim about D, S or the ticket. A miner who builds a block with a false share loses the block,
because the block is invalid. Header-first synchronisation replays one winning attempt per header, so a new node can verify
the whole header chain itself without a trusted checkpoint.

The cost of replay is bounded by construction: one simulator run for the winning attempt and at most 128 for the shares. On the slowest table, ATM-04, one run
takes about 22 milliseconds of one processor thread, measured on one laptop. The other tables take less.

### 4.4.1 What the header carries

Besides the usual version, chain id, height, parent hash, timestamp, table id and version, difficulty and rarity levels (the rarity level is 0 since block 300), state
and transaction roots and the miner address, the header carries the nonce of the winning attempt (32 bytes) and the trace
digest. A block is at most 2,000,000 bytes.

### 4.5 Difficulty, time and finality

- **Block time.** The target is 120 seconds, 720 blocks a day.
- **Difficulty.** Total difficulty L is adjusted block by block with an exponential rule whose half-life is 1,200 seconds on the
  mainnet (3,600 seconds on the closed testnet): fast blocks raise it, slow blocks lower it. L is bounded between 12 and 160 bits.
  On the mainnet, if a block is more than 600 seconds late, the next block is mined at a lower difficulty: one bit less for every
  300 seconds of waiting. The chain started at 17 bits.
- **One table should not be cheaper than another.** Each table has a work offset, within 8 bits, set from the measured cost of its
  attempts, and a small self-correcting term that moves work between tables when blocks of one table come slower or faster
  than target. The aim is that expected work per block, and so pay per unit of computing time, does not depend on which table
  is drawn.
- **Time rules.** A block's timestamp must exceed the median of the previous 11 timestamps and be at most 300 seconds ahead of
  the node's clock.
- **Fork choice.** The valid chain with the most cumulative work wins.
- **Finality.** Finality is probabilistic. The recommendation for exchanges is 30 confirmations, about one hour. A node asks its
  operator to confirm any automatic reorganisation deeper than 720 blocks (24 hours).

## 5. Accounts and security

### 5.1 Account model

Swanomaly uses accounts, not coins-in-outputs. An account has a balance and a nonce. A transaction names its sender, a nonce
that must match the sender's next nonce, a fee and one of six bodies:

- a **transfer** of SWNM with an optional memo of at most 64 bytes;
- creation of a **multisig** account (an M-of-N account) and an update of its policy;
- a **replacement of the policy** of a founder account, with a proof from every new key (section 9);
- **table sponsorship** (section 6.7);
- a **Table Registry** change, which only the Table Council account may send (section 9).

### 5.2 Hybrid signatures

Every transaction carries signatures over its identifier. Two kinds of key exist:

- an Ed25519 key [RFC 8032] (version byte 0x00 addresses), and
- a **hybrid key**, which is an Ed25519 key together with an ML-DSA-65 key [FIPS 204], with address version byte 0x01. A hybrid
  signature is valid only if both halves verify, so an attacker has to break both schemes.

The purpose is protection against a future quantum computer that breaks Ed25519. A hybrid payment is large: 5,439 bytes with an
empty memo, against 178 bytes for an Ed25519 payment. The wallets therefore make the hybrid account the primary account and
keep the Ed25519 account as an explicit classical choice. From one recovery phrase a wallet derives both accounts.

What this protects, and what it does not:

- It protects the spending authority of any hybrid account, including the founder accounts (section 9), as far as ML-DSA-65
  and its implementation hold. If a flaw is found in ML-DSA-65 alone, the Ed25519 half still stands; a flaw in both would
  require a protocol upgrade (section 9).
- It does not protect an Ed25519-only account that has already signed, because its public key is then on the chain.
- Block validity itself contains no asymmetric signature. It does not protect peer authentication or the network transport,
  which are outside the consensus rules.
- The ML-DSA implementation is a young library that has had no independent audit that we found. Before the genesis was signed,
  the project required four gates: a build check that the implementation uses its portable code on every node, a check of the
  upstream release, the NIST test vectors and a differential test against a second implementation, and a review of the two
  short source files that wrap it. The gate that asked for a second reader of the two source files was met by an independent
  automated reviewer, not by a person or an outside firm; the founder accepted that for this gate (section 12).

### 5.3 Addresses

An address is a version byte followed by 20 bytes taken from a tagged BLAKE3 hash of the public key, written in Bech32m with a
human-readable prefix that names the network: `swnm1...` on the mainnet, `tswnm1...` on the testnet. A wrong network prefix is
rejected. Protocol accounts (the burn account, the sponsorship pool, the Development Fund and so on) have addresses derived from
fixed labels, so nobody holds a key for the accounts that have none.

### 5.4 Fees

The minimum fee is 10 cygnets per serialised byte of the transaction; a transaction below it is invalid. A plain Ed25519
transfer of 178 bytes therefore costs at least 1,780 cygnets, and a hybrid transfer of 5,439 bytes at least 54,390 cygnets
(0.0005439 SWNM). Half of every fee is burned; the other half goes to the block winner.

### 5.5 Maturity

Every block reward and share payout matures after 720 blocks (24 hours): it is credited to the balance at once and spendable in
blocks 720 later. Because 720 blocks is also the deepest reorganisation a node accepts automatically, no automatic
reorganisation can orphan a reward that has been spent.

## 6. Tokenomics

All values below come from the protocol parameters and the decision records of the project.

### 6.1 Units and supply

One SWNM is 100,000,000 cygnets (eight decimal places), the smallest unit. The maximum supply is **20,000,000 SWNM** and is
never exceeded.

| Part | SWNM |
| --- | --- |
| Created by mining (ceiling before the launch ramp) | 19,800,000 |
| Reserved for the testnet program (1% of the supply) | 200,000 |
| Total | 20,000,000 |

There is no coin sale and no pre-mine beyond the testnet program. The only coins created outside the per-block subsidy are
the testnet program's, and only for the part that participants earn and link (section 6.6). What is not earned or not linked is never
created.

### 6.2 Emission

The block subsidy is 10 SWNM in the first era and halves every 1,000,000 blocks, by an exact right shift of the integer
amount. An era lasts about 3.8 years at one block every 120 seconds.

| Era | From block | Subsidy per block (SWNM) | Mined at the end of the era (SWNM) |
| --- | --- | --- | --- |
| 0 | 0 | 10 | 10,000,000 |
| 1 | 1,000,000 | 5 | 15,000,000 |
| 2 | 2,000,000 | 2.5 | 17,500,000 |
| 3 | 3,000,000 | 1.25 | 18,750,000 |
| 4 | 4,000,000 | 0.625 | 19,375,000 |
| 5 | 5,000,000 | 0.3125 | 19,687,500 |
| 6 | 6,000,000 | 0.15625 | 19,800,000 (ceiling reached about block 6,720,000) |

The right-hand column ignores the launch ramp. From the ceiling on, the subsidy is zero and miners are paid only transaction
fees and sponsorship releases.

### 6.3 The launch ramp

On the mainnet the subsidy does not start at full value. It rises linearly from **75% to 100%** over the first **21,600 blocks**
(30 days): 7.5001 SWNM at block 1, 8.75 SWNM at block 10,800, 10 SWNM from block 21,600. The coins the ramp skips,
26,998.750104 SWNM, are never created: the mining ceiling is lowered by exactly that amount, to 19,773,001.249896 SWNM. The
maximum supply is therefore a little below 20,000,000, never above. The genesis block creates no subsidy.

### 6.4 Where each subsidy goes

Each block's subsidy is split in two:

- **Development Fund: 10%, for life.** Of each credit, 80% goes to a public operations account and is spendable after the
  normal 720-block maturity; 20% goes to a vesting account and unlocks linearly over 262,800 blocks (about one year) from the
  block that earned it. While locked, the vesting coins can be spent only in table-sponsorship transactions.
- **Miners: 90%.** Of the miner portion, **30% goes to the block winner** and **70% enters the share pool**. A block pays the
  shares of its own round that it lists (at most 128; about 64 are found per round on average). Each listed share is worth 1/1,024
  of the pool, **half for the miner of the share and half for the builder of the block**. What is not paid stays in the pool and
  stays with the miners. Rounding remainders go to the operations account.

  The pool is therefore a reserve. It started empty, so shares were worth less during the first hours of the chain. Once it has
  filled, what leaves it in a block equals on average what enters it. In effect, of each 10 SWNM block about **5.85 SWNM reach the
  builder of the block** (2.70 as winner and 3.15 for listing shares) and about **3.15 SWNM the miners of the shares**, that is
  about 65 % and 35 % of the miner portion (measured on a development chain over 400 blocks: 65.1 % and 34.9 %). A miner
  builds blocks in proportion to its computing power, so a small miner receives the first part too, but less regularly. These
  are averages, not a promise for any block or miner.

| At a subsidy of 10 SWNM | SWNM per block | Per day (720 blocks) |
| --- | --- | --- |
| Development Fund, operations account | 0.80 | 576 |
| Development Fund, vesting account | 0.20 | 144 |
| Block winner | 2.70 | 1,944 |
| Share pool | 6.30 | 4,536 |
| Total | 10.00 | 7,200 |

The winner also receives half of the block's transaction fees. The Development Fund takes about 10% of the mined supply over the
life of the chain, close to 1.98 million SWNM. That is a visible cost to miners and a deliberate choice of the founder, made to
pay the project's costs.

There is no discovery payment of any kind. The protocol never pays or announces a discovery (section 9).

### 6.5 Burns

Half of every transaction fee is burned. Half of every table sponsorship is burned (section 6.7).

### 6.6 Testnet program

The public testnet ran on a separate coin, tSWNM, which had no value and could not be traded or exchanged. It is closed. Separately, the project
counts what each testnet address earned and sets aside up to 1% of the supply, **200,000 SWNM**, for the people who helped test
the network. The rules are fixed in the protocol parameters and published on the site:

- **What counts.** Every block reward and share payout credited to a testnet address. The list was built from the public testnet chain,
  so there is nothing to register to be counted. The testnet is stopped. The list is published on the site; the blocks needed to recompute
  it are not. A list first frozen read share payouts as the public API showed them and left out the part of the share pool that the chain
  carried from one block to the next; the published list includes it, and no address has less than before. To be paid, a participant had to
  link an address (see "Who was included").
- **Conversion.** 20 tSWNM earned give 1 SWNM, that is 5% of what was earned, paid once, at the genesis. 1,000 tSWNM
  earned give 50 SWNM. The genesis created 1,994.72 SWNM this way.
- **Vesting.** 10% of a payout was credited at genesis with the normal 720-block maturity; the other 90% unlocks linearly over
  131,400 blocks (about six months).
- **Loyalty bonus.** 25% of the payout on top, minted at the end of block 64,800 and vesting over the following 64,800 blocks,
  for participants whose address is credited with a mining reward in at least 6 of the first 9 periods of 7,200 blocks (about
  ten days each).
- **Ceilings.** At most 160,000 SWNM are paid in conversions. If the testnet earned more, every payout is scaled down by the same
  factor. Loyalty bonuses together cannot exceed 40,000 SWNM. The sum of both is the 200,000 SWNM ceiling.
- **Who was included.** A participant linked a testnet address to the mainnet address to be paid by signing a message with the
  testnet key. The final testnet ledger was frozen at block 6,138 (41 addresses); nothing mined after that block counts. Linking closed on
  25 December 2026, 23:59 UTC, and only the addresses linked by then are in the genesis. The founder, the team and the project's own funds were
  excluded. The final list was published, with a Merkle root, so that each participant can check their own line.
- **Limits.** The program is closed: no address can be added and nothing more can be claimed. The only payment still to come is the loyalty
  bonus. The program was not an offer to sell anything and promises no value and no market.

### 6.7 Table sponsorship

Anyone, an organization for example, can pay in SWNM to raise a table's draw weight for a period of 720 to 262,800 blocks. The price per unit of weight
rises with the weight the table already holds. Half of the payment is burned at once; the other half is released into the share
pools of the blocks drawn on that table during the campaign, and what is left at its end goes to the share pool of its last block. The weight that sponsors add to one table may not exceed 5% of the total draw weight, and all sponsorships together are capped at 40%. With six tables of equal weight each holds about 16.7% of the draw, and a sponsorship can raise one table to about 20.8% at the most.

The mechanism is in the protocol since the genesis. No campaign has used it yet. It is the base of the sponsored research campaigns of section 11.

### 6.8 Not a price

These are the rules of the protocol, not a forecast of anything. SWNM may lose its value in part or in full, and gives no right
to profits, revenue, assets or results.

## 7. The AI trained block by block

### 7.1 What is in the protocol today

The genesis wrote **eight AI training tasks**: one for each of its seven mined tables, and one for SPA-10, the training-only entry of the registry. The model of ATM-03 has
been paused since that table was withdrawn, so seven models train today. A model is a small integer neural network, with weights in fixed point and integer accumulators and
no floating-point arithmetic, stored in the chain state, so the state root commits to every model.

For every block of a table that has a model, every node performs one training step as part of validating the block. It then performs one more for SPA-10,
whatever table the block was won on. Each step goes as follows:

1. The chain derives 32 training seeds from the parent block's hash, the height and the table, so the miner of the block cannot
   choose or grind them.
2. On the mainnet launch tables each seed picks one record of the table's real-data file (section 7.4); the features and the label are in the file. (On the testnet the node
   simulates the seed, reads the features and finishes the run to get the label.) The node computes an integer gradient from the 32 examples.
3. The gradients are added, clipped to a maximum norm, and applied with a fixed learning rate. The model has at most 64 input
   features and a hidden layer of at most 32 units.

The steps are computed by full nodes. A miner's computer computes them only if it also runs a full node, its own or the one the
miner program can start beside itself (an option), and more miners do not train a model faster: there is one step per block for the drawn table and one for SPA-10. More miners make the chain harder to attack and
the number of simulated events larger.

A block whose state root does not match the training step every node computes is invalid. No gradient is sent over the network;
nothing is submitted, so there is nothing to cheat; and nothing is paid for training.

### 7.2 How the model is scored

For each block the current model of the block's table, and the model of SPA-10, are also evaluated on 8 held-out seeds, derived from the hash of a block at
least 720 blocks older, so they are fixed long before the model they score exists. On the mainnet launch tables they pick records of the held-out part of the data file, which no
training step ever reads. The results are added to a window record. Every
720 blocks the record is closed and frozen in the state as (model version, score, baseline, number of runs), and the explorer
publishes it. The score is a Brier score compared with a constant baseline. A score is a measurement, not a discovery, and a
model's result changes nothing about which blocks are valid or who is paid.

Scoring started at block 720 and the first window closes at block 1,439. From then on the explorer shows every closed exam of every model, good or bad.

### 7.3 What it can and cannot do

The data volume is small: 32 labelled examples per block and per step, the drawn table's spread over six tables, give a few thousand records per mined table per
day, and 23,040 a day for SPA-10, which takes a step on every block.
That trains a small network and not a large one. Earlier tests of this training, on simulator runs, measured a very small
benefit. On real data, before the launch, the tasks learned modest patterns, not more. We promise no result.
The same step is a risk as well as a feature: any difference between two builds in the training step would split the chain,
which is why it is covered by golden vectors and differential tests.

### 7.4 Real-data tasks

Small open models learn modest, verified patterns on real public data, scored on held-out data, never a discovery. All eight
training tasks of the genesis use this mechanism. For each table the chain fixes one committed dataset of real records, with a deterministic split into a training part
and a held-out part. The hash of each dataset file is recorded in the genesis state; a node refuses to start with a different file. Training records are drawn from the
training part by the same unbiased seed rule, and the held-out score is computed on real held-out records, with the base-rate baseline stated next to it. A table gets its
real-data task at the genesis. No transaction adds or changes one on a live network; only a protocol upgrade could (section 9).

The eight tasks, each with the credit its provider asks for:

- **ATM-03** (paused): whether a station records at least 25.4 mm of rain the next day. Trained on public daily precipitation records (NOAA GHCN-Daily).
- **ATM-04:** whether the wind of a cyclone rises sharply within 24 hours. Trained on public hurricane records (NOAA National Hurricane Center, HURDAT2).
- **SWX-01:** whether the Kp geomagnetic index reaches 5 within 24 hours. Trained on public records of the solar wind (NASA OMNI2) and of the Kp index (GFZ Potsdam, CC BY 4.0).
- **SWX-04:** a vetting task on public Kepler candidates: it predicts the catalogue's confirmed or false-positive disposition for stars held out at random.
- **SPA-06:** a vetting task on public TESS candidates: it predicts the catalogue's planet or false-positive disposition for candidates found after those it trained on.
- **FIN-01:** whether a euro foreign-currency reference rate moves by 1% or more the next day. Source: European Central Bank (ECB), euro foreign exchange reference rates, modified (the daily changes and the label are computed from the rates). The ECB does not endorse this table or this work.
- **PHY-12:** a modest correlation between how pairs of muons look (isolation, track offsets, transverse momentum) and whether their mass lies in the J/psi window, on
  public CMS open data of 2012 (CERN Open Data portal, CC0).
- **SPA-10** (training only, never mined): a vetting task on TESS light curves. For a signal already found in a light curve, it predicts whether the catalogue
  recorded it as a planet or as a false positive, from 64 values measured on the light curve; no catalogue column is an input. Trained on light curves of the TESS
  mission (Mikulski Archive for Space Telescopes) with the labels of the TESS Objects of Interest catalogue of
  Guerrero et al. 2021 (CC BY 4.0), modified (features and folded
  views are computed from the light curves). It searches nothing, confirms nothing and announces nothing.

Credits and limits that go with them. SWX-04: Catalogue of Kepler candidates of Lissauer et al. 2024 (Planetary Science Journal 5, 152, arXiv 2311.00238), CC BY 4.0, modified: ten columns selected and transformed.
SPA-06: TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, and our measurements on TESS light curves from the Mikulski Archive for Space Telescopes (MAST), modified.
SPA-10: TESS light curves from the Mikulski Archive for Space Telescopes (MAST) and labels of the TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, modified.
No legal certification of these rights has been obtained. That the CC BY 4.0 licence of an arXiv article also covers its data table or ancillary file is our reading, not a statement of its authors.
The authors and MAST do not endorse these tables or this work. CERN and the CMS
experiment do not endorse the PHY-12 table or this work. NOAA does not endorse the ATM-03 and ATM-04 tables.

How each task was checked before the genesis: a protocol was written before any run, each file was run once, the model was chosen on the training part only, and the task was kept only
if the model beat the base rate on the held-out part with the lower end of its bootstrap interval above zero and a positive result in at least three fifths of the held-out part.
For SPA-06, SWX-04 and SPA-10 a control with shuffled training labels was also run and did not pass; no such control was run for ATM-03, ATM-04, SWX-01, FIN-01 or PHY-12. These are internal measurements on one file each. This paper gives no score, and none of them is a forecast.

What the tasks are not:

- The two vetting tasks are not the physics of their host tables. Neither finds a planet or claims one, and the Kepler task is not a prospective test: it says what the catalogue
  records for stars held out at random. The catalogue's labels come partly from its own vetting software and from statistical validation that uses properties like the features, so
  part of what the model learns is probably those rules.
- The SPA-10 model is small and its file is fixed at the genesis (361 training and 217 held-out records, TESS sectors 1 to 26): no later star or
  correction enters it, and how it does on later observing periods has not been measured on this file. In the project's measurement its score on the
  held-out records is best after about 8,000 to 16,000 blocks (11 to 22 days) and then falls slowly; after a year of blocks it has lost about a
  fifth of its advantage over a constant guess.
- The PHY-12 task is not a physics result. The held-out period is close to the training period (the same year and trigger), and no test has shown which of the features carry the
  effect.
- A model on a finite file can overfit, which only the held-out score shows, and a reading made at one table id does not carry to another. Public wording says what a model learned
  from and what it did not, never "forecasts" and never a discovery.

## 8. What the project does with the results

Every winning attempt and every replayed share is public, and a result never contains a client's data. Anyone can study them.
No automated analysis of the attempts runs today; such tools would stay outside the protocol and are never part of consensus.

The rule that governs them is simple and is repeated here because it is the most important one: **software may propose; only the
founder confirms a discovery.** The protocol and the miners never announce one. Miners are never named on a discovery and get no
right over it; a miner receives rewards and nothing else. Publishing anything about a discovery is a founder-only action and is off
by default. All discoveries belong to the founder, not to the protocol.

## 9. Governance

Governance is deliberately simple and is, today, one person.

- **The founder decides.** The founder is the sole decision-maker of the project. There is no on-chain vote, no token-holder
  governance and no foundation that decides in the founder's place. Every consensus change, tokenomics change or signed design document needs a
  recorded decision of the founder.
- **Protocol upgrades.** Consensus rules can change after the genesis by an announced protocol upgrade: a published software release that applies new rules
  from a stated block height. It keeps the genesis, every block already produced and every balance, and a new node must still be able to check the
  chain from the genesis. An ordinary upgrade is announced at least 30 days ahead, and each operator of a node chooses whether to install it; there is no on-chain vote. Upgrades are how the
  models, their tasks, their data and the scientific domains evolve. No transaction can do it.
- **The upgrade already made.** One upgrade has taken place. Since block 300, the ticket alone decides the winner (section 4.3). It was treated as urgent and carried out in the
  first day of the chain, with a shorter notice than the ones written here. The genesis, the earlier blocks and the balances were kept.
- **Emergency upgrades.** A critical vulnerability (one that could create coins, take balances, forge signatures, split the chain or stop it) may be
  fixed on shorter notice: at least 72 hours, less only while it is being exploited and never under 24 hours while the chain runs; a stopped chain can be
  fixed from its next block. Only the smallest fix is allowed, never a change to the monetary rules or to a balance. A public report with the proof follows
  within 14 days, a temporary measure expires within 90 days, and operators still choose. It closes a flaw; it does not undo what the flaw has already done.
  This is a written procedure that the code does not enforce.
- **Monetary rules.** The project commits not to change, by any upgrade, the 20,000,000 SWNM cap, the emission and halving schedule, the split of the subsidy,
  the burns, the testnet program or existing balances. This is a written commitment, backed by constants and genesis values that no transaction writes and by
  tests. It is not a technical impossibility: a new release could change them if operators installed it.
- **Table Council.** The Table Registry changes only through a registry transaction sent by the Table Council account, a 2-of-3
  multisig whose three keys are hybrid keys (section 5.2). **Today the founder holds all three.** Two signatures out of three is not
  decentralisation when one person holds all three: it protects against the loss or theft of one key, not against him. He intends to bring
  in independent holders progressively; this is an intention, with no date, and not a feature of the software.
- **Three things the code refuses**, to the Council as to anyone:
  1. *The last table that can be drawn stays.* A deprecation that would leave no active table with a draw weight is invalid. A delayed
     deprecation is checked again when it takes effect, and is skipped if by then it would leave none.
  2. *No new table and no new version.* The registry actions that add or upgrade a table are invalid. Either takes a coordinated software upgrade.
  3. *No draw weight for a table of weight 0.* Such a table is for training only and cannot be mined. SPA-10 is the only one; the Council can deprecate
     it, which stops its training for good.
- **What two Council keys can still do**, without any software upgrade:
  - change the draw weight of a table to any value above zero, after at least 2,160 blocks (about three days). There is no floor and no
    ceiling: with one table at a very high weight and the others at 1, the others are almost never drawn;
  - deprecate tables down to the last one that can be drawn: after 2,160 blocks, or at the next block as an emergency. A deprecation cannot
    be undone or cancelled without a software upgrade, and the table's model stops training. This is how ATM-03 was withdrawn. A deprecated table can then be retired;
  - replace the Council's own keys and threshold, at the next block. Every new key has to prove that it signs, and the new policy always
    needs at least two signatures and holds at least one key more than that. Two stolen keys are still a lasting takeover of the Council;
  - spend the Council account and sponsor tables with it, within the caps of section 6.7.
- **What the Council cannot do:** change a consensus rule, the emission, the split, the cap or an account balance, add or replace a model or a dataset,
  or activate a software upgrade. The three refusals keep at least one table that can produce a block; they do not stop two keys from switching
  off every other table for good.
- **Replacing a lost founder key.** The policy of the Table Council, of the Development Fund and of its vesting account is replaced only with a
  signature of every new key, so that a mistyped or unusable key is never installed; a policy with a threshold of 1, with no spare key, with a key
  used twice or going back from hybrid keys is refused. Two lost keys of three freeze the account for good: there is no other way to take it.
- **Development Fund.** The operations account and the vesting account are controlled by a 2-of-3 policy of hybrid keys, all three also held by the founder.
  The vesting coins are limited as described in section 6.4. The address the fund pays was written at the genesis, is one more key of the founder, and no transaction changes it.
- **Discoveries.** Only the founder confirms a discovery; the protocol never announces one and never pays for one (section 8).

What this means, plainly: the Table Council and the Development Fund are the founder alone, and the protocol offers no way for
holders or miners to outvote the founder. The checks on the founder's powers are that a change to the consensus rules takes a release that each node
operator chooses to install, that the code refuses the three registry changes above, that registry changes are public and mostly delayed, and that the project has
committed not to change the monetary rules. The first check is weak while few people other than the project run a node. That is a concentration of trust, and it is listed among the risks.

## 10. The testnet

The public testnet ran an earlier design, with its own set of twelve tables, and used the coin tSWNM, which had no value. Its
address prefix was `tswnm1...`. It is closed: its final ledger is frozen at block 6,138 and holds 41 addresses. Section 6.6
describes how it is counted. Anyone offering to buy or sell tSWNM is running a scam. The mainnet has its own tables (section 3).

During the testnet very few independent addresses mined, and most blocks were found by a few of them. Section 12 describes the risk of
concentration.

## 11. Roadmap

A network secured by miners, research funded by organizations, an ecosystem powered by SWNM: that is where the project is going, in four steps. The periods below are
targets, not promises. Order and scope change when measurements say so.

| Period | Step | What it covers |
| --- | --- | --- |
| December 2026 | Foundation (done) | Public testnet completed, mainnet launched, source code published |
| January to February 2027 | Ecosystem | Network optimization, new mining pools, improved tools, community growth, and a first exchange listing as a priority |
| March to April 2027 | Scientific intelligence | Measurable on-chain AI results, expansion of the Discovery Engine, validation of new research tables |
| May to June 2027 | Sponsored scientific computing | Companies and research institutions sponsor scientific simulations directly in SWNM |

A listing depends on the exchanges as well as on the project. No exchange is named here, and none lists SWNM at the date of this paper. New research tables, and new tasks for the
models, arrive by announced protocol upgrades (section 9), one at a time, once each has been reviewed. Subjects that are dual-use or harmful stay excluded.

### 11.1 Sponsored research campaigns

The goal is that an organization pays in SWNM for the simulations it needs, and that the network runs them. An energy company could fund research into solar storms. An insurer
could sponsor extreme-weather simulations.

- Organizations fund research campaigns in SWNM.
- Miners provide the decentralized computing power.
- Sponsorships fund additional rewards for the miners who take part.
- Results are independently verifiable: every winning run can be run again by anyone.

Part of this exists: the protocol has a sponsorship transaction that raises the draw weight of a table, burns half of the payment and gives the other half to the share pools of the
sponsored blocks (section 6.7). What is still to be built and validated is the service around it: how a campaign is defined with an organization, which tables answer its question, and how
the results are gathered and delivered. The target is a first pilot campaign within six months, by the end of June 2027, subject to technical validation and to partners taking part.

## 12. Risks

This section is as important as the rest. Please read it before you take part in anything.

1. **The replay rules have had no external review.** The rules that decide block validity are new. They have been tested by the
   project (golden vectors on every table, simulations of a million blocks, fuzzing and tests), and the signature code has been read
   by an independent automated reviewer, not by a person or an outside firm. No outside reviewer has examined the consensus rules, and the
   ML-DSA library has not had an independent audit that we found.
2. **Rules that can change.** Consensus rules can be changed by protocol upgrades. A defect can be corrected that way, but an upgrade can bring a new one, and
   if some operators do not install it there can be two chains with the same history up to the activation height; a transaction sent on one may then be
   accepted on the other. One upgrade has been carried out, at block 300 (section 9). The commitment on the monetary rules is a promise backed by the code, not an
   impossibility.
3. **A chain split from a determinism error.** Every node must agree bit for bit on every simulation and on every training step. A
   difference between two builds on any machine could split the chain. All launch tables passed their golden vectors on one
   Linux machine and one Windows laptop (processor and NVIDIA engines); the project has not run them on other hardware or operating systems. Golden vectors and differential tests reduce this risk and
   do not remove it.
4. **Replay cost is known from one computer only.** One attempt of the slowest table takes about 22 milliseconds of one processor thread on one laptop. It has not been
   measured on small or old machines. A node that is too slow to replay the blocks falls behind.
5. **Small, early network.** A young network with few independent miners is exposed to concentration of computing power, including
   attacks that need a majority of it.
6. **Simulations are not real-world forecasts.** A simulated extreme event describes a model, not the world. Results are
   simulation-based insight, not predictions. The on-chain models are small and have measured, at best, a modest benefit;
   a score is a measurement and never a discovery.
7. **Public results.** Because attempts are public, a table must pass a safety review for that reason; one that fails is not
   mined. That the present tables passed does not mean every future one will.
8. **Concentration of governance.** The founder is the sole decision-maker, holds all the Table Council and Development Fund keys, and
   alone confirms discoveries. With two Council keys, the draw can be concentrated on one table, and every table but one can be switched off
   for good (section 9). Ten per cent of every subsidy goes to the Development Fund.
9. **Cryptographic risk.** Hybrid keys protect against a break of one scheme, not both. Ed25519-only accounts that have signed are
   exposed to a future quantum computer. Peer authentication and the network transport are outside the hybrid scheme. Hybrid
   transactions are about 30 times larger than Ed25519 transactions and cost more in fees.
10. **Keys.** Losing a recovery phrase or a key loses the funds; there is no recovery.
11. **Work imbalance between tables.** The work offsets are meant to make every table equally costly per unit of reward. If a table
    turns out cheaper or dearer than measured, miners may favour the profitable ones; the self-correcting term lowers this, and the
    measurements continue. The offsets are set from the cost on a processor, and a graphics card is faster than a processor on every table (up to
    about 57 times on SWX-04, measured on one laptop), so mining favours machines with an NVIDIA GPU: a GPU machine does several times the work of a
    processor-only machine. The project has decided to monitor the share of each table and of the largest miners.
12. **tSWNM has no value.** The testnet is closed. The testnet program paid in mainnet SWNM, at the genesis, under published rules.
    It promises no value and no market.
13. **No price, no return, no listing.** SWNM may lose its value in part or in full and gives no right to profits, revenue, assets
    or results. A first listing is an aim of the roadmap (section 11);
    whether and when SWNM is traded anywhere is not something the project can promise.
14. **Not investment advice.** Nothing in this paper is financial, investment or any other kind of advice. Check what applies to you
    before you take part.

## 13. Disclaimer

This white paper describes a technical design and a project plan. It is not a prospectus, not an offer or
solicitation of any kind, and not advice. Figures are protocol rules, not forecasts. The plans of section 11 may be delayed,
changed or dropped, and the rules described here may change by the upgrades of section 9. This paper is updated when they do; its date says which state it describes.

## References

- [FIPS204] National Institute of Standards and Technology (US), 2024: Module-Lattice-Based Digital Signature Standard. Federal
  Information Processing Standards Publication 204. DOI `10.6028/NIST.FIPS.204`
- [RFC8032] Josefsson S., Liusvaara I., 2017: Edwards-Curve Digital Signature Algorithm (EdDSA). RFC 8032. DOI `10.17487/RFC8032`
