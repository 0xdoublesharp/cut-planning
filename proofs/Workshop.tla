----------------------------- MODULE Workshop -----------------------------
EXTENDS Naturals, FiniteSets
VARIABLES live, used, done
vars == <<live, used, done>>
Sheets == {1, 2}
Pieces == Sheets \X (0..7)
Roots == Sheets \X {0}
Leaves == Sheets \X (4..7)
Children(p) == IF p[2] = 0 THEN {<<p[1],1>>}
               ELSE {<<p[1], 2*p[2]>>, <<p[1], 2*p[2]+1>>}
Parent(p) == <<p[1], p[2] \div 2>>
Ops == 1..5
Needs(i) == CASE i = 3 -> {1,2} [] i = 5 -> {3,4} [] OTHER -> {}
Init == /\ live = Roots /\ used = {} /\ done = {}
Cut(p) == /\ p \in live \ Leaves
          /\ live' = (live \ {p}) \cup Children(p)
          /\ used' = used \cup {p}
          /\ UNCHANGED done
Run(i) == /\ i \in Ops \ done /\ Needs(i) \subseteq done
          /\ done' = done \cup {i}
          /\ UNCHANGED <<live,used>>
Next == (\E p \in Pieces: Cut(p)) \/ (\E i \in Ops: Run(i))
Spec == Init /\ [][Next]_vars /\ WF_vars(Next)
SingleUse == /\ live \cap used = {}
             /\ used \subseteq Pieces \ Leaves
             /\ live \cup used = Roots \cup UNION {Children(p) : p \in used}
             /\ \A p \in (live \cup used) \ Roots : Parent(p) \in used
Order == /\ done \subseteq Ops /\ \A i \in done : Needs(i) \subseteq done
Count(s,S) == Cardinality(live \cap ({s} \X S))
\* Root 21. Initial trim removes one unit of material plus one kerf.
Balance == \A s \in Sheets :
    21*Count(s,{0}) + 19*Count(s,{1}) + 9*Count(s,2..3) + 4*Count(s,4..7)
    + Cardinality(used \cap ({s} \X (0..7))) + Cardinality(used \cap {<<s,0>>}) = 21
Complete == <>(live = Leaves /\ done = Ops)
=============================================================================
