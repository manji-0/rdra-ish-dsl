import RdraIsh.SymActModel

/-!
# `Local` on an instance of the slot model

Shops and orders, two slots each. An order has an optional owner, a shop, whose base is
`null`; the one action creates an order and does not write its owner. The system is `Built`
(`built`), so `Local` holds of its action model (`model_local`).
-/

namespace RdraIsh.ExampleOffW

open SymAct

/-- Classes and entities: `false` the shops, `true` the orders. -/
def S : Sys Bool Bool Empty Unit Unit where
  n _ := 2
  cls e := e
  pre e := !e
  cent c := nomatch c
  cbase c := nomatch c
  creset c := nomatch c
  cany c := nomatch c
  cdom c := nomatch c
  child _ := true
  par _ := false
  opt _ := true
  obase _ := none
  ostart _ := .base
  params _ := [⟨true, .new⟩]
  guards _ := []
  effs _ := [.create 0]

theorem built : S.Built where
  new_create a p q hq _ := by
    have : p = 0 := by
      cases p with
      | zero => rfl
      | succ p => simp [S] at hq
    subst this; simp [S]
  earlier_mark a p q _ hq hr := by
    cases p with
    | zero =>
      simp only [S, List.getElem?_cons_zero, Option.some.injEq] at hq
      subst hq; cases hr
    | succ p => simp [S] at hq
  each_next _ _ _ _ _ _ _ hφ := by simp [S] at hφ

/-- `Local` holds of the system as an action model, so it meets the locality Lemmas 5 and 6
assume. -/
theorem model_local :
    Act.Local (S.model [false, true] [] [()] [()] (fun e => by cases e <;> simp)
      (fun c => nomatch c) (fun _ => List.mem_singleton_self _)
      (fun _ => List.mem_singleton_self _)) :=
  Sys.local_ built

end RdraIsh.ExampleOffW
