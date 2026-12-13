import Saw

set_option warningAsError true

namespace Cutting
open Lean Packing Packing.Staged Packing.Saw

structure Pass where
  sheet : SourceSheet
  parent : WorkpieceId
  cut : Cut
  limit : Nat

def area (xs : List WorkpieceId) : Nat := (xs.map (fun p => p.bounds.area)).sum

def loss (steps : List Pass) : Nat := (steps.map (fun s => s.cut.kerf_region.area)).sum

def Valid (live used : List WorkpieceId) (s : Pass) : Prop :=
  s.parent ∈ live ∧ s.parent ∉ used ∧
  checkSplit s.sheet s.parent s.cut = true ∧
  bladeClears s.sheet.parts s.parent.bounds s.cut = true ∧
  0 < s.cut.setting ∧ s.cut.setting ≤ s.limit

instance (live used : List WorkpieceId) (s : Pass) : Decidable (Valid live used s) := by
  unfold Valid
  infer_instance

def rest (live : List WorkpieceId) (s : Pass) : List WorkpieceId :=
  live.erase s.parent ++ s.cut.children

def replay (live used : List WorkpieceId) : List Pass → Option (List WorkpieceId)
  | [] => some live
  | s :: tail => if Valid live used s then
      replay (rest live s) (s.parent :: used) tail else none

theorem sum_preserved {a b : List Nat} (h : a.Perm b) : a.sum = b.sum := by
  induction h with
  | nil => rfl
  | cons _ _ ih => simp [ih]
  | swap => simp only [List.sum_cons]; omega
  | trans _ _ h₁ h₂ => exact h₁.trans h₂

theorem single_balance {live used : List WorkpieceId} {s : Pass}
    (h : Valid live used s) :
    area (rest live s) + s.cut.kerf_region.area = area live := by
  have h₁ := checkSplit_conserves_area h.2.2.1
  have h₂ := sum_preserved ((List.perm_cons_erase h.1).map (fun p : WorkpieceId => p.bounds.area))
  simp only [List.map_cons, List.sum_cons] at h₂
  simp only [area, rest, List.map_append, List.sum_append]
  omega

-- Covers the entire job, including arbitrary interleavings of multiple sheets.
theorem balance {live used final : List WorkpieceId} {steps : List Pass}
    (ok : replay live used steps = some final) :
    area final + loss steps = area live := by
  induction steps generalizing live used with
  | nil =>
    simp [replay] at ok
    simp [ok, loss]
  | cons s tail ih =>
    rw [replay] at ok
    split at ok
    · rename_i h
      have := ih ok
      have := single_balance h
      simp only [loss, List.map_cons, List.sum_cons] at *
      omega
    · contradiction

theorem ownership {live used final : List WorkpieceId} {steps : List Pass}
    (ok : replay live used steps = some final) :
    (steps.map Pass.parent).Nodup ∧
    (∀ p ∈ used, p ∉ steps.map Pass.parent) ∧
    ∀ s ∈ steps, 0 < s.cut.setting ∧ s.cut.setting ≤ s.limit ∧
      bladeClears s.sheet.parts s.parent.bounds s.cut = true := by
  induction steps generalizing live used with
  | nil => simp
  | cons s tail ih =>
    rw [replay] at ok
    split at ok
    · rename_i h
      obtain ⟨distinct, fresh, safe⟩ := ih ok
      refine ⟨List.nodup_cons.mpr ⟨fresh _ (List.mem_cons_self ..), distinct⟩, ?_, ?_⟩
      · intro p hp member
        rcases List.mem_cons.mp member with eq | later
        · subst p
          exact h.2.1 hp
        · exact fresh p (List.mem_cons_of_mem _ hp) later
      · intro event member
        rcases List.mem_cons.mp member with eq | later
        · subst event
          exact ⟨h.2.2.2.2.1, h.2.2.2.2.2, h.2.2.2.1⟩
        · exact safe event later
    · contradiction

-- Half-open cross sections of a real split. The alternatives are disjoint
-- even when the blade is width zero or an edge pass has just one child.
theorem partition {sheet : SourceSheet} {p : WorkpieceId} {cut : Cut}
    (ok : checkSplit sheet p cut = true) (x : Nat) :
    let lo := lowCoordinate p.bounds cut.axis
    let hi := lo + p.bounds.extent cut.axis
    let a := lowCoordinate cut.kerf_region cut.axis
    let b := a + cut.kerf_region.extent cut.axis
    (lo ≤ x ∧ x < hi) ↔
      ((lo ≤ x ∧ x < a) ∨ (a ≤ x ∧ x < b) ∨ (b ≤ x ∧ x < hi)) := by
  simp only [checkSplit, Bool.and_eq_true, decide_eq_true_eq] at ok
  have := ok.1.1.1.1.1.1.1.1
  dsimp
  omega


structure GuidePiece where
  id : WorkpieceId
  next_pass : Option Nat
  part : Option PartId
  usable_offcut : Bool
  deriving FromJson

structure GuideStep where
  pass : Nat
  operation_id : Nat
  input : GuidePiece
  setup : Setup
  reference_edge : Edge
  kerf_region : Region
  outputs : List GuidePiece
  deriving FromJson

def readPass (source : Source) (stops : Json) (op : Operation) : Except String Pass := do
  let some sheet := source.sheets[op.workpiece.sheet_index]? | throw "absent sheet"
  let cut ← fromJson? (α := Cut) op.action
  let key := match accessory source.options.machine cut.axis with
    | .rip_fence => "rip_fence"
    | .crosscut_stop => "crosscut_stop"
    | .panel_stop => "panel_stop"
  let limit ← readDefault stops key (op.workpiece.bounds.extent cut.axis)
  return ⟨sheet, op.workpiece, cut, limit⟩

def check (entry : Json) : Except String Bool := do
  let input ← entry.getObjVal? "problem"
  let output ← entry.getObjVal? "solution"
  let source ← readSource input
  let stops ← entry.getObjVal? "stops"
  let steps ← entry.getObjValAs? (List GuideStep) "steps"
  let ops ← output.getObjValAs? (List Operation) "operations"
  let pieces ← output.getObjValAs? (List Workpiece) "workpieces"
  let roots := source.sheets.zipIdx.map fun (sheet,i) => WorkpieceId.mk i sheet.root
  let cuts := ops.filter fun op => (op.action.getObjValAs? String "kind").toOption == some "cut"
  let passes ← cuts.mapM (readPass source stops)
  let some final := replay roots [] passes | return false
  unless area final + loss passes == area roots && steps.length == cuts.length do return false
  for ((step, op), i) in (steps.zip cuts).zipIdx do
    let cut ← fromJson? (α := Cut) op.action
    unless step.pass == i+1 && step.input.id == op.workpiece && step.operation_id == op.id &&
        step.setup == ⟨accessory source.options.machine cut.axis, cut.setting⟩ &&
        step.reference_edge == cut.reference_edge && step.kerf_region == cut.kerf_region &&
        step.outputs.map GuidePiece.id == cut.children do return false
    for child in step.outputs do
      let some piece := pieces.find? (fun p => p.id == child.id) | return false
      let next := (steps.find? (fun s => s.input.id == child.id)).map GuideStep.pass
      unless next == child.next_pass && child.part == piece.finished_part &&
          child.usable_offcut == piece.usable_offcut && next.isNone == final.contains child.id do
        return false
  checkSaw input output

end Cutting

def main : IO Unit := do
  let json ← IO.ofExcept (Lean.Json.parse (← (← IO.getStdin).readToEnd))
  let cases ← IO.ofExcept (Lean.fromJson? (α := List Lean.Json) json)
  if cases.isEmpty then throw (IO.userError "no cutting cases")
  for item in cases do
    let expected ← IO.ofExcept (item.getObjValAs? Bool "accepted")
    let label ← IO.ofExcept (item.getObjValAs? String "label")
    unless (← IO.ofExcept (Cutting.check item)) == expected do
      throw (IO.userError s!"cutting case failed: {label}")
  IO.println s!"Lean checked {cases.length} physical cutting traces"
