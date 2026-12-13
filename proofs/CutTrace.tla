----------------------------- MODULE CutTrace -----------------------------
EXTENDS Integers, Sequences, FiniteSets, Json
CONSTANT File
Cases == JsonDeserialize(File)
VARIABLES job, step, live, used, loss, failed
vars == <<job,step,live,used,loss,failed>>
Values(seq) == {seq[i] : i \in DOMAIN seq}
Rect(x0,y0,w,h) == [x |-> x0, y |-> y0, width |-> w, height |-> h]
Piece(i,b) == [sheet_index |-> i, bounds |-> b]
Roots(j) == {Piece(i-1, Rect(0,0,j.stocks[i].width,j.stocks[i].height)) :
             i \in DOMAIN j.stocks}
Area(b) == b.width*b.height
RECURSIVE Total(_)
Total(ps) == IF ps = {} THEN 0 ELSE LET p == CHOOSE p \in ps : TRUE
             IN Area(p.bounds) + Total(ps \ {p})
Clear(b,p) == b.x+b.width <= p.x \/ p.x+p.width <= b.x \/
              b.y+b.height <= p.y \/ p.y+p.height <= b.y

Valid(j,s) ==
  LET b == s.parent.bounds
      i == s.parent.sheet_index
      k == s.band
      r == j.stocks[i+1]
      vertical == s.rawAxis = "vertical"
      low == s.edge \in {"left","top"}
      kind == IF j.machine = "panel_saw" THEN "panel_stop"
              ELSE IF vertical THEN "rip_fence" ELSE "crosscut_stop"
      a == IF vertical THEN k.x - b.x ELSE k.y - b.y
      width == IF vertical THEN k.width ELSE k.height
      z == (IF vertical THEN b.width ELSE b.height) - a - width
      left == IF vertical THEN Rect(b.x,b.y,a,b.height) ELSE Rect(b.x,b.y,b.width,a)
      right == IF vertical THEN Rect(k.x+k.width,b.y,z,b.height)
               ELSE Rect(b.x,k.y+k.height,b.width,z)
      expected == (IF a > 0 THEN <<Piece(i,left)>> ELSE <<>>) \o
                  (IF z > 0 THEN <<Piece(i,right)>> ELSE <<>>)
  IN /\ s.parent \in live /\ s.parent \notin used
     /\ s.rawParent = s.parent /\ s.rawBand = k /\ s.rawChildren = s.children
     /\ s.rawEdge = s.edge /\ s.rawKerf = r.kerf
     /\ s.rawAxis \in {"vertical","horizontal"}
     /\ IF vertical THEN k.y = b.y /\ k.height = b.height /\ s.edge \in {"left","right"}
                   ELSE k.x = b.x /\ k.width = b.width /\ s.edge \in {"top","bottom"}
     /\ a >= 0 /\ z >= 0 /\ width >= 0
     /\ width = r.kerf \/ (r.edge_kerf_relief /\ (a = 0 \/ z = 0) /\ width > 0 /\ width < r.kerf)
     /\ s.setup.kind = kind /\ s.setup.distance = s.rawSetting /\ s.rawSetting > 0
     /\ s.rawSetting = (IF low THEN a ELSE z)
     /\ IF kind \in DOMAIN j.limits THEN s.rawSetting <= j.limits[kind] ELSE TRUE
     /\ s.children = expected /\ Values(expected) \cap (live \cup used) = {}
     /\ \A p \in Values(j.parts) : p.sheet_index # i \/ Clear(k,p.bounds)

Init == /\ job \in DOMAIN Cases /\ step = 1 /\ live = Roots(Cases[job])
        /\ used = {} /\ loss = 0 /\ failed = FALSE
Finished == failed \/ step > Len(Cases[job].passes)
Next ==
  /\ ~Finished
  /\ LET j == Cases[job]
         s == j.passes[step]
     IN IF Valid(j,s)
        THEN /\ live' = (live \ {s.parent}) \cup Values(s.children)
             /\ used' = used \cup {s.parent}
             /\ loss' = loss + Area(s.band)
             /\ UNCHANGED failed
        ELSE /\ failed' = TRUE /\ UNCHANGED <<live, used, loss>>
  /\ step' = step + 1 /\ UNCHANGED job
Spec == Init /\ [][Next]_vars /\ WF_vars(Next)
Balance == Total(live) + loss = Total(Roots(Cases[job]))
NoRepeat == live \cap used = {}
Verdict == Finished => (Cases[job].accepted =
           (~failed /\ Cardinality(used) = Cases[job].count /\ Values(Cases[job].parts) \subseteq live))
Completion == <>Finished
==========================================================================
