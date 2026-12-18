----------------------------- MODULE ForkChoice -----------------------------
(***************************************************************************)
(* Chain selection of Swanomaly nodes (spec §6.9, ADR 0014 point 3).          *)
(*                                                                         *)
(* Honest nodes adopt the connected block with the most cumulative work;   *)
(* ties keep the current tip (first seen). A switch that would disconnect  *)
(* more than MaxReorg blocks is refused with an alert until an operator    *)
(* confirms it (the 720-block guard, scaled down). Blocks travel through   *)
(* an asynchronous network that may delay or reorder them; honest nodes    *)
(* relay what they learn. Byzantine miners fork from any block they know   *)
(* and withhold or release their blocks to chosen nodes.                   *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets, Sequences

CONSTANTS Honest, Byzantine, MaxBlocks, Works, MaxReorg

Nodes == Honest \cup Byzantine

VARIABLES
    blocks,     \* blocks[i] = [parent |-> p, work |-> w]; block 0 is genesis
    known,      \* known[n]: blocks node n has received
    tip,        \* tip[n]: the block node n builds on
    inflight,   \* undelivered <<node, block>> messages
    alert,      \* alert[n]: a deep reorganisation waits for operator confirmation
    last        \* kind of the last step (for the reorganisation property)

vars == <<blocks, known, tip, inflight, alert, last>>

Ids == 0 .. Len(blocks)
Parent(b) == IF b = 0 THEN 0 ELSE blocks[b].parent

RECURSIVE Height(_), TotalWork(_), Ancestors(_)
Height(b) == IF b = 0 THEN 0 ELSE 1 + Height(Parent(b))
TotalWork(b) == IF b = 0 THEN 0 ELSE blocks[b].work + TotalWork(Parent(b))
Ancestors(b) == IF b = 0 THEN {0} ELSE {b} \cup Ancestors(Parent(b))

ConnectedIn(k) == {b \in k : Ancestors(b) \subseteq k}
Connected(n) == ConnectedIn(known[n])

ForkPoint(a, b) ==
    CHOOSE c \in Ancestors(a) \cap Ancestors(b) :
        \A d \in Ancestors(a) \cap Ancestors(b) : Height(d) <= Height(c)

\* Blocks disconnected when switching from old to new.
Depth(old, new) == Height(old) - Height(ForkPoint(old, new))

\* Heaviest connected blocks strictly heavier than the current tip.
Better(n, k) ==
    LET conn == ConnectedIn(k) IN
    {b \in conn : TotalWork(b) > TotalWork(tip[n]) /\ \A c \in conn : TotalWork(c) <= TotalWork(b)}

Init ==
    /\ blocks = << >>
    /\ known = [n \in Nodes |-> {0}]
    /\ tip = [n \in Nodes |-> 0]
    /\ inflight = {}
    /\ alert = [n \in Honest |-> FALSE]
    /\ last = "init"

NewBlock(p, w) == [parent |-> p, work |-> w]

\* An honest miner extends its tip and broadcasts the block.
HonestMine(n) ==
    /\ Len(blocks) < MaxBlocks
    /\ \E w \in Works :
        LET k == Len(blocks) + 1 IN
        /\ blocks' = Append(blocks, NewBlock(tip[n], w))
        /\ known' = [known EXCEPT ![n] = @ \cup {k}]
        /\ tip' = [tip EXCEPT ![n] = k]
        /\ inflight' = inflight \cup {<<m, k>> : m \in Nodes \ {n}}
    /\ last' = "mine"
    /\ UNCHANGED alert

\* A Byzantine miner forks from any block it knows and keeps the block private.
ByzantineMine(n) ==
    /\ Len(blocks) < MaxBlocks
    /\ \E p \in Connected(n), w \in Works :
        LET k == Len(blocks) + 1 IN
        /\ blocks' = Append(blocks, NewBlock(p, w))
        /\ known' = [known EXCEPT ![n] = @ \cup {k}]
    /\ last' = "mine"
    /\ UNCHANGED <<tip, inflight, alert>>

\* A Byzantine node releases a block to one honest node of its choice.
Release(n, b, m) ==
    /\ b \in known[n] \ known[m]
    /\ inflight' = inflight \cup {<<m, b>>}
    /\ last' = "release"
    /\ UNCHANGED <<blocks, known, tip, alert>>

\* Delivery to an honest node: it relays the block and selects its tip.
DeliverHonest(m, b) ==
    /\ <<m, b>> \in inflight
    /\ LET k == known[m] \cup {b}
           relay == {<<x, b>> : x \in {y \in Honest \ {m} : b \notin known[y]}}
           cands == Better(m, k)
       IN
       /\ known' = [known EXCEPT ![m] = k]
       /\ inflight' = (inflight \ {<<m, b>>}) \cup relay
       /\ IF cands = {}
             THEN UNCHANGED <<tip, alert>>
             ELSE \E c \in cands :
                    IF Depth(tip[m], c) > MaxReorg
                       THEN /\ alert' = [alert EXCEPT ![m] = TRUE]
                            /\ UNCHANGED tip
                       ELSE /\ tip' = [tip EXCEPT ![m] = c]
                            /\ UNCHANGED alert
    /\ last' = "deliver"
    /\ UNCHANGED blocks

DeliverByzantine(m, b) ==
    /\ <<m, b>> \in inflight
    /\ known' = [known EXCEPT ![m] = @ \cup {b}]
    /\ inflight' = inflight \ {<<m, b>>}
    /\ last' = "deliver"
    /\ UNCHANGED <<blocks, tip, alert>>

\* The operator confirms a refused deep reorganisation (§6.9).
Confirm(n) ==
    /\ alert[n]
    /\ alert' = [alert EXCEPT ![n] = FALSE]
    /\ LET cands == Better(n, known[n]) IN
       IF cands = {} THEN UNCHANGED tip ELSE \E c \in cands : tip' = [tip EXCEPT ![n] = c]
    /\ last' = "confirm"
    /\ UNCHANGED <<blocks, known, inflight>>

Deliver == \E m \in Nodes, b \in Ids :
               IF m \in Honest THEN DeliverHonest(m, b) ELSE DeliverByzantine(m, b)

Next ==
    \/ \E n \in Honest : HonestMine(n)
    \/ \E n \in Byzantine : ByzantineMine(n)
    \/ \E n \in Byzantine, m \in Honest, b \in Ids : Release(n, b, m)
    \/ Deliver
    \/ \E n \in Honest : Confirm(n)

Spec == Init /\ [][Next]_vars /\ WF_vars(Deliver) /\ WF_vars(\E n \in Honest : Confirm(n))

-----------------------------------------------------------------------------
(* Properties *)

TypeOK ==
    /\ \A i \in 1 .. Len(blocks) : blocks[i].parent < i /\ blocks[i].work \in Works
    /\ \A n \in Nodes : known[n] \subseteq Ids /\ tip[n] \in known[n]
    /\ inflight \subseteq Nodes \X Ids

\* An honest tip always has its whole ancestry.
TipConnected == \A n \in Honest : Ancestors(tip[n]) \subseteq known[n]

\* An honest tip is the heaviest connected block, unless a deep switch awaits confirmation.
TipHeaviest == \A n \in Honest : alert[n] \/ \A b \in Connected(n) : TotalWork(b) <= TotalWork(tip[n])

\* Cumulative work of an honest tip never decreases. (Blocks only grow, so both sides are
\* evaluated on the new block list; the old values enter through bound variables.)
WorkNeverDecreases ==
    [][\A n \in Honest : \E w \in {TotalWork(tip[n])} : (TotalWork(tip[n]))' >= w]_vars

\* Without operator confirmation no honest node disconnects more than MaxReorg blocks.
ReorgBounded ==
    [][last' # "confirm" => \A n \in Honest : \E o \in {tip[n]} : (Depth(o, tip[n]))' <= MaxReorg]_vars

\* Used only by ForkChoiceGuardReachable.cfg, which expects a violation: the reorganisation
\* guard is really exercised by the model.
NoAlert == \A n \in Honest : ~alert[n]

\* Once the network is quiet, honest tips carry the same work (equal-work forks may persist:
\* ties go to the first seen block, §6.9).
Convergence == <>[](inflight = {} => \A n, m \in Honest : TotalWork(tip[n]) = TotalWork(tip[m]))
=============================================================================
