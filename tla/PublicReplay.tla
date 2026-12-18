---------------------------- MODULE PublicReplay ----------------------------
(***************************************************************************)
(* Share rounds of the public-replay consensus (ADR 0139, ADR 0140,          *)
(* docs/spec/PUBLIC-REPLAY.md sections 3 and 4).                             *)
(*                                                                         *)
(* A block at height h carries a body of paid shares. Every node replays    *)
(* each of them, so a share is *valid* (its nonce replays to the digest it  *)
(* names and reaches the share threshold) or forged; the body is accepted   *)
(* only if it is a strictly sorted (ticket, miner) list of at most Cap      *)
(* valid shares of round h - 1, and the genesis block (h = 1 closes round   *)
(* 0) pays none. The pool of round h - 1 is split equally among the paid    *)
(* shares; the part not paid (the division remainder, or the whole pool     *)
(* when no share is paid) is carried into the pool of block h, which also   *)
(* receives that block's own share Sub of the subsidy (ADR 0140 amended).   *)
(*                                                                         *)
(* The proposer is arbitrary: any list over the universe of shares,         *)
(* including forged shares, shares of other rounds, duplicates and lists    *)
(* over the cap, is proposed to the rule. The three switches turn one rule  *)
(* off each so that TLC shows the invariants really bite (the matching      *)
(* configurations expect a violation).                                      *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    MaxH,           \* blocks mined after genesis
    Cap,            \* MAX_PAID_SHARES, scaled down
    Tickets,        \* small set of ticket values (lower pays first)
    Miners,         \* small set of miner addresses, numbers below 10
    Sub,            \* the share-pool part of one block's subsidy
    CheckRound,     \* a paid share must belong to round h - 1
    CheckUnique,    \* the list is strictly sorted by (ticket, miner): no duplicate
    CheckCap        \* at most Cap shares

ASSUME /\ MaxH \in Nat /\ Cap \in Nat /\ Cap > 0 /\ Sub \in Nat /\ Sub > 0
       /\ Tickets \subseteq Nat /\ Miners \subseteq 1 .. 9
       /\ {CheckRound, CheckUnique, CheckCap} \subseteq BOOLEAN

\* A share names the round it belongs to (the height of the block it competed for), its miner and ticket, and whether
\* replaying it succeeds. Forged shares exist in the universe: the proposer may submit them.
Shares == [round : 0 .. MaxH, miner : Miners, ticket : Tickets, valid : BOOLEAN]
Key(s) == 10 * s.ticket + s.miner

Bodies == UNION {[1 .. n -> Shares] : n \in 0 .. Cap + 1}
Range(b) == {b[i] : i \in 1 .. Len(b)}

VARIABLES
    height,     \* height of the chain tip (0 = genesis)
    pool,       \* the round pool payable in the next block
    emitted,    \* sum of the Sub added so far
    paidTotal,  \* sum paid to shares so far
    ledger,     \* sequence of payments [h, share, amount]
    lastBody,   \* body of the last block
    lastPool    \* the pool that block found

vars == <<height, pool, emitted, paidTotal, ledger, lastBody, lastPool>>

StrictlySorted(b) == \A i \in 1 .. Len(b) - 1 : Key(b[i]) < Key(b[i + 1])

\* The block rule of section 4: replayed shares of the round the parent closed.
Valid(h, b) ==
    /\ (h = 1 => b = << >>)
    /\ (CheckCap => Len(b) <= Cap)
    /\ (CheckUnique => StrictlySorted(b))
    /\ \A i \in 1 .. Len(b) : b[i].valid /\ (CheckRound => b[i].round = h - 1)

\* What an honest block builder submits: the Cap lowest tickets among the valid shares of round r, sorted.
RECURSIVE SortedSeq(_)
SortedSeq(S) ==
    IF S = {} THEN << >>
    ELSE LET m == CHOOSE x \in S : \A y \in S : Key(x) <= Key(y)
         IN <<m>> \o SortedSeq(S \ {m})
RoundShares(r) == {s \in Shares : s.round = r /\ s.valid}
Honest(r) == LET all == SortedSeq(RoundShares(r))
             IN IF Len(all) <= Cap THEN all ELSE SubSeq(all, 1, Cap)

Init ==
    /\ height = 0 /\ pool = 0 /\ emitted = 0 /\ paidTotal = 0
    /\ ledger = << >> /\ lastBody = << >> /\ lastPool = 0

Accept(b) ==
    LET h == height + 1
        n == Len(b)
        per == IF n = 0 THEN 0 ELSE pool \div n
        carry == pool - per * n
    IN /\ Valid(h, b)
       /\ height' = h
       /\ pool' = Sub + carry
       /\ emitted' = emitted + Sub
       /\ paidTotal' = paidTotal + per * n
       /\ ledger' = ledger \o [i \in 1 .. n |-> [h |-> h, share |-> b[i], amount |-> per]]
       /\ lastBody' = b
       /\ lastPool' = pool

Next == height < MaxH /\ \E b \in Bodies : Accept(b)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
LedgerEntries == {ledger[i] : i \in 1 .. Len(ledger)}

TypeOK ==
    /\ height \in 0 .. MaxH /\ pool \in Nat /\ emitted \in Nat /\ paidTotal \in Nat
    /\ lastBody \in Bodies /\ lastPool \in Nat

\* A share is paid only if it is valid and belongs to the round the block closed (never a forged share, a share of
\* another round or anything at the genesis block).
PaidSharesAreOfTheRound ==
    \A e \in LedgerEntries : e.share.valid /\ e.share.round = e.h - 1 /\ e.h > 1

\* No share is paid twice in a block, and at most Cap are paid per block.
NoDuplicatePayment ==
    \A i, j \in 1 .. Len(ledger) : (i # j /\ ledger[i].h = ledger[j].h) => ledger[i].share # ledger[j].share

CapRespected ==
    \A h \in 1 .. height : Cardinality({i \in 1 .. Len(ledger) : ledger[i].h = h}) <= Cap

\* Every unit of the pool is conserved: emitted = paid + still in the pool (a round without paid share loses nothing,
\* and nothing goes anywhere else: the Development Fund only gets its own allocation, outside this model).
PoolConserved == emitted = paidTotal + pool /\ emitted = Sub * height

\* Equal payout: every share of a block gets the same amount, and the unpaid part is below the number of shares.
EqualPayout ==
    \A i, j \in 1 .. Len(ledger) : ledger[i].h = ledger[j].h => ledger[i].amount = ledger[j].amount

\* The next block of an honest builder is always acceptable: the Cap lowest valid tickets of the round, sorted.
HonestBodyAccepted == height < MaxH => Valid(height + 1, IF height = 0 THEN << >> ELSE Honest(height))

\* An honest body pays the lowest tickets: a valid share left out has a key above every paid one (when the cap bit).
HonestBodyIsLowest ==
    height >= 1 =>
        \A s \in RoundShares(height) :
            s \in Range(Honest(height)) \/ \A t \in Range(Honest(height)) : Key(t) < Key(s)

\* Action property: a block that pays no share leaves the whole pool with the miners.
CarryWhenNoShare ==
    [][ lastBody' = << >> => pool' = Sub + pool ]_vars
=============================================================================
