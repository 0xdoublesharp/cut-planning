import RemnantRust

set_option warningAsError true

namespace Remnant

-- An exact fit needs no pass. Any other strict trim must fit the whole blade.
def leftover (stock part kerf : Nat) (relief : Bool) : Option Nat :=
  if part ≤ stock ∧ (part = stock ∨ part + kerf ≤ stock ∨ relief) then
    some (stock - (part + kerf))
  else none

-- The outer Option records panic. The inner one records rejection of a trim.
theorem compiled (s p k : BitVec 32) (r : Bool) :
    RemnantRust.dev s p k r = some (leftover s.toNat p.toNat k.toNat r) ∧
    RemnantRust.release s p k r = some (leftover s.toNat p.toNat k.toNat r) := by
  by_cases large : s.toNat < p.toNat
  · simp [RemnantRust.dev, RemnantRust.release, leftover, large, Nat.not_le.mpr large]
  by_cases exactFit : p.toNat = s.toNat
  · simp [RemnantRust.dev, RemnantRust.release, leftover, exactFit]
  have le : p.toNat ≤ s.toNat := by omega
  by_cases room : k.toNat ≤ s.toNat - p.toNat
  · have fit : p.toNat + k.toNat ≤ s.toNat := by omega
    have gap := Nat.not_lt.mpr room
    simp [RemnantRust.dev, RemnantRust.release, leftover, large, exactFit, le, room, gap, fit,
      Nat.sub_sub]
  · have tight : ¬ p.toNat + k.toNat ≤ s.toNat := by omega
    have clipped : s.toNat - (p.toNat + k.toNat) = 0 := by omega
    cases r <;> simp [RemnantRust.dev, RemnantRust.release, leftover, large, exactFit, le,
      room, tight, clipped]

theorem saved_stock (s p k : BitVec 32) (rest : Nat) :
    RemnantRust.release s p k false = some (some rest) ↔
      (p.toNat = s.toNat ∧ rest = 0) ∨
      (p.toNat < s.toNat ∧ p.toNat + k.toNat + rest = s.toNat) := by
  rw [(compiled s p k false).2]
  unfold leftover
  split <;> simp_all <;> omega

end Remnant
