import RdraIsh.Search
import RdraIsh.FairnessExample

/-!
# The search on the A15 example

`ExampleFair` (FairnessExample.lean) discharges the hypotheses of `a15`. Here the search of
N9 runs on it: on the reduced cone `R` under `LoopingStop` it does not accept
(`ExampleFair.search_ok`), and `a15_search` gives the verdict on `C` from that alone.
-/

namespace RdraIsh

open LTS

namespace ExampleFair

/-- N9's search on `R` under `StopRule::Looping` does not accept. -/
theorem search_ok : ¬ R.Accepts (onT inst) (LoopingStop R canLoop)
    (fun q => trig (obsR obs rep q)) (fun q => goal (obsR obs rep q)) := fun hacc => by
  obtain ⟨ρ, hl, hb, hf, hs, hv⟩ := lasso_of_accepts LX (fun q _ => mem_LX q) hacc
  exact run_ok ρ hl hb hf hs hv

/-- Theorem A15 with the search: the verdict on `C` from the search on `R`. -/
theorem eventually_flag_search :
    C.LiveHolds (fun σ => C.FairP (onT inst) σ ∧ C.WFNext σ)
      (fun p => trig (obsC obs p)) (fun p => goal (obsC obs p)) :=
  a15_search split lemma6 extended stable LX (fun x _ => mem_LX x) LX (fun q _ => mem_LX q)
    canLoop (fun _ h => h) inst trig goal search_ok

end ExampleFair

end RdraIsh
