----------------------------- MODULE Cutting -------------------------------
EXTENDS Integers, TLAPS

\* Half-open intervals along the cutting axis. The transverse span is unchanged.
InRange(p, a, b) == a <= p /\ p < b
OnlyOne(a,b,c) == (a \/ b \/ c) /\ ~(a /\ b) /\ ~(a /\ c) /\ ~(b /\ c)

THEOREM BladePartition ==
  ASSUME NEW lo \in Nat, NEW hi \in Nat, NEW start \in Nat, NEW removed \in Nat,
         NEW x \in Nat, lo <= start, start + removed <= hi
  PROVE InRange(x, lo, hi) <=>
        OnlyOne(InRange(x, lo, start), InRange(x, start, start+removed),
                InRange(x, start+removed, hi))
  BY Z3 DEF InRange, OnlyOne

\* A high-side reference measures to the far edge of the blade band.
THEOREM ReferenceSetting ==
  ASSUME NEW lo \in Nat, NEW hi \in Nat, NEW start \in Nat, NEW removed \in Nat,
         NEW fromLow \in BOOLEAN, NEW limit \in Nat, NEW setting \in Nat,
         lo <= start, start+removed <= hi, setting > 0, setting <= limit,
         setting = IF fromLow THEN start-lo ELSE hi-(start+removed)
  PROVE /\ start = IF fromLow THEN lo+setting ELSE hi-setting-removed
        /\ (IF fromLow THEN start-lo ELSE hi-start-removed) \in 1..limit
        /\ setting + removed <= hi-lo
  BY Z3

THEOREM ClippingOnlyAtBoundary ==
  ASSUME NEW lo \in Nat, NEW hi \in Nat, NEW start \in Nat, NEW removed \in Nat,
         NEW kerf \in Nat, NEW relief \in BOOLEAN,
         removed = kerf \/ (relief /\ (start = lo \/ start+removed = hi)),
         lo < start, start+removed < hi
  PROVE removed = kerf
  BY Z3

\* Every consumption replaces one parent with fresh children.
Consume(live, parent, kids) == (live \ {parent}) \cup kids

THEOREM LinearOwnership ==
  ASSUME NEW live, NEW retired, NEW parent, NEW kids,
         live \cap retired = {}, parent \in live,
         kids \cap (live \cup retired) = {}
  PROVE /\ parent \notin Consume(live, parent, kids)
        /\ Consume(live, parent, kids) \cap (retired \cup {parent}) = {}
        /\ Consume(live, parent, kids) \cup (retired \cup {parent}) =
            live \cup retired \cup kids
  BY Z3 DEF Consume

\* At any schedule prefix a live piece can be loaded only after its creator.
Ready(live, completed, needs) == \A p \in live : needs[p] \subseteq completed
THEOREM CreationPrecedesConsumption ==
  ASSUME NEW live, NEW completed, NEW parent, NEW kids, NEW pass, NEW needs,
         Ready(live, completed, needs), parent \in live,
         \A p \in kids : needs[p] = {pass}
  PROVE /\ needs[parent] \subseteq completed
        /\ Ready(Consume(live, parent, kids), completed \cup {pass}, needs)
  BY Z3 DEF Consume, Ready

THEOREM OccupiedPieceBound ==
  ASSUME NEW passes \in Nat, NEW trims \in Nat, NEW occupied \in Nat,
         NEW roots \in Nat, NEW delta \in {0,1},
         occupied + trims = roots + passes
  PROVE (occupied + delta) + (trims + (1-delta)) = roots + (passes + 1)
  BY Z3
=============================================================================
