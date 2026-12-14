import Std

set_option warningAsError true

namespace Workshop

-- A missing contact is a positive gap to a face of the current rectangle.
inductive Face where | left | right | top | bottom
structure Gaps where
  l : Bool
  r : Bool
  t : Bool
  b : Bool

def Gaps.count (g : Gaps) : Nat := g.l.toNat + g.r.toNat + g.t.toNat + g.b.toNat

def removeEdge (f : Face) (g : Gaps) : Gaps :=
  match f with
  | .left => { g with l := true }
  | .right => { g with r := true }
  | .top => { g with t := true }
  | .bottom => { g with b := true }

def join (vertical : Bool) (a b : Gaps) : Gaps :=
  if vertical then ⟨a.l, b.r, a.t && b.t, a.b && b.b⟩
  else ⟨a.l && b.l, a.r && b.r, a.t, b.b⟩

-- Only subtrees with parts count as occupied. A trim includes a kerf-only pass.
inductive Tree where
  | part
  | trim (edge : Face) (rest : Tree)
  | split (vertical : Bool) (a b : Tree)

def Tree.gaps : Tree → Gaps
  | .part => ⟨false,false,false,false⟩
  | .trim f a => removeEdge f a.gaps
  | .split v a b => join v a.gaps b.gaps

def Tree.parts : Tree → Nat
  | .part => 1
  | .trim _ a => a.parts
  | .split _ a b => a.parts + b.parts

def Tree.passes : Tree → Nat
  | .part => 0
  | .trim _ a => a.passes + 1
  | .split _ a b => a.passes + b.passes + 1

theorem join_cost (v : Bool) (a b : Gaps) :
    (join v a b).count ≤ a.count + b.count := by
  have h (x y : Bool) : (x && y).toNat ≤ x.toNat := by
    cases x <;> cases y <;> decide
  have := h a.l b.l
  have := h a.r b.r
  have := h a.t b.t
  have := h a.b b.b
  cases v <;> simp [join, Gaps.count] <;> omega

theorem trim_cost (f : Face) (a : Gaps) :
    (removeEdge f a).count ≤ a.count + 1 := by
  cases f <;> simp [removeEdge, Gaps.count] <;> omega

theorem pass_bound (s : Tree) : s.parts + s.gaps.count ≤ s.passes + 1 := by
  induction s with
  | part => decide
  | trim f a ih =>
    have := trim_cost f a.gaps
    simp only [Tree.parts, Tree.passes, Tree.gaps]
    omega
  | split v a b iha ihb =>
    have := join_cost v a.gaps b.gaps
    simp only [Tree.parts, Tree.passes, Tree.gaps]
    omega

theorem area_conservation (a b k span : Nat) :
    (a+k+b)*span = a*span + b*span + k*span := by
  simp only [Nat.add_mul]
  omega

theorem shared_clearance (stop start left right kerf : Nat) :
    stop + max kerf (max left right) ≤ start ↔
      stop+left ≤ start ∧ stop+right ≤ start ∧ stop+kerf ≤ start := by omega

-- Relocation rotates adjacent ranges. Every dependency except one crossing
-- from the old left range to the old right range keeps its direction.
def swapPos (a b c p : Nat) : Nat :=
  if p < a then p else if p < b then p+(c-b) else if p < c then p-(b-a) else p

theorem relocation_preserves_edge (a b c i j : Nat) (h₁ : a ≤ b) (h₂ : b ≤ c)
    (order : i < j) (ready : ¬(a ≤ i ∧ i < b ∧ b ≤ j ∧ j < c)) :
    swapPos a b c i < swapPos a b c j := by
  unfold swapPos
  split <;> split <;> repeat' first | omega | split

end Workshop
