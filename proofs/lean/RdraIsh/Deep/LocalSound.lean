import RdraIsh.Deep.Local
import RdraIsh.Deep.Props
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The soundness of the local check, as docs/theory/local-check.md proves it

Lemma L1 (`eval_local`): a guard of a row-local built action reads only its slot. The other
lemmas follow the document.
-/

namespace RdraIsh.Deep

/-- Var `v` belongs to built entity `e`: its existence or one of its columns. -/
def OfEnt (T : TS) (e v : Nat) : Prop :=
  ∃ x, T.var? v = some x ∧ (x.kind = .exists e ∨ ∃ n b, x.kind = .column e n b)

theorem operand_local {T : TS} {e : Nat} {x : Built.Term} (hx : Built.Term.local T e x)
    {s t s' t' : Built.State} {k k' : Nat} {bound : List Nat}
    (hs : ∀ v, OfEnt T e v → getV s v k = getV s' v k')
    (ht : ∀ v, OfEnt T e v → getV t v k = getV t' v k') :
    T.operand s t [k] bound x = T.operand s' t' [k'] bound x := by
  match x, hx with
  | .slot v (.param 0), hx =>
    simp only [Built.Term.local] at hx
    have hv : OfEnt T e v := by
      cases hvar : T.var? v with
      | none => simp [hvar] at hx
      | some y =>
        rw [hvar] at hx
        refine ⟨y, hvar, ?_⟩
        cases hk : y.kind <;> simp_all
    simp [TS.operand, TS.slotAt, hs v hv]
  | .slot v (.next 0), hx =>
    simp only [Built.Term.local] at hx
    have hv : OfEnt T e v := by
      cases hvar : T.var? v with
      | none => simp [hvar] at hx
      | some y =>
        rw [hvar] at hx
        refine ⟨y, hvar, ?_⟩
        cases hk : y.kind <;> simp_all
    simp [TS.operand, TS.slotAt, ht v hv]
  | .lit _, _ => rfl
  | .int _, _ => rfl

end RdraIsh.Deep

namespace RdraIsh.Deep

theorem eval_local {T : TS} {e : Nat} {s t s' t' : Built.State} {k k' : Nat}
    (hs : ∀ v, OfEnt T e v → getV s v k = getV s' v k')
    (ht : ∀ v, OfEnt T e v → getV t v k = getV t' v k') :
    ∀ (p : Built.Pred), Built.Pred.local T e p → ∀ bound,
      T.eval s t [k] bound p = T.eval s' t' [k'] bound p
  | .tt, _, _ => by simp [TS.eval]
  | .ff, _, _ => by simp [TS.eval]
  | .cmp l op r, h, bound => by
    simp only [Built.Pred.local, Bool.and_eq_true] at h
    simp only [TS.eval, operand_local h.1 hs ht, operand_local h.2 hs ht]
  | .inn x ys, h, bound => by
    simp only [Built.Pred.local, Bool.and_eq_true, List.all_eq_true] at h
    simp only [TS.eval, operand_local h.1 hs ht]
    congr 1
    funext ⟨y, hy⟩
    simp only [operand_local (h.2 y hy) hs ht]
  | .not p, h, bound => by
    simp only [Built.Pred.local] at h
    simp only [TS.eval, eval_local hs ht p h bound]
  | .and ps, h, bound => by
    simp only [Built.Pred.local, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_local hs ht p (h ⟨p, hp⟩ (List.mem_attach _ _)) bound
  | .or ps, h, bound => by
    simp only [Built.Pred.local, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_local hs ht p (h ⟨p, hp⟩ (List.mem_attach _ _)) bound
  | .all _ _, h, _ => by simp [Built.Pred.local] at h
  | .any _ _, h, _ => by simp [Built.Pred.local] at h
  | .count _ _ _ _, h, _ => by simp [Built.Pred.local] at h

end RdraIsh.Deep

/-! ## Reading and writing a built state -/

namespace RdraIsh.Deep

theorem getV_setV_same {s : Built.State} {v k x : Nat} (hv : v < s.length)
    (hk : k < (s.getD v []).length) : getV (setV s v k x) v k = x := by
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hv, Option.getD_some] at hk
  simp [getV, setV, List.getD_eq_getElem?_getD, hv, hk]

theorem getV_setV_ne {s : Built.State} {v k x v' k' : Nat} (h : v ≠ v' ∨ k ≠ k') :
    getV (setV s v k x) v' k' = getV s v' k' := by
  by_cases hv : v = v'
  · subst hv
    have hk : k ≠ k' := by simpa using h
    by_cases hlen : v < s.length
    · simp [getV, setV, List.getD_eq_getElem?_getD, hlen, hk]
    · simp [getV, setV, List.getD_eq_getElem?_getD, hlen]
  · simp [getV, setV, List.getD_eq_getElem?_getD, hv]

theorem length_setV (s : Built.State) (v k x : Nat) : (setV s v k x).length = s.length := by
  simp [setV]

theorem inner_length_setV (s : Built.State) (v k x v' : Nat) :
    ((setV s v k x).getD v' []).length = (s.getD v' []).length := by
  simp only [setV, List.getD_eq_getElem?_getD, List.getElem?_set]
  by_cases hv : v = v'
  · subst hv
    by_cases hlen : v < s.length <;> simp [hlen]
  · simp [hv]

end RdraIsh.Deep

/-! ## Lemma L2: the effects of a row-local action -/

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

/-- Two states hold the same row: the vars of entity `e`, at slot `k` of one and `k'` of the
other. -/
def Agree (T : TS) (e : Nat) (t t' : Built.State) (k k' : Nat) : Prop :=
  ∀ v, OfEnt T e v → getV t v k = getV t' v k'

/-- Every var of entity `e` has a list, and slot `k` in it. -/
def Sh (T : TS) (e : Nat) (t : Built.State) (k : Nat) : Prop :=
  ∀ v, OfEnt T e v → v < t.length ∧ k < (t.getD v []).length

theorem Sh.setV {t : Built.State} {k : Nat} (h : Sh T e t k) (w j x : Nat) :
    Sh T e (setV t w j x) k := fun v hv =>
  ⟨by rw [length_setV]; exact (h v hv).1, by rw [inner_length_setV]; exact (h v hv).2⟩

theorem Agree.setV {t t' : Built.State} {k k' w x : Nat} (h : Agree T e t t' k k')
    (hs : Sh T e t k) (hs' : Sh T e t' k') (hw : OfEnt T e w) :
    Agree T e (setV t w k x) (setV t' w k' x) k k' := by
  intro v hv
  by_cases hvw : w = v
  · subst hvw
    rw [getV_setV_same (hs w hw).1 (hs w hw).2, getV_setV_same (hs' w hw).1 (hs' w hw).2]
  · rw [getV_setV_ne (Or.inl hvw), getV_setV_ne (Or.inl hvw)]
    exact h v hv

/-- The vars a built entity names are its own: its existence and its columns. -/
def EntVars (T : TS) (e : Nat) : Prop :=
  ∀ en, T.ent? e = some en → OfEnt T e en.exists ∧ ∀ v ∈ en.columns, OfEnt T e v

/-- A column var of `e` is a var of `e`. -/
theorem ofEnt_of_column {v : Nat} {x : Var} (hx : T.var? v = some x) {n : String} {b : Bool}
    (hk : x.kind = .column e n b) : OfEnt T e v := ⟨x, hx, Or.inr ⟨n, b, hk⟩⟩

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

/-- The var a local assignment, transition or choice writes is a var of `e`. -/
theorem local_var {v : Nat}
    (h : (match T.var? v with
      | some x => match x.kind with
        | .column e' _ _ => e' == e
        | _ => false
      | none => false) = true) : OfEnt T e v := by
  cases hv : T.var? v with
  | none => simp [hv] at h
  | some x =>
    rw [hv] at h
    cases hk : x.kind with
    | column e' n b =>
      simp only [hk, beq_iff_eq] at h
      subst h
      exact ofEnt_of_column hv hk
    | _ => simp [hk] at h

/-- One local effect keeps two accumulators that hold the same row (lemma L2, the loop). -/
theorem effStep_agree (hE : EntVars T e) {a : Action} {r : Role}
    (hp : a.params = [⟨e, r⟩]) {k k' : Nat} {s s' : Built.State}
    (hss : Agree T e s s' k k') {eff : Built.Eff} (he : Built.Eff.local T e eff)
    {t t' : Built.State} {del : List Nat} {ch : List (Nat × Nat × List Nat)}
    (ht : Agree T e t t' k k') (hsh : Sh T e t k) (hsh' : Sh T e t' k') :
    Agree T e (T.effStep a [k] s (t, del, ch) eff).1 (T.effStep a [k'] s' (t', del, ch) eff).1
        k k' ∧
      Sh T e (T.effStep a [k] s (t, del, ch) eff).1 k ∧
      Sh T e (T.effStep a [k'] s' (t', del, ch) eff).1 k' ∧
      (T.effStep a [k] s (t, del, ch) eff).2 = (T.effStep a [k'] s' (t', del, ch) eff).2 := by
  have hp0 : (a.params.getD 0 ⟨0, .existing⟩).ent = e := by simp [hp]
  match eff, he with
  | .create 0, _ =>
    simp only [TS.effStep, hp0]
    cases hent : T.ent? e with
    | none => exact ⟨ht, hsh, hsh', rfl⟩
    | some en =>
      simp only [List.getD_cons_zero]
      exact ⟨ht.setV hsh hsh' (hE en hent).1, hsh.setV _ _ _, hsh'.setV _ _ _, trivial⟩
  | .delete 0, _ => exact ⟨ht, hsh, hsh', rfl⟩
  | .assign v 0 (.lit x), he =>
    simp only [Built.Eff.local] at he
    simp only [TS.effStep, List.getD_cons_zero]
    exact ⟨ht.setV hsh hsh' (local_var he), hsh.setV _ _ _, hsh'.setV _ _ _, trivial⟩
  | .trans v 0 arms, he =>
    simp only [Built.Eff.local] at he
    have hv := local_var he
    simp only [TS.effStep, List.getD_cons_zero, hss v hv]
    split
    · exact ⟨ht, hsh, hsh', rfl⟩
    · exact ⟨ht.setV hsh hsh' hv, hsh.setV _ _ _, hsh'.setV _ _ _, rfl⟩
    · exact ⟨ht, hsh, hsh', rfl⟩
  | .choose v 0 vs, _ => exact ⟨ht, hsh, hsh', rfl⟩

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

/-- What the loop keeps for later from local effects: deletes of param 0, and choices of
param 0 on vars of `e`. -/
def Kept (T : TS) (e : Nat) (del : List Nat) (ch : List (Nat × Nat × List Nat)) : Prop :=
  (∀ p ∈ del, p = 0) ∧ ∀ c ∈ ch, c.2.1 = 0 ∧ OfEnt T e c.1

theorem effStep_kept {a : Action} {b : List Nat} {s t : Built.State} {del : List Nat}
    {ch : List (Nat × Nat × List Nat)} {eff : Built.Eff} (he : Built.Eff.local T e eff)
    (hk : Kept T e del ch) : Kept T e (T.effStep a b s (t, del, ch) eff).2.1
      (T.effStep a b s (t, del, ch) eff).2.2 := by
  match eff, he with
  | .create 0, _ =>
    simp only [TS.effStep]
    split <;> exact hk
  | .delete 0, _ =>
    refine ⟨fun p hp => ?_, hk.2⟩
    simp only [TS.effStep, List.mem_append, List.mem_singleton] at hp
    rcases hp with hp | hp
    · exact hk.1 p hp
    · exact hp
  | .assign v 0 (.lit x), _ => exact hk
  | .trans v 0 arms, he =>
    simp only [Built.Eff.local] at he
    simp only [TS.effStep]
    split
    · exact hk
    · exact hk
    · refine ⟨hk.1, fun c hc => ?_⟩
      simp only [List.mem_append, List.mem_singleton] at hc
      rcases hc with hc | hc
      · exact hk.2 c hc
      · subst hc; exact ⟨rfl, local_var he⟩
  | .choose v 0 vs, he =>
    simp only [Built.Eff.local] at he
    refine ⟨hk.1, fun c hc => ?_⟩
    simp only [TS.effStep, List.mem_append, List.mem_singleton] at hc
    rcases hc with hc | hc
    · exact hk.2 c hc
    · subst hc; exact ⟨rfl, local_var he⟩

/-- The loop over local effects keeps two accumulators that hold the same row, with the same
deletes and choices, of the kept kind. -/
theorem fold_agree (hE : EntVars T e) {a : Action} {r : Role} (hp : a.params = [⟨e, r⟩])
    {k k' : Nat} {s s' : Built.State} (hss : Agree T e s s' k k') :
    ∀ (effs : List Built.Eff), (∀ x ∈ effs, Built.Eff.local T e x) →
    ∀ (t t' : Built.State) (del : List Nat) (ch : List (Nat × Nat × List Nat)),
      Agree T e t t' k k' → Sh T e t k → Sh T e t' k' → Kept T e del ch →
      let r1 := effs.foldl (T.effStep a [k] s) (t, del, ch)
      let r2 := effs.foldl (T.effStep a [k'] s') (t', del, ch)
      Agree T e r1.1 r2.1 k k' ∧ Sh T e r1.1 k ∧ Sh T e r2.1 k' ∧ r1.2 = r2.2 ∧
        Kept T e r1.2.1 r1.2.2
  | [], _, t, t', del, ch, ht, hsh, hsh', hk => ⟨ht, hsh, hsh', rfl, hk⟩
  | x :: xs, hl, t, t', del, ch, ht, hsh, hsh', hk => by
    have hx := hl x (List.mem_cons_self ..)
    obtain ⟨h1, h2, h3, h4⟩ := effStep_agree hE hp hss hx ht hsh hsh' (del := del) (ch := ch)
    have hk' := effStep_kept (a := a) (b := [k]) (s := s) (t := t) hx hk
    simp only [List.foldl_cons]
    have heq : T.effStep a [k'] s' (t', del, ch) x =
        ((T.effStep a [k'] s' (t', del, ch) x).1, (T.effStep a [k] s (t, del, ch) x).2) := by
      rw [h4]
    rw [heq]
    exact fold_agree hE hp hss xs (fun y hy => hl y (List.mem_cons_of_mem _ hy)) _ _ _ _
      h1 h2 h3 hk'

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

/-- Writing the same values, one var of `e` after another, keeps the row and the shapes. -/
theorem foldl_setV_agree (f : Nat → Nat) :
    ∀ (vs : List Nat), (∀ v ∈ vs, OfEnt T e v) →
    ∀ {t t' : Built.State} {k k' : Nat}, Agree T e t t' k k' → Sh T e t k → Sh T e t' k' →
      Agree T e (vs.foldl (fun t v => setV t v k (f v)) t)
        (vs.foldl (fun t v => setV t v k' (f v)) t') k k' ∧
      Sh T e (vs.foldl (fun t v => setV t v k (f v)) t) k ∧
      Sh T e (vs.foldl (fun t v => setV t v k' (f v)) t') k'
  | [], _, _, _, _, _, ht, hsh, hsh' => ⟨ht, hsh, hsh'⟩
  | v :: vs, hv, _, _, _, _, ht, hsh, hsh' => by
    simp only [List.foldl_cons]
    exact foldl_setV_agree f vs (fun w hw => hv w (List.mem_cons_of_mem _ hw))
      (ht.setV hsh hsh' (hv v (List.mem_cons_self ..))) (hsh.setV _ _ _) (hsh'.setV _ _ _)

theorem delStep_agree (hE : EntVars T e) {a : Action} {r : Role} (hp : a.params = [⟨e, r⟩])
    {k k' : Nat} {t t' : Built.State} (ht : Agree T e t t' k k') (hsh : Sh T e t k)
    (hsh' : Sh T e t' k') :
    Agree T e (T.delStep a [k] t 0) (T.delStep a [k'] t' 0) k k' ∧
      Sh T e (T.delStep a [k] t 0) k ∧ Sh T e (T.delStep a [k'] t' 0) k' := by
  have hp0 : (a.params.getD 0 ⟨0, .existing⟩).ent = e := by simp [hp]
  simp only [TS.delStep, hp0, List.getD_cons_zero]
  cases hent : T.ent? e with
  | none => exact ⟨ht, hsh, hsh'⟩
  | some en =>
    simp only
    obtain ⟨h1, h2, h3⟩ := foldl_setV_agree (T := T) (e := e)
      (fun v => (T.var? v).map (·.base) |>.getD 0) en.columns (hE en hent).2 ht hsh hsh'
    exact ⟨h1.setV h2 h3 (hE en hent).1, h2.setV _ _ _, h3.setV _ _ _⟩

theorem dels_agree (hE : EntVars T e) {a : Action} {r : Role} (hp : a.params = [⟨e, r⟩])
    {k k' : Nat} : ∀ (del : List Nat), (∀ p ∈ del, p = 0) →
    ∀ {t t' : Built.State}, Agree T e t t' k k' → Sh T e t k → Sh T e t' k' →
      Agree T e (del.foldl (T.delStep a [k]) t) (del.foldl (T.delStep a [k']) t') k k' ∧
      Sh T e (del.foldl (T.delStep a [k]) t) k ∧ Sh T e (del.foldl (T.delStep a [k']) t') k'
  | [], _, _, _, ht, hsh, hsh' => ⟨ht, hsh, hsh'⟩
  | p :: ps, hd, _, _, ht, hsh, hsh' => by
    simp only [List.foldl_cons]
    have : p = 0 := hd p (List.mem_cons_self ..)
    subst this
    obtain ⟨h1, h2, h3⟩ := delStep_agree hE hp ht hsh hsh'
    exact dels_agree hE hp ps (fun q hq => hd q (List.mem_cons_of_mem _ hq)) h1 h2 h3

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

/-- Two lists of one length whose elements are pairwise related. -/
def Both {α β : Type} (R : α → β → Prop) : List α → List β → Prop
  | [], [] => True
  | x :: xs, y :: ys => R x y ∧ Both R xs ys
  | _, _ => False

theorem both_map {α β γ : Type} (l : List α) (f : α → β) (g : α → γ) (R : β → γ → Prop)
    (h : ∀ x ∈ l, R (f x) (g x)) : Both R (l.map f) (l.map g) := by
  induction l with
  | nil => simp [Both]
  | cons x xs ih =>
    simp only [List.map_cons, Both]
    exact ⟨h x (List.mem_cons_self ..), ih fun y hy => h y (List.mem_cons_of_mem _ hy)⟩

/-- The choices with their slot given: a pick at slot `k` is a pick at slot 0 moved to `k`. -/
theorem picks_slot : ∀ (L : List (Nat × List Nat)) (k : Nat),
    TS.picks (L.map fun (v, vs) => (v, k, vs)) =
      (TS.picks (L.map fun (v, vs) => (v, 0, vs))).map
        (List.map fun (v, _, x) => (v, k, x))
  | [], _ => by simp [TS.picks]
  | (v, vs) :: L, k => by
    simp only [List.map_cons, TS.picks, picks_slot L k, List.map_flatMap, List.map_map]
    congr 1

/-- Applying a pick of values to vars of `e` keeps the row and the shapes. -/
theorem applyPick_agree : ∀ (pk : List (Nat × Nat × Nat)), (∀ c ∈ pk, OfEnt T e c.1) →
    ∀ {t t' : Built.State} {k k' : Nat}, Agree T e t t' k k' → Sh T e t k → Sh T e t' k' →
      Agree T e (TS.applyPick t (pk.map fun (v, _, x) => (v, k, x)))
        (TS.applyPick t' (pk.map fun (v, _, x) => (v, k', x))) k k' ∧
      Sh T e (TS.applyPick t (pk.map fun (v, _, x) => (v, k, x))) k ∧
      Sh T e (TS.applyPick t' (pk.map fun (v, _, x) => (v, k', x))) k'
  | [], _, _, _, _, _, ht, hsh, hsh' => ⟨ht, hsh, hsh'⟩
  | (v, j, x) :: pk, hv, _, _, _, _, ht, hsh, hsh' => by
    simp only [List.map_cons, TS.applyPick, List.foldl_cons]
    exact applyPick_agree pk (fun c hc => hv c (List.mem_cons_of_mem _ hc))
      (ht.setV hsh hsh' (hv _ (List.mem_cons_self ..))) (hsh.setV _ _ _) (hsh'.setV _ _ _)

/-- Every value a pick writes is one of its choices' vars. -/
theorem mem_picks_var : ∀ (L : List (Nat × Nat × List Nat)) (pk : List (Nat × Nat × Nat)),
    pk ∈ TS.picks L → ∀ c ∈ pk, ∃ c' ∈ L, c.1 = c'.1
  | [], pk, h, c, hc => by simp [TS.picks] at h; subst h; simp at hc
  | (v, j, vs) :: L, pk, h, c, hc => by
    simp only [TS.picks, List.mem_flatMap, List.mem_map] at h
    obtain ⟨x, _, rest, hrest, rfl⟩ := h
    simp only [List.mem_cons] at hc
    rcases hc with rfl | hc
    · exact ⟨(v, j, vs), List.mem_cons_self .., rfl⟩
    · obtain ⟨c', hc', heq⟩ := mem_picks_var L rest hrest c hc
      exact ⟨c', List.mem_cons_of_mem _ hc', heq⟩

/-- Lemma L2: the effects of a row-local action from two states that hold the same row are
pairwise the same row, and keep the shapes. -/
theorem effects_agree (hE : EntVars T e) {a : Action} {r : Role} (hp : a.params = [⟨e, r⟩])
    (hl : ∀ x ∈ a.effects, Built.Eff.local T e x) {k k' : Nat} {s s' : Built.State}
    (hss : Agree T e s s' k k') (hsh : Sh T e s k) (hsh' : Sh T e s' k') :
    Both (fun t t' => Agree T e t t' k k' ∧ Sh T e t k ∧ Sh T e t' k')
      (T.effects a [k] s) (T.effects a [k'] s') := by
  obtain ⟨h1, h2, h3, h4, hk⟩ := fold_agree hE hp hss a.effects hl s s' [] []
    hss hsh hsh' ⟨by simp, by simp⟩
  simp only [TS.effects]
  generalize hr1 : a.effects.foldl (T.effStep a [k] s) (s, [], []) = r1 at h1 h2 h3 h4 hk
  generalize hr2 : a.effects.foldl (T.effStep a [k'] s') (s', [], []) = r2 at h1 h2 h3 h4 hk
  obtain ⟨t, del, ch⟩ := r1
  obtain ⟨t', del', ch'⟩ := r2
  simp only at h1 h2 h3 h4 hk
  obtain ⟨rfl, rfl⟩ := Prod.mk.injEq _ _ _ _ ▸ h4
  obtain ⟨d1, d2, d3⟩ := dels_agree hE hp del hk.1 h1 h2 h3
  -- The choices kept, all on param 0, with their slot.
  let L := (ch.filter fun (_, p, _) => !del.contains p).map fun (v, _, vs) => (v, vs)
  have hch : ∀ kk, (ch.filter fun (_, p, _) => !del.contains p).map
      (fun (v, p, vs) => (v, [kk].getD p 0, vs)) = L.map fun (v, vs) => (v, kk, vs) := by
    intro kk
    simp only [L, List.map_map]
    apply List.map_congr_left
    intro c hc
    have := (hk.2 c (List.mem_filter.mp hc).1).1
    obtain ⟨v, p, vs⟩ := c
    simp only at this
    subst this
    simp
  rw [hch k, hch k', picks_slot L k, picks_slot L k', List.map_map, List.map_map]
  have hvars : ∀ pk ∈ TS.picks (L.map fun (v, vs) => (v, 0, vs)), ∀ c ∈ pk, OfEnt T e c.1 := by
    intro pk hpk c hc
    obtain ⟨c', hc', heq⟩ := mem_picks_var _ pk hpk c hc
    simp only [L, List.map_map, List.mem_map] at hc'
    obtain ⟨c0, hc0, rfl⟩ := hc'
    rw [heq]
    exact (hk.2 c0 (List.mem_filter.mp hc0).1).2
  simp only [List.map_map]
  apply both_map
  intro pk hpk
  exact applyPick_agree pk (hvars pk (by simpa [L, List.map_map] using hpk)) d1 d2 d3

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

theorem both_filter {α β : Type} {R : α → β → Prop} {p : α → Bool} {q : β → Bool} :
    ∀ {l : List α} {l' : List β}, Both R l l' → (∀ x y, R x y → p x = q y) →
      Both R (l.filter p) (l'.filter q)
  | [], [], _, _ => by simp [Both]
  | x :: xs, y :: ys, ⟨hxy, hrest⟩, h => by
    simp only [List.filter_cons, h x y hxy]
    split
    · exact ⟨hxy, both_filter hrest h⟩
    · exact both_filter hrest h
  | [], _ :: _, h, _ => by simp [Both] at h
  | _ :: _, [], h, _ => by simp [Both] at h

/-- A row-local built action on entity `e`. -/
structure RowLocal (T : TS) (e : Nat) (a : Action) (r : Role) : Prop where
  params : a.params = [⟨e, r⟩]
  guards : ∀ g ∈ a.guards, Built.Pred.local T e g
  effects : ∀ x ∈ a.effects, Built.Eff.local T e x

/-- Lemma L3: the successors of a row-local action whose guards hold, from two states that
hold the same row, are pairwise the same row. -/
theorem posts_agree (hE : EntVars T e) {a : Action} {r : Role} (hb : RowLocal T e a r)
    {k k' : Nat} {s s' : Built.State} (hss : Agree T e s s' k k') (hsh : Sh T e s k)
    (hsh' : Sh T e s' k') :
    Both (fun t t' => Agree T e t t' k k' ∧ Sh T e t k ∧ Sh T e t' k')
      ((T.effects a [k] s).filter fun t => a.guards.all fun g => T.eval s t [k] [] g)
      ((T.effects a [k'] s').filter fun t => a.guards.all fun g => T.eval s' t [k'] [] g) := by
  apply both_filter (effects_agree hE hb.params hb.effects hss hsh hsh')
  intro t t' ⟨htt, _, _⟩
  have hg : ∀ g ∈ a.guards, T.eval s t [k] [] g = T.eval s' t' [k'] [] g :=
    fun g hg => eval_local hss htt g (hb.guards g hg) []
  rw [Bool.eq_iff_iff]
  simp only [List.all_eq_true]
  exact ⟨fun h g hm => hg g hm ▸ h g hm, fun h g hm => (hg g hm).symm ▸ h g hm⟩

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

/-- `t` differs from `S` at most in the vars of `e` at slot `k`, and has its shape. -/
def Touch (T : TS) (e : Nat) (S t : Built.State) (k : Nat) : Prop :=
  t.length = S.length ∧ (∀ v, (t.getD v []).length = (S.getD v []).length) ∧
    ∀ v j, ¬(OfEnt T e v ∧ j = k) → getV t v j = getV S v j

theorem Touch.refl (S : Built.State) (k : Nat) : Touch T e S S k := ⟨rfl, fun _ => rfl, fun _ _ _ => rfl⟩

theorem Touch.setV {S t : Built.State} {k w x : Nat} (h : Touch T e S t k) (hw : OfEnt T e w) :
    Touch T e S (setV t w k x) k := by
  refine ⟨by rw [length_setV]; exact h.1, fun v => by rw [inner_length_setV]; exact h.2.1 v,
    fun v j hvj => ?_⟩
  have hne : w ≠ v ∨ k ≠ j := by
    by_cases hv : w = v
    · subst hv; exact Or.inr fun hk => hvj ⟨hw, hk.symm⟩
    · exact Or.inl hv
  rw [getV_setV_ne hne]
  exact h.2.2 v j hvj

theorem effStep_touch (hE : EntVars T e) {a : Action} {r : Role} (hp : a.params = [⟨e, r⟩])
    {k : Nat} {s S t : Built.State} {del : List Nat} {ch : List (Nat × Nat × List Nat)}
    {eff : Built.Eff} (he : Built.Eff.local T e eff) (ht : Touch T e S t k) :
    Touch T e S (T.effStep a [k] s (t, del, ch) eff).1 k := by
  have hp0 : (a.params.getD 0 ⟨0, .existing⟩).ent = e := by simp [hp]
  match eff, he with
  | .create 0, _ =>
    simp only [TS.effStep, hp0]
    cases hent : T.ent? e with
    | none => exact ht
    | some en => exact ht.setV (hE en hent).1
  | .delete 0, _ => exact ht
  | .assign v 0 (.lit x), he =>
    simp only [Built.Eff.local] at he
    exact ht.setV (local_var he)
  | .trans v 0 arms, he =>
    simp only [Built.Eff.local] at he
    simp only [TS.effStep]
    split
    · exact ht
    · exact ht.setV (local_var he)
    · exact ht
  | .choose v 0 vs, _ => exact ht

theorem fold_touch (hE : EntVars T e) {a : Action} {r : Role} (hp : a.params = [⟨e, r⟩])
    {k : Nat} {s S : Built.State} :
    ∀ (effs : List Built.Eff), (∀ x ∈ effs, Built.Eff.local T e x) →
    ∀ (acc : TS.Acc), Touch T e S acc.1 k →
      Touch T e S (effs.foldl (T.effStep a [k] s) acc).1 k
  | [], _, _, h => h
  | x :: xs, hl, (t, del, ch), h => by
    simp only [List.foldl_cons]
    exact fold_touch hE hp xs (fun y hy => hl y (List.mem_cons_of_mem _ hy)) _
      (effStep_touch hE hp (hl x (List.mem_cons_self ..)) h)

theorem foldl_setV_touch {k : Nat} {S : Built.State} (f : Nat → Nat) :
    ∀ (vs : List Nat), (∀ v ∈ vs, OfEnt T e v) → ∀ {t : Built.State}, Touch T e S t k →
      Touch T e S (vs.foldl (fun t v => setV t v k (f v)) t) k
  | [], _, _, h => h
  | v :: vs, hv, _, h => by
    simp only [List.foldl_cons]
    exact foldl_setV_touch f vs (fun w hw => hv w (List.mem_cons_of_mem _ hw))
      (h.setV (hv v (List.mem_cons_self ..)))

theorem dels_touch (hE : EntVars T e) {a : Action} {r : Role} (hp : a.params = [⟨e, r⟩])
    {k : Nat} {S : Built.State} : ∀ (del : List Nat), (∀ p ∈ del, p = 0) →
    ∀ {t : Built.State}, Touch T e S t k → Touch T e S (del.foldl (T.delStep a [k]) t) k
  | [], _, _, h => h
  | p :: ps, hd, t, h => by
    simp only [List.foldl_cons]
    have : p = 0 := hd p (List.mem_cons_self ..)
    subst this
    apply dels_touch hE hp ps (fun q hq => hd q (List.mem_cons_of_mem _ hq))
    have hp0 : (a.params.getD 0 ⟨0, .existing⟩).ent = e := by simp [hp]
    simp only [TS.delStep, hp0, List.getD_cons_zero]
    cases hent : T.ent? e with
    | none => exact h
    | some en =>
      simp only
      exact (foldl_setV_touch _ en.columns (hE en hent).2 h).setV (hE en hent).1

theorem applyPick_touch {k : Nat} {S : Built.State} : ∀ (pk : List (Nat × Nat × Nat)),
    (∀ c ∈ pk, OfEnt T e c.1) → ∀ {t : Built.State}, Touch T e S t k →
      Touch T e S (TS.applyPick t (pk.map fun (v, _, x) => (v, k, x))) k
  | [], _, _, h => h
  | (v, j, x) :: pk, hv, t, h => by
    simp only [List.map_cons, TS.applyPick, List.foldl_cons]
    exact applyPick_touch pk (fun c hc => hv c (List.mem_cons_of_mem _ hc))
      (h.setV (hv _ (List.mem_cons_self ..)))

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

/-- Every successor of a row-local action differs from its pre-state at most in the action's
row. -/
theorem effects_touch (hE : EntVars T e) {a : Action} {r : Role} (hp : a.params = [⟨e, r⟩])
    (hl : ∀ x ∈ a.effects, Built.Eff.local T e x) {k : Nat} {S : Built.State}
    (hsh : Sh T e S k) : ∀ t ∈ T.effects a [k] S, Touch T e S t k := by
  have hagree : Agree T e S S k k := fun _ _ => rfl
  obtain ⟨-, -, -, -, hk⟩ := fold_agree hE hp hagree a.effects hl S S [] [] hagree hsh hsh
    ⟨by simp, by simp⟩
  have htouch := fold_touch hE hp (s := S) (S := S) (k := k) a.effects hl (S, [], []) (Touch.refl S k)
  simp only [TS.effects]
  generalize a.effects.foldl (T.effStep a [k] S) (S, [], []) = r at hk htouch
  obtain ⟨t, del, ch⟩ := r
  simp only at hk htouch
  have hdel := dels_touch hE hp del hk.1 htouch
  intro u hu
  simp only [List.mem_map] at hu
  obtain ⟨pk, hpk, rfl⟩ := hu
  -- Every choice kept is on param 0, so its slot is `k`.
  have hch : (ch.filter fun (_, p, _) => !del.contains p).map
      (fun (v, p, vs) => (v, [k].getD p 0, vs)) =
      ((ch.filter fun (_, p, _) => !del.contains p).map fun (v, _, vs) => (v, vs)).map
        fun (v, vs) => (v, k, vs) := by
    simp only [List.map_map]
    apply List.map_congr_left
    intro c hc
    have := (hk.2 c (List.mem_filter.mp hc).1).1
    obtain ⟨v, p, vs⟩ := c
    simp only at this
    subst this
    simp
  rw [hch, picks_slot] at hpk
  simp only [List.mem_map] at hpk
  obtain ⟨pk0, hpk0, rfl⟩ := hpk
  apply applyPick_touch pk0 _ hdel
  intro c hc
  obtain ⟨c', hc', heq⟩ := mem_picks_var _ pk0 hpk0 c hc
  simp only [List.map_map, List.mem_map] at hc'
  obtain ⟨c0, hc0, rfl⟩ := hc'
  rw [heq]
  exact (hk.2 c0 (List.mem_filter.mp hc0).1).2

end RdraIsh.Deep

/-! ## The model's steps in Core₀ (lemma S1) -/

namespace RdraIsh.Deep

/-- The guards an action reads: its own and those of its writes' choices. -/
def Act.guards (a : Act) : List Guard :=
  a.guard :: a.writes.flatMap fun w => w.choices.filterMap (·.guard)

theorem mem_product_guard : ∀ (opts : List (Nat × List (Val × Option Guard)))
    (pick : List (Nat × Val × Option Guard)), pick ∈ product opts →
    ∀ y ∈ pick, ∃ o ∈ opts, (y.2.1, y.2.2) ∈ o.2
  | [], pick, h, y, hy => by simp [product] at h; subst h; simp at hy
  | (col, os) :: rest, pick, h, y, hy => by
    simp only [product, List.mem_flatMap, List.mem_map] at h
    obtain ⟨⟨v, g⟩, hvg, tail, htail, rfl⟩ := h
    simp only [List.mem_cons] at hy
    rcases hy with rfl | hy
    · exact ⟨(col, os), List.mem_cons_self .., hvg⟩
    · obtain ⟨o, ho, hm⟩ := mem_product_guard rest tail htail y hy
      exact ⟨o, List.mem_cons_of_mem _ ho, hm⟩

theorem mem_options_guard {m : Nat} {cols : List Col} {r : Row} {read : Src → Option Val}
    {w : Write} {v : Val} {g : Option Guard} (h : (v, g) ∈ w.options m cols r read) :
    ∃ c ∈ w.choices, g = c.guard := by
  simp only [Write.options, List.mem_flatMap] at h
  obtain ⟨c, hc, h⟩ := h
  refine ⟨c, hc, ?_⟩
  split at h
  · simp at h
  · split at h
    · split at h
      · simp at h; exact h.2
      · simp at h
    · split at h
      · split at h
        · simp only [List.mem_map, List.mem_filter] at h
          obtain ⟨_, _, h⟩ := h
          exact (Prod.mk.inj h).2.symm
        · simp at h
      · simp at h; exact h.2

theorem filterMap_congr' {α β : Type} {f g : α → Option β} :
    ∀ {l : List α}, (∀ x ∈ l, f x = g x) → l.filterMap f = l.filterMap g
  | [], _ => rfl
  | x :: xs, h => by
    simp only [List.filterMap_cons, h x (List.mem_cons_self ..),
      filterMap_congr' fun y hy => h y (List.mem_cons_of_mem _ hy)]

/-- `Act.post` reads its guard predicate only on the action's guards. -/
theorem post_congr {a : Act} {m : Nat} {e : Ent} {h1 h2 : Row → Guard → Bool}
    {parent : Row → Nat → Nat → Option Val} {owners : List (Option Nat)} {r : Row}
    (h : ∀ x, ∀ g ∈ Act.guards a, h1 x g = h2 x g) :
    a.post m e h1 parent owners r = a.post m e h2 parent owners r := by
  have hg : ∀ x, h1 x a.guard = h2 x a.guard := fun x => h x _ (List.mem_cons_self ..)
  unfold Act.post
  split
  · rw [hg r]
  · apply filterMap_congr'
    intro pick hpick
    dsimp only
    refine ite_congr (propext ?_) (fun _ => rfl) (fun _ => rfl)
    simp only [hg, Bool.and_eq_true, List.all_eq_true]
    refine and_congr Iff.rfl ?_
    -- Every guard of the pick is a choice's guard of one of the action's writes.
    have hmem : ∀ y ∈ pick, ∀ g', y.2.2 = some g' → g' ∈ Act.guards a := by
      intro y hy g' hg'
      obtain ⟨o, ho, hyo⟩ := mem_product_guard _ pick hpick y hy
      simp only [List.mem_append, List.mem_map] at ho
      rcases ho with ⟨w, hw, rfl⟩ | ho
      · obtain ⟨c, hc, hcg⟩ := mem_options_guard hyo
        refine List.mem_cons_of_mem _ (List.mem_flatMap.mpr ⟨w, hw, ?_⟩)
        exact List.mem_filterMap.mpr ⟨c, hc, hcg ▸ hg'⟩
      · split at ho
        · simp only [List.mem_map] at ho
          obtain ⟨_, _, rfl⟩ := ho
          simp only [List.mem_map] at hyo
          obtain ⟨_, _, hyo⟩ := hyo
          rw [← (Prod.mk.inj hyo).2] at hg'
          simp at hg'
        · simp at ho
    refine ⟨fun hall y hy => ?_, fun hall y hy => ?_⟩
    · have := hall y hy
      cases hy2 : y.2.2 with
      | none => simp
      | some g' =>
        rw [hy2] at this
        simpa [h _ g' (hmem y hy g' hy2)] using this
    · have := hall y hy
      cases hy2 : y.2.2 with
      | none => simp
      | some g' =>
        rw [hy2] at this
        simpa [h _ g' (hmem y hy g' hy2)] using this

end RdraIsh.Deep

namespace RdraIsh.Deep

/-- On a guard of the step's row, without quantifiers, `Model.guardHolds` reads the row it is
given, whatever the state, slot and other row. -/
theorem guardHolds_row (M : Model) (s : State) (i k : Nat) (x : Row) {g : Guard}
    (hg : ∀ rd ∈ g, rd.place = .param ∧ rd.quants = []) :
    M.guardHolds s i k none x g = rowHolds x g := by
  simp only [Model.guardHolds, rowHolds]
  rw [Bool.eq_iff_iff]
  simp only [List.all_eq_true]
  have hrd : ∀ rd ∈ g, M.readHolds s i k x none rd = rd.body.eval x := by
    intro rd hm
    obtain ⟨hp, hq⟩ := hg rd hm
    simp [Model.readHolds, hp, hq]
  exact ⟨fun h rd hm => hrd rd hm ▸ h rd hm, fun h rd hm => (hrd rd hm).symm ▸ h rd hm⟩

theorem flatMap_congr' {α β : Type} {f g : α → List β} :
    ∀ {l : List α}, (∀ x ∈ l, f x = g x) → l.flatMap f = l.flatMap g
  | [], _ => rfl
  | x :: xs, h => by
    simp only [List.flatMap_cons, h x (List.mem_cons_self ..),
      flatMap_congr' fun y hy => h y (List.mem_cons_of_mem _ hy)]

theorem options_read_congr {m : Nat} {cols : List Col} {r : Row} {read1 read2 : Src → Option Val}
    {w : Write} (h : ∀ c ∈ w.choices, ∀ src, c.copy = some src → read1 src = read2 src) :
    w.options m cols r read1 = w.options m cols r read2 := by
  simp only [Write.options]
  apply flatMap_congr'
  intro c hc
  cases hcp : c.copy with
  | none => simp [hcp]
  | some src => simp [hcp, h c hc src hcp]

end RdraIsh.Deep

namespace RdraIsh.Deep

/-- Every copy of `a` reads the step's own row. -/
def OwnCopies (a : Act) : Prop := ∀ w ∈ a.writes, ∀ c ∈ w.choices, (c.copy.all Src.isOwn) = true

theorem OwnCopies.of_none {a : Act} (h : ∀ w ∈ a.writes, ∀ c ∈ w.choices, c.copy = none) :
    OwnCopies a := fun w hw c hc => by simp [h w hw c hc]

/-- With copies from the row alone, `Act.post` never reads a parent. -/
theorem post_parent_congr {a : Act} {m : Nat} {e : Ent} {h : Row → Guard → Bool}
    {p1 p2 : Row → Nat → Nat → Option Val} {owners : List (Option Nat)} {r : Row}
    (hc : OwnCopies a) :
    a.post m e h p1 owners r = a.post m e h p2 owners r := by
  unfold Act.post
  split
  · rfl
  · dsimp only
    congr 2
    congr 1
    apply List.map_congr_left
    intro w hw
    rw [options_read_congr fun c hcm src hsrc => ?_]
    have := hc w hw c hcm
    rw [hsrc] at this
    cases src with
    | own col => rfl
    | parent k col => simp [Src.isOwn] at this

end RdraIsh.Deep

namespace RdraIsh.Deep

/-- What `Model.core0` gives, unpacked. -/
structure Core0 (M : Model) : Prop where
  splits : M.splits = []
  keys : ∀ e ∈ M.ents, e.keys = []
  other : ∀ a ∈ M.acts, a.other = none
  guards : ∀ a ∈ M.acts, ∀ g ∈ Act.guards a, ∀ rd ∈ g, rd.place = .param ∧ rd.quants = []
  copies : ∀ a ∈ M.acts, OwnCopies a
  pathFree : M.pathFree = true

theorem Core0.of {M : Model} (h : M.core0 = true) : Core0 M := by
  simp only [Model.core0, Bool.and_eq_true, List.isEmpty_iff, List.all_eq_true,
    Option.isNone_iff_eq_none, beq_iff_eq] at h
  obtain ⟨⟨⟨⟨hs, hk⟩, -⟩, ha⟩, hpf⟩ := h
  refine ⟨hs, hk, fun a hm => (ha a hm).1.1, fun a hm g hg rd hrd => ?_,
    fun a hm w hw c hc => ((ha a hm).2 w hw c hc).1, hpf⟩
  simp only [Act.guards, List.mem_cons, List.mem_flatMap, List.mem_filterMap] at hg
  rcases hg with rfl | ⟨w, hw, c, hc, hcg⟩
  · exact (ha a hm).1.2 rd hrd
  · have := ((ha a hm).2 w hw c hc).2
    rw [hcg] at this
    simp only [Option.all_some, List.all_eq_true, Bool.and_eq_true, beq_iff_eq,
      List.isEmpty_iff] at this
    exact this rd hrd

/-- Lemma S1: in `Core₀`, a successor of `s` is `s` with one row replaced, at a slot an action
binds, by a row of `Act.post` read with `rowHolds`, no parent and no owners. -/
theorem succ_core0_label {M : Model} (hc : Core0 M) {m : Nat} {s t : State} (j : Nat) :
    (∃ l, (l, t) ∈ M.succ m s ∧ l.act = j) ↔
      ∃ a, M.acts[j]? = some a ∧ ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        ∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) [] (s.row a.ent k), t = s.put a.ent k r := by
  -- The model's post with its guard predicate and parent is the check's.
  have hpost : ∀ a ∈ M.acts, ∀ e (k : Nat) os, os = [] →
      a.post m e (M.guardHolds s a.ent k none) (M.parentVal s a.ent) os (s.row a.ent k) =
        a.post m e rowHolds (fun _ _ _ => none) [] (s.row a.ent k) := by
    intro a ha e k os hos
    subst hos
    rw [post_congr (h2 := rowHolds) fun x g hg => guardHolds_row M s a.ent k x (hc.guards a ha g hg),
      post_parent_congr (hc.copies a ha)]
  have hown : ∀ (a : Act) (e : Ent), e ∈ M.ents → ∀ os, os ∈ a.ownerChoices e s ↔ os = [] := by
    intro a e he os
    have hk := hc.keys e he
    unfold Act.ownerChoices
    split <;> simp [hk, cartesian, Ent.baseOwners]
  have hdel : ∀ i k, M.deleteOk s i k = true := by
    intro i k
    simp only [Model.deleteOk, List.all_eq_true]
    intro ⟨c, ci⟩ hci
    have : c ∈ M.ents := List.mem_of_getElem? (List.mem_zipIdx_iff_getElem?.mp hci)
    simp [hc.keys c this]
  constructor
  · rintro ⟨l, h, rfl⟩
    have hsa : (l, t) ∈ M.succActs m s := by
      rw [Model.succ_pathFree hc.pathFree] at h
      unfold Model.succBase at h
      rw [hc.splits] at h
      simpa using h
    rcases Model.mem_succActs hsa with ⟨a, e, k, os, r, ha, -, he, hk, hr, rfl, -, hos, hj⟩ |
        ⟨a, o, -, -, -, -, -, -, -, -, ha, ho, -⟩
    · have he' : e ∈ M.ents := List.mem_of_getElem? he
      rw [hpost a ha e k os ((hown a e he' os).mp hos)] at hr
      exact ⟨a, hj, e, he, k, hk, r, hr, rfl⟩
    · rw [hc.other a ha] at ho; cases ho
  · rintro ⟨a, hj, e, he, k, hk, r, hr, rfl⟩
    have ha := List.mem_of_getElem? hj
    refine ⟨{ act := j, slot := k }, ?_, rfl⟩
    rw [Model.succ_pathFree hc.pathFree]
    unfold Model.succBase
    rw [hc.splits]
    simp only [List.zipIdx_nil, List.flatMap_nil, List.append_nil]
    unfold Model.succActs
    simp only [List.mem_flatMap]
    refine ⟨(a, j), List.mem_zipIdx_iff_getElem?.mpr hj, ?_⟩
    simp only [hc.other a ha, he, List.mem_flatMap]
    refine ⟨k, hk, ?_⟩
    have he' : e ∈ M.ents := List.mem_of_getElem? he
    simp only [hdel, Bool.not_true, Bool.and_false, Bool.false_eq_true, ite_false,
      List.mem_flatMap, List.mem_map]
    refine ⟨[], (hown a e he' []).mpr rfl, r, ?_, rfl⟩
    rw [hpost a ha e k [] rfl]
    exact hr

/-- Lemma S1 without the label. -/
theorem succ_core0 {M : Model} (hc : Core0 M) {m : Nat} {s t : State} :
    (∃ l, (l, t) ∈ M.succ m s) ↔
      ∃ a ∈ M.acts, ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        ∃ r ∈ a.post m e rowHolds (fun _ _ _ => none) [] (s.row a.ent k), t = s.put a.ent k r := by
  constructor
  · rintro ⟨l, h⟩
    obtain ⟨a, hj, rest⟩ := (succ_core0_label hc l.act).mp ⟨l, h, rfl⟩
    exact ⟨a, List.mem_of_getElem? hj, rest⟩
  · rintro ⟨a, ha, rest⟩
    obtain ⟨j, hj⟩ := List.mem_iff_getElem?.mp ha
    obtain ⟨l, h, -⟩ := (succ_core0_label hc j).mpr ⟨a, hj, rest⟩
    exact ⟨l, h⟩

end RdraIsh.Deep

/-! ## Rows put into a built state -/

namespace RdraIsh.Deep

variable {T : TS} {e : Nat}

/-- Writing a list of values to vars of `e`, at slot `k` of one state and `k'` of another,
keeps the row and the shapes. -/
theorem foldl_pairs_agree : ∀ (xs : List (Nat × Nat)), (∀ p ∈ xs, OfEnt T e p.1) →
    ∀ {t t' : Built.State} {k k' : Nat}, Agree T e t t' k k' → Sh T e t k → Sh T e t' k' →
      Agree T e (xs.foldl (fun t (v, x) => setV t v k x) t)
        (xs.foldl (fun t (v, x) => setV t v k' x) t') k k' ∧
      Sh T e (xs.foldl (fun t (v, x) => setV t v k x) t) k ∧
      Sh T e (xs.foldl (fun t (v, x) => setV t v k' x) t') k'
  | [], _, _, _, _, _, ht, hsh, hsh' => ⟨ht, hsh, hsh'⟩
  | (v, x) :: xs, hv, _, _, _, _, ht, hsh, hsh' => by
    simp only [List.foldl_cons]
    exact foldl_pairs_agree xs (fun p hp => hv p (List.mem_cons_of_mem _ hp))
      (ht.setV hsh hsh' (hv _ (List.mem_cons_self ..))) (hsh.setV _ _ _) (hsh'.setV _ _ _)

theorem foldl_pairs_touch {k : Nat} {S : Built.State} : ∀ (xs : List (Nat × Nat)),
    (∀ p ∈ xs, OfEnt T e p.1) → ∀ {t : Built.State}, Touch T e S t k →
      Touch T e S (xs.foldl (fun t (v, x) => setV t v k x) t) k
  | [], _, _, h => h
  | (v, x) :: xs, hv, _, h => by
    simp only [List.foldl_cons]
    exact foldl_pairs_touch xs (fun p hp => hv p (List.mem_cons_of_mem _ hp))
      (h.setV (hv _ (List.mem_cons_self ..)))

theorem putRow_agree {en : Built.Ent} (hx : OfEnt T e en.exists) {ex : Nat}
    {xs : List (Nat × Nat)} (hxs : ∀ p ∈ xs, OfEnt T e p.1) {t t' : Built.State} {k k' : Nat}
    (ht : Agree T e t t' k k') (hsh : Sh T e t k) (hsh' : Sh T e t' k') :
    Agree T e (putRow t en k ex xs) (putRow t' en k' ex xs) k k' ∧
      Sh T e (putRow t en k ex xs) k ∧ Sh T e (putRow t' en k' ex xs) k' :=
  foldl_pairs_agree xs hxs (ht.setV hsh hsh' hx) (hsh.setV _ _ _) (hsh'.setV _ _ _)

theorem putRow_touch {en : Built.Ent} (hx : OfEnt T e en.exists) {ex : Nat}
    {xs : List (Nat × Nat)} (hxs : ∀ p ∈ xs, OfEnt T e p.1) {S t : Built.State} {k : Nat}
    (h : Touch T e S t k) : Touch T e S (putRow t en k ex xs) k :=
  foldl_pairs_touch xs hxs (h.setV hx)

/-- Two built states of one shape with the same value everywhere are equal. -/
theorem state_ext {a b : Built.State} (hl : a.length = b.length)
    (hi : ∀ v, (a.getD v []).length = (b.getD v []).length)
    (hv : ∀ v j, getV a v j = getV b v j) : a = b := by
  apply List.ext_getElem hl
  intro v hva hvb
  have hlen := hi v
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hva,
    List.getElem?_eq_getElem hvb, Option.getD_some] at hlen
  apply List.ext_getElem hlen
  intro j hja hjb
  have := hv v j
  simp only [getV, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hva,
    List.getElem?_eq_getElem hvb, Option.getD_some, List.getElem?_eq_getElem hja,
    List.getElem?_eq_getElem hjb] at this
  exact this

theorem Both.mem_right {α β : Type} {R : α → β → Prop} :
    ∀ {l : List α} {l' : List β}, Both R l l' → ∀ y ∈ l', ∃ x ∈ l, R x y
  | [], [], _, y, hy => by simp at hy
  | x :: xs, y' :: ys, ⟨hxy, hr⟩, y, hy => by
    rcases List.mem_cons.mp hy with rfl | hy
    · exact ⟨x, List.mem_cons_self .., hxy⟩
    · obtain ⟨x', hx', h⟩ := Both.mem_right hr y hy
      exact ⟨x', List.mem_cons_of_mem _ hx', h⟩
  | [], _ :: _, h, _, _ => by simp [Both] at h
  | _ :: _, [], h, _, _ => by simp [Both] at h

theorem Both.mem_left {α β : Type} {R : α → β → Prop} :
    ∀ {l : List α} {l' : List β}, Both R l l' → ∀ x ∈ l, ∃ y ∈ l', R x y
  | [], [], _, x, hx => by simp at hx
  | x' :: xs, y :: ys, ⟨hxy, hr⟩, x, hx => by
    rcases List.mem_cons.mp hx with rfl | hx
    · exact ⟨y, List.mem_cons_self .., hxy⟩
    · obtain ⟨y', hy', h⟩ := Both.mem_left hr x hx
      exact ⟨y', List.mem_cons_of_mem _ hy', h⟩
  | [], _ :: _, h, _, _ => by simp [Both] at h
  | _ :: _, [], h, _, _ => by simp [Both] at h

end RdraIsh.Deep

/-! ## The encoding -/

namespace RdraIsh.Deep

/-- The last value a list of writes gives var `v`. -/
def lastVal (xs : List (Nat × Nat)) (v : Nat) : Option Nat :=
  xs.foldl (fun acc (w, x) => if w = v then some x else acc) none

theorem getV_foldl_pairs : ∀ (xs : List (Nat × Nat)) (t : Built.State) {v k : Nat},
    v < t.length → k < (t.getD v []).length →
    getV (xs.foldl (fun t (w, x) => setV t w k x) t) v k =
      (xs.foldl (fun acc (w, x) => if w = v then some x else acc) (some (getV t v k))).getD 0
  | [], t, v, k, _, _ => by simp
  | (w, x) :: xs, t, v, k, hv, hk => by
    simp only [List.foldl_cons]
    rw [getV_foldl_pairs xs _ (by rw [length_setV]; exact hv) (by rw [inner_length_setV]; exact hk)]
    congr 2
    by_cases hw : w = v
    · subst hw; simp [getV_setV_same hv hk]
    · simp [hw, getV_setV_ne (Or.inl hw)]

end RdraIsh.Deep

namespace RdraIsh.Deep

/-- The built entity a var belongs to: its existence's or its column's entity. -/
def varEnt (x : Var) : Option Nat :=
  match x.kind with
  | .exists e => some e
  | .column e _ _ => some e
  | _ => none

/-- The model entity of built entity `bi`: the one of its name. -/
def ment (M : Model) (T : TS) (bi : Nat) : Option Nat :=
  (T.ent? bi).bind fun en => M.ents.findIdx? (·.name == en.name)

/-- The value var `v` (record `x`, of built entity `en`) holds when row `(ex, xs)` is put at
its slot: the last value `xs` gives it, else `ex` for the existence and the base otherwise. -/
def rowValue (en : Built.Ent) (x : Var) (v ex : Nat) (xs : List (Nat × Nat)) : Nat :=
  (xs.foldl (fun acc (w, y) => if w = v then some y else acc)
    (some (if v = en.exists then ex else x.base))).getD 0

/-- The encoding of a model state (docs/theory/local-check.md, "The encoding"): every var of a
built entity, at each of its slots, the value the encoding of the model row of that entity and
slot gives it (`encRow`); any other var at its base. -/
def enc (M : Model) (T : TS) (s : State) : Built.State :=
  T.vars.zipIdx.map fun (x, v) =>
    match varEnt x with
    | some bi =>
      match T.ent? bi with
      | some en => (List.range en.slots).map fun k =>
          match (ment M T bi).bind fun i => (M.ents[i]?).bind fun e => encRow T bi e (s.row i k) with
          | some (ex, xs) => rowValue en x v ex xs
          | none => x.base
      | none => [x.base]
    | none => [x.base]

theorem getV_enc {M : Model} {T : TS} {s : State} {v bi k : Nat} {x : Var} {en : Built.Ent}
    (hx : T.var? v = some x) (hb : varEnt x = some bi) (hen : T.ent? bi = some en)
    (hk : k < en.slots) :
    getV (enc M T s) v k =
      match (ment M T bi).bind fun i => (M.ents[i]?).bind fun e => encRow T bi e (s.row i k) with
      | some (ex, xs) => rowValue en x v ex xs
      | none => x.base := by
  have hv : v < T.vars.length := (List.getElem?_eq_some_iff.mp hx).1
  have hxv : T.vars[v] = x := (List.getElem?_eq_some_iff.mp hx).2
  simp only [getV, enc, List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_zipIdx,
    List.getElem?_eq_getElem hv, Option.map_some, Option.getD_some, hxv, hb, hen,
    List.getElem?_range hk]
  split <;> simp_all

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {T : TS}

/-- A var of built entity `bi` has that entity. -/
theorem varEnt_of_ofEnt {bi v : Nat} (h : OfEnt T bi v) :
    ∃ x, T.var? v = some x ∧ varEnt x = some bi := by
  obtain ⟨x, hx, hk⟩ := h
  refine ⟨x, hx, ?_⟩
  rcases hk with hk | ⟨n, b, hk⟩ <;> simp [varEnt, hk]

theorem baseState_length : (baseState T).length = T.vars.length := by simp [baseState]

theorem baseState_var {v bi : Nat} {x : Var} {en : Built.Ent} (hx : T.var? v = some x)
    (hb : varEnt x = some bi) (hen : T.ent? bi = some en) :
    (baseState T).getD v [] = List.replicate en.slots x.base := by
  have hv : v < T.vars.length := (List.getElem?_eq_some_iff.mp hx).1
  have hxv : T.vars[v] = x := (List.getElem?_eq_some_iff.mp hx).2
  simp only [baseState, List.getD_eq_getElem?_getD, List.getElem?_map,
    List.getElem?_eq_getElem hv, Option.map_some, Option.getD_some, hxv]
  unfold varEnt at hb
  split at hb <;> simp_all

/-- The base state holds every var of a built entity, with its slots. -/
theorem baseState_sh {bi : Nat} {en : Built.Ent} (hen : T.ent? bi = some en) {k : Nat}
    (hk : k < en.slots) : Sh T bi (baseState T) k := by
  intro v hv
  obtain ⟨x, hx, hb⟩ := varEnt_of_ofEnt hv
  refine ⟨baseState_length ▸ (List.getElem?_eq_some_iff.mp hx).1, ?_⟩
  rw [baseState_var hx hb hen]
  simpa using hk

theorem getV_baseState {v bi : Nat} {x : Var} {en : Built.Ent} (hx : T.var? v = some x)
    (hb : varEnt x = some bi) (hen : T.ent? bi = some en) {j : Nat} (hj : j < en.slots) :
    getV (baseState T) v j = x.base := by
  simp only [getV]
  rw [baseState_var hx hb hen]
  simp [hj]

/-- The value a var of built entity `bi` holds at slot 0 of `oneRow`. -/
theorem getV_oneRow {bi v : Nat} {x : Var} {en : Built.Ent} (hx : T.var? v = some x)
    (hb : varEnt x = some bi) (hen : T.ent? bi = some en) (hex : OfEnt T bi en.exists)
    (h0 : 0 < en.slots) {ex : Nat} {xs : List (Nat × Nat)} :
    getV (oneRow T bi en ex xs) v 0 = rowValue en x v ex xs := by
  have hsh := baseState_sh hen h0
  have hv : v < (baseState T).length := baseState_length ▸ (List.getElem?_eq_some_iff.mp hx).1
  have hk : 0 < ((baseState T).getD v []).length := by
    rw [baseState_var hx hb hen]; simpa using h0
  simp only [oneRow, putRow, rowValue]
  rw [getV_foldl_pairs xs _ (by rw [length_setV]; exact hv) (by rw [inner_length_setV]; exact hk)]
  congr 3
  by_cases he : v = en.exists
  · subst he
    simp [getV_setV_same (hsh _ hex).1 (hsh _ hex).2]
  · rw [getV_setV_ne (Or.inl (Ne.symm he)), getV_baseState hx hb hen h0]
    simp [he]

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {s : State}

theorem enc_length : (enc M T s).length = T.vars.length := by simp [enc]

theorem enc_var {v bi : Nat} {x : Var} {en : Built.Ent} (hx : T.var? v = some x)
    (hb : varEnt x = some bi) (hen : T.ent? bi = some en) :
    ((enc M T s).getD v []).length = en.slots := by
  have hv : v < T.vars.length := (List.getElem?_eq_some_iff.mp hx).1
  have hxv : T.vars[v] = x := (List.getElem?_eq_some_iff.mp hx).2
  simp [enc, List.getD_eq_getElem?_getD, List.getElem?_zipIdx, List.getElem?_eq_getElem hv,
    hxv, hb, hen]

theorem enc_sh {bi : Nat} {en : Built.Ent} (hen : T.ent? bi = some en) {k : Nat}
    (hk : k < en.slots) : Sh T bi (enc M T s) k := by
  intro v hv
  obtain ⟨x, hx, hb⟩ := varEnt_of_ofEnt hv
  exact ⟨enc_length ▸ (List.getElem?_eq_some_iff.mp hx).1, by rw [enc_var hx hb hen]; exact hk⟩

/-- Slot `k` of built entity `bi` in `enc s` holds the row `oneRow` holds at slot 0, when the
model row encodes to it. -/
theorem enc_agree_oneRow {bi : Nat} {en : Built.Ent} (hen : T.ent? bi = some en)
    (hex : OfEnt T bi en.exists) {k : Nat} (hk : k < en.slots) {ex : Nat}
    {xs : List (Nat × Nat)}
    (hrow : ((ment M T bi).bind fun i => (M.ents[i]?).bind fun e => encRow T bi e (s.row i k)) =
      some (ex, xs)) :
    Agree T bi (enc M T s) (oneRow T bi en ex xs) k 0 := by
  intro v hv
  obtain ⟨x, hx, hb⟩ := varEnt_of_ofEnt hv
  rw [getV_enc hx hb hen hk, hrow, getV_oneRow hx hb hen hex (by omega)]

end RdraIsh.Deep

namespace RdraIsh.Deep

theorem nodup'_inj {α : Type} [BEq α] [LawfulBEq α] :
    ∀ {l : List α}, l.Nodup' = true → ∀ {i j : Nat} (hi : i < l.length) (hj : j < l.length),
      l[i] = l[j] → i = j
  | [], _, _, _, hi, _, _ => by simp at hi
  | x :: xs, h, i, j, hi, hj, hij => by
    simp only [List.Nodup', Bool.and_eq_true, Bool.not_eq_true', List.contains_eq_mem,
      decide_eq_false_iff_not] at h
    match i, j with
    | 0, 0 => rfl
    | 0, j + 1 =>
      simp only [List.getElem_cons_zero, List.getElem_cons_succ] at hij
      exact absurd (hij ▸ List.getElem_mem (by simpa using hj)) h.1
    | i + 1, 0 =>
      simp only [List.getElem_cons_zero, List.getElem_cons_succ] at hij
      exact absurd (hij.symm ▸ List.getElem_mem (by simpa using hi)) h.1
    | i + 1, j + 1 =>
      simp only [List.getElem_cons_succ] at hij
      have := nodup'_inj h.2 (by simpa using hi) (by simpa using hj) hij
      omega

variable {M : Model} {T : TS}

theorem ment_name {bi i : Nat} (h : ment M T bi = some i) :
    ∃ en e, T.ent? bi = some en ∧ M.ents[i]? = some e ∧ e.name = en.name := by
  simp only [ment, Option.bind_eq_some_iff] at h
  obtain ⟨en, hen, h⟩ := h
  obtain ⟨hi, hp, -⟩ := List.findIdx?_eq_some_iff_getElem.mp h
  exact ⟨en, M.ents[i], hen, List.getElem?_eq_getElem hi, by simpa using hp⟩

/-- Two built entities with distinct names have distinct model entities. -/
theorem ment_inj (hn : (T.ents.map (·.name)).Nodup' = true) {bi bi' i : Nat}
    (h1 : ment M T bi = some i) (h2 : ment M T bi' = some i) : bi = bi' := by
  obtain ⟨en, e, hen, he, hname⟩ := ment_name h1
  obtain ⟨en', e', hen', he', hname'⟩ := ment_name h2
  rw [he] at he'
  cases he'
  have hb : bi < T.ents.length := (List.getElem?_eq_some_iff.mp hen).1
  have hb' : bi' < T.ents.length := (List.getElem?_eq_some_iff.mp hen').1
  apply nodup'_inj hn (by simpa using hb) (by simpa using hb')
  simp only [List.getElem_map]
  rw [(List.getElem?_eq_some_iff.mp hen).2, (List.getElem?_eq_some_iff.mp hen').2, ← hname,
    ← hname']

end RdraIsh.Deep

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

/-- The encoding at a var and slot reads only the model row of that var's entity and slot. -/
theorem getV_enc_congr {s s' : State} (v j : Nat)
    (h : ∀ x bi en i, T.var? v = some x → varEnt x = some bi → T.ent? bi = some en →
      j < en.slots → ment M T bi = some i → s.row i j = s'.row i j) :
    getV (enc M T s) v j = getV (enc M T s') v j := by
  cases hx : T.var? v with
  | none =>
    have hv : ¬ v < T.vars.length := fun hv => by
      simp [TS.var?, List.getElem?_eq_getElem hv] at hx
    simp [getV, enc, List.getD_eq_getElem?_getD, List.getElem?_zipIdx,
      List.getElem?_eq_none (Nat.le_of_not_lt hv)]
  | some x =>
    have hv : v < T.vars.length := (List.getElem?_eq_some_iff.mp hx).1
    have hxv : T.vars[v] = x := (List.getElem?_eq_some_iff.mp hx).2
    cases hb : varEnt x with
    | none =>
      simp [getV, enc, List.getD_eq_getElem?_getD, List.getElem?_zipIdx,
        List.getElem?_eq_getElem hv, hxv, hb]
    | some bi =>
      cases hen : T.ent? bi with
      | none =>
        simp [getV, enc, List.getD_eq_getElem?_getD, List.getElem?_zipIdx,
          List.getElem?_eq_getElem hv, hxv, hb, hen]
      | some en =>
        by_cases hj : j < en.slots
        · rw [getV_enc hx hb hen hj, getV_enc hx hb hen hj]
          cases hm : ment M T bi with
          | none => simp
          | some i => simp only [Option.bind_some, h x bi en i hx hb hen hj hm]
        · simp [getV, enc, List.getD_eq_getElem?_getD, List.getElem?_zipIdx,
            List.getElem?_eq_getElem hv, hxv, hb, hen, hj]

theorem enc_inner_length {s s' : State} (v : Nat) :
    ((enc M T s).getD v []).length = ((enc M T s').getD v []).length := by
  simp only [enc, List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_zipIdx]
  cases T.vars[v]? with
  | none => rfl
  | some x =>
    simp only [Option.map_some, Option.getD_some]
    split <;> (try split) <;> simp

/-- Lemma E2: putting a row at slot `k` of model entity `i` changes the encoding only in the
vars of `i`'s built entity at slot `k`, which then hold the row's encoding. -/
theorem enc_put (hn : (T.ents.map (·.name)).Nodup' = true) {s : State} {i k bi : Nat}
    (hm : ment M T bi = some i) (r : Row) :
    Touch T bi (enc M T s) (enc M T (s.put i k r)) k := by
  refine ⟨by simp [enc_length], fun v => enc_inner_length v, fun v j hvj => ?_⟩
  apply getV_enc_congr v j
  intro x bi' en' i' hx hb hen hj hm'
  apply State.row_put_other
  by_cases hii : i' = i
  · by_cases hjk : j = k
    · subst hii hjk
      have := ment_inj hn hm' hm
      subst this
      exfalso
      apply hvj
      refine ⟨⟨x, hx, ?_⟩, rfl⟩
      unfold varEnt at hb
      split at hb <;> simp_all
    · exact Or.inr hjk
  · exact Or.inl hii

end RdraIsh.Deep

/-! ## Rows encoded and rows read back -/

namespace RdraIsh.Deep

variable {T : TS}

theorem mem_filterMapM {α β : Type} {f : α → Option (Option β)} :
    ∀ {l : List α} {ys : List β}, l.filterMapM f = some ys →
      ∀ y ∈ ys, ∃ a ∈ l, f a = some (some y)
  | [], ys, h, y, hy => by simp [List.filterMapM, List.filterMapM.loop] at h; subst h; simp at hy
  | a :: l, ys, h, y, hy => by
    rw [List.filterMapM_cons] at h
    cases hfa : f a with
    | none => simp [hfa] at h
    | some o =>
      cases o with
      | none =>
        simp only [hfa, Option.bind_eq_bind, Option.bind_some] at h
        obtain ⟨a', ha', h'⟩ := mem_filterMapM h y hy
        exact ⟨a', List.mem_cons_of_mem _ ha', h'⟩
      | some b =>
        simp only [hfa, Option.bind_eq_bind, Option.bind_some, Option.bind_eq_some_iff,
          Option.pure_def, Option.some.injEq] at h
        obtain ⟨rest, hrest, rfl⟩ := h
        rcases List.mem_cons.mp hy with rfl | hy
        · exact ⟨a, List.mem_cons_self .., hfa⟩
        · obtain ⟨a', ha', h'⟩ := mem_filterMapM hrest y hy
          exact ⟨a', List.mem_cons_of_mem _ ha', h'⟩

/-- The var `colVar` finds is a column var of the entity, of that name. -/
theorem colVar_spec {bi : Nat} {n : String} {v : Nat} (h : colVar T bi n = some v) :
    ∃ x b, T.var? v = some x ∧ x.kind = .column bi n b := by
  simp only [colVar] at h
  obtain ⟨⟨x, i⟩, hm, hf⟩ := List.exists_of_findSome?_eq_some h
  have hx : T.vars[i]? = some x := List.mem_zipIdx_iff_getElem?.mp hm
  cases hk : x.kind with
  | column e' n' b =>
    simp only [hk, Bool.and_eq_true, beq_iff_eq] at hf
    split at hf
    · rename_i hc
      cases hf
      obtain ⟨rfl, rfl⟩ := hc
      exact ⟨x, b, hx, hk⟩
    · cases hf
  | _ => simp [hk] at hf

/-- An encoded row holds the row's existence and values of column vars of the entity. -/
theorem encRow_spec {bi : Nat} {e : Ent} {x : Row} {ex : Nat} {xs : List (Nat × Nat)}
    (h : encRow T bi e x = some (ex, xs)) :
    ex = encEx x.ex ∧ ∀ p ∈ xs, ∃ c ∈ e.cols, colVar T bi c.name = some p.1 := by
  simp only [encRow, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def,
    Option.some.injEq, Prod.mk.injEq] at h
  obtain ⟨vals, hvals, rfl, rfl⟩ := h
  refine ⟨rfl, fun p hp => ?_⟩
  obtain ⟨⟨c, v⟩, hcv, hf⟩ := mem_filterMapM hvals p hp
  have hc : c ∈ e.cols := (List.of_mem_zip hcv).1
  refine ⟨c, hc, ?_⟩
  simp only at hf
  cases hcol : colVar T bi c.name with
  | none => simp [hcol] at hf
  | some var =>
    simp only [hcol, Option.bind_eq_some_iff, Option.some.injEq] at hf
    obtain ⟨_, _, _, _, hp'⟩ := hf
    rw [← hp']

end RdraIsh.Deep

namespace RdraIsh.Deep

theorem foldl_last_map (v : Nat) (f : Nat → Nat) :
    ∀ (vars : List Nat) (acc : Option Nat),
      (vars.map fun w => (w, f w)).foldl (fun acc (w, y) => if w = v then some y else acc) acc =
        if v ∈ vars then some (f v) else acc
  | [], acc => by simp
  | w :: ws, acc => by
    simp only [List.map_cons, List.foldl_cons, List.mem_cons]
    rw [foldl_last_map v f ws]
    by_cases hw : w = v
    · subst hw; by_cases h : w ∈ ws <;> simp [h]
    · by_cases h : v ∈ ws <;> simp [hw, h, Ne.symm hw]

theorem rowValue_map (en : Built.Ent) (x : Var) (v ex : Nat) (vars : List Nat)
    (f : Nat → Nat) :
    rowValue en x v ex (vars.map fun w => (w, f w)) =
      if v ∈ vars then f v else (if v = en.exists then ex else x.base) := by
  simp only [rowValue, foldl_last_map]
  split <;> simp

end RdraIsh.Deep

/-! ## One action at one slot -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

theorem sameSet_mem {α : Type} [BEq α] [LawfulBEq α] {xs ys : List α}
    (h : sameSet xs ys = true) : ∀ z, z ∈ xs ↔ z ∈ ys := by
  simp only [sameSet, Bool.and_eq_true, List.all_eq_true, List.contains_eq_mem,
    decide_eq_true_eq] at h
  exact fun z => ⟨h.1 z, h.2 z⟩

/-- The step of a row-local built action at slot `k` of `enc s` is, row for row, the model's
`Act.post` at slot `k` of `s`, put back: the core of the theorem. -/
theorem slot_step {bi : Nat} {vars : List Nat} (hEV : EntVars T bi) (hn : (T.ents.map (·.name)).Nodup' = true)
    {en : Built.Ent} (hen : T.ent? bi = some en)
    (hcols : ∀ v, OfEnt T bi v → v ≠ en.exists → v ∈ vars)
    {i : Nat} {e : Ent} (hm : ment M T bi = some i) (he : M.ents[i]? = some e)
    {b : Built.Action} {r : Role} (hb : RowLocal T bi b r)
    {s : State} {k : Nat} (hk : k < en.slots) (hi : i < s.length) (hik : k < (s.rows i).length)
    {ex : Nat} {xs : List (Nat × Nat)} (hrow : encRow T bi e (s.row i k) = some (ex, xs))
    {P : List Row} (hposts : ∀ r ∈ P, ∃ y, encRow T bi e r = some y)
    (hsame : sameSet ((P.map (encRow T bi e)).filterMap id)
      (builtPosts T bi en vars b (oneRow T bi en ex xs)) = true) (t : Built.State) :
    t ∈ (T.effects b [k] (enc M T s)).filter
        (fun t => b.guards.all fun g => T.eval (enc M T s) t [k] [] g) ↔
      ∃ r ∈ P, t = enc M T (s.put i k r) := by
  have hbind : ∀ (s' : State),
      ((ment M T bi).bind fun i => (M.ents[i]?).bind fun e => encRow T bi e (s'.row i k)) =
        encRow T bi e (s'.row i k) := by
    intro s'; simp [hm, he]
  have hex : OfEnt T bi en.exists := (hEV en hen).1
  have hA := enc_agree_oneRow (M := M) (s := s) hen hex hk ((hbind s).trans hrow)
  have hShS : Sh T bi (enc M T s) k := enc_sh hen hk
  have hShO : Sh T bi (oneRow T bi en ex xs) 0 := by
    have hb0 := baseState_sh (T := T) hen (by omega : 0 < en.slots)
    have hxs : ∀ p ∈ xs, OfEnt T bi p.1 := by
      intro p hp
      obtain ⟨c, -, hc⟩ := (encRow_spec hrow).2 p hp
      obtain ⟨x, b', hx, hk'⟩ := colVar_spec hc
      exact ofEnt_of_column hx hk'
    exact (putRow_agree hex hxs (fun _ _ => rfl) hb0 hb0 (ex := ex)).2.1
  have hBoth := posts_agree hEV hb hA hShS hShO
  -- A post at slot 0 of `oneRow` whose row reads back as the encoding of `r` is `enc` of
  -- `s` with `r` put at `(i, k)`, through its partner at slot `k`.
  have heq : ∀ t t' r, t ∈ T.effects b [k] (enc M T s) → Agree T bi t t' k 0 →
      encRow T bi e r = some (getV t' en.exists 0, vars.map fun v => (v, getV t' v 0)) →
      t = enc M T (s.put i k r) := by
    intro t t' r ht hAg hr
    have hT := effects_touch hEV hb.params hb.effects hShS t ht
    have hput := enc_put (s := s) (k := k) hn hm r
    apply state_ext
    · rw [hT.1, enc_length, enc_length]
    · intro v; rw [hT.2.1, enc_inner_length]
    · intro v j
      by_cases hvj : OfEnt T bi v ∧ j = k
      · obtain ⟨hv, rfl⟩ := hvj
        obtain ⟨x, hx, hvb⟩ := varEnt_of_ofEnt hv
        rw [hAg v hv, getV_enc hx hvb hen hk, hbind, State.row_put_same s i j r hi hik, hr]
        simp only [rowValue_map]
        by_cases hvin : v ∈ vars
        · simp [hvin]
        · have : v = en.exists := Classical.byContradiction fun hne => hvin (hcols v hv hne)
          simp [hvin, this]
      · rw [hT.2.2 v j hvj, hput.2.2 v j hvj]
  constructor
  · intro ht
    have ht' := (List.mem_filter.mp ht).1
    obtain ⟨t', ht'm, hAg, -, -⟩ := Both.mem_left hBoth t ht
    have hproj : (getV t' en.exists 0, vars.map fun v => (v, getV t' v 0)) ∈
        builtPosts T bi en vars b (oneRow T bi en ex xs) := by
      simp only [builtPosts, List.mem_map]
      exact ⟨t', ht'm, rfl⟩
    rw [← sameSet_mem hsame] at hproj
    simp only [List.mem_filterMap, List.mem_map, id] at hproj
    obtain ⟨_, ⟨r, hr, rfl⟩, hy⟩ := hproj
    exact ⟨r, hr, heq t t' r ht' hAg hy⟩
  · rintro ⟨r, hr, rfl⟩
    obtain ⟨y, hy⟩ := hposts r hr
    have hmem : y ∈ (P.map (encRow T bi e)).filterMap id := by
      simp only [List.mem_filterMap, List.mem_map, id]
      exact ⟨some y, ⟨r, hr, hy⟩, rfl⟩
    rw [sameSet_mem hsame] at hmem
    simp only [builtPosts, List.mem_map] at hmem
    obtain ⟨t', ht'm, rfl⟩ := hmem
    obtain ⟨t, htm, hAg, -, -⟩ := Both.mem_right hBoth t' ht'm
    rw [← heq t t' r (List.mem_filter.mp htm).1 hAg hy]
    exact htm

end RdraIsh.Deep

/-! ## The vars of an entity, from the check -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

/-- Two elements a duplicate-free `filterMap` maps to one value are one element. -/
theorem filterMap_inj {α β : Type} [BEq β] [LawfulBEq β] {f : α → Option β} :
    ∀ {l : List α}, (l.filterMap f).Nodup' = true → ∀ {i j : Nat} {a b : α} {c : β},
      l[i]? = some a → l[j]? = some b → f a = some c → f b = some c → i = j
  | [], _, _, _, _, _, _, hi, _, _, _ => by simp at hi
  | x :: xs, h, i, j, a, b, c, hi, hj, ha, hb => by
    have hmem : ∀ {j : Nat} {b : α}, xs[j]? = some b → f b = some c → c ∈ xs.filterMap f :=
      fun hj hb => List.mem_filterMap.mpr ⟨_, List.mem_of_getElem? hj, hb⟩
    match i, j with
    | 0, 0 => rfl
    | 0, j + 1 =>
      simp only [List.getElem?_cons_zero, Option.some.injEq, List.getElem?_cons_succ] at hi hj
      subst hi
      simp only [List.filterMap_cons, ha, List.Nodup', Bool.and_eq_true, Bool.not_eq_true',
        List.contains_eq_mem, decide_eq_false_iff_not] at h
      exact absurd (hmem hj hb) h.1
    | i + 1, 0 =>
      simp only [List.getElem?_cons_zero, Option.some.injEq, List.getElem?_cons_succ] at hi hj
      subst hj
      simp only [List.filterMap_cons, hb, List.Nodup', Bool.and_eq_true, Bool.not_eq_true',
        List.contains_eq_mem, decide_eq_false_iff_not] at h
      exact absurd (hmem hi ha) h.1
    | i + 1, j + 1 =>
      simp only [List.getElem?_cons_succ] at hi hj
      have h' : (xs.filterMap f).Nodup' = true := by
        cases hx : f x with
        | none => simpa [List.filterMap_cons, hx] using h
        | some y =>
          simp only [List.filterMap_cons, hx, List.Nodup', Bool.and_eq_true] at h
          exact h.2
      rw [filterMap_inj h' hi hj ha hb]

/-- A var of entity `bi` other than its existence is the var of a column of its model entity:
one of the `vars` the check projects on. -/
theorem mem_vars_of_ok (hvo : varsOk M T = true) (hno : namesOk T = true)
    (hEO : entsOk T = true) (hMn : (M.ents.map (·.name)).Nodup' = true)
    {bi i : Nat} {en : Built.Ent} {e : Ent} (hen : T.ent? bi = some en)
    (hm : ment M T bi = some i) (he : M.ents[i]? = some e) :
    ∀ v, OfEnt T bi v → v ≠ en.exists →
      v ∈ e.cols.filterMap fun c => colVar T bi c.name := by
  intro v ⟨x, hx, hk⟩ hne
  simp only [namesOk, Bool.and_eq_true] at hno
  obtain ⟨⟨⟨_, hcols⟩, hexs⟩, _⟩ := hno
  rcases hk with hk | ⟨n, b, hk⟩
  · -- The existence var of `bi` is `en.exists` (entsOk), and there is one (namesOk).
    exfalso
    simp only [entsOk, List.all_eq_true, Bool.and_eq_true] at hEO
    obtain ⟨hex, -⟩ := hEO (en, bi) (List.mem_zipIdx_iff_getElem?.mpr hen)
    simp only [Option.any_eq_true, beq_iff_eq] at hex
    obtain ⟨y, hy, hyk⟩ := hex
    apply hne
    refine filterMap_inj hexs hx hy (c := bi) ?_ ?_ <;> simp [hk, hyk]
  · -- The model entity of `bi` has a column `n` (varsOk), and `v` is its only var (namesOk).
    simp only [varsOk, List.all_eq_true] at hvo
    have hv := hvo x (List.mem_of_getElem? hx)
    simp only [hk, hen, Option.bind_some, Option.map_eq_map] at hv
    cases hf : M.ents.find? (·.name == en.name) with
    | none => simp [hf] at hv
    | some e' =>
      simp only [hf, Option.map_some, Option.getD_some, List.any_eq_true, beq_iff_eq] at hv
      obtain ⟨c, hc, hcn⟩ := hv
      have he' : e' = e := by
        obtain ⟨_, _, he0, hname⟩ := ment_name hm
        have hm' := List.mem_of_find?_eq_some hf
        have hn' := List.find?_some hf
        simp only [beq_iff_eq] at hn'
        obtain ⟨j, hj, hje⟩ := List.getElem_of_mem hm'
        have hi : i < M.ents.length := (List.getElem?_eq_some_iff.mp he).1
        have : j = i := by
          apply nodup'_inj hMn (by simpa using hj) (by simpa using hi)
          simp only [List.getElem_map, hje, (List.getElem?_eq_some_iff.mp he).2]
          rw [hn']
          obtain ⟨en', e'', hen', he'', hname'⟩ := ment_name hm
          rw [hen] at hen'; cases hen'
          rw [he] at he''; cases he''
          exact hname'.symm
        subst this
        rw [List.getElem?_eq_getElem hj, hje] at he
        exact Option.some.inj he
      subst he'
      refine List.mem_filterMap.mpr ⟨c, hc, ?_⟩
      rw [hcn]
      -- `colVar` finds some column var `(bi, n)`; it is `v`.
      cases hcv : colVar T bi n with
      | none =>
        simp only [colVar, List.findSome?_eq_none_iff] at hcv
        have := hcv (x, v) (List.mem_zipIdx_iff_getElem?.mpr hx)
        simp [hk] at this
      | some w =>
        obtain ⟨y, b', hy, hyk⟩ := colVar_spec hcv
        congr 1
        refine filterMap_inj hcols hy hx (c := (bi, n)) ?_ ?_ <;> simp [hk, hyk]

end RdraIsh.Deep

/-! ## The bindings (Lemma S2) -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

theorem foldl_skip (v : Nat) :
    ∀ (xs : List (Nat × Nat)) (acc : Option Nat), (∀ p ∈ xs, p.1 ≠ v) →
      xs.foldl (fun acc (w, y) => if w = v then some y else acc) acc = acc
  | [], _, _ => rfl
  | p :: ps, acc, h => by
    simp only [List.foldl_cons]
    rw [if_neg (h p (by simp))]
    exact foldl_skip v ps acc fun q hq => h q (by simp [hq])

/-- The existence var of an entity holds, at each slot, the encoded existence of its row. -/
theorem getV_enc_exists {s : State} {bi i k : Nat} {en : Built.Ent} {e : Ent} {x : Var}
    (hen : T.ent? bi = some en) (hm : ment M T bi = some i) (he : M.ents[i]? = some e)
    (hxe : T.var? en.exists = some x) (hxk : x.kind = .exists bi) (hk : k < en.slots)
    (hs : (encRow T bi e (s.row i k)).isSome) :
    getV (enc M T s) en.exists k = encEx (s.row i k).ex := by
  obtain ⟨⟨ex, xs⟩, hy⟩ := Option.isSome_iff_exists.mp hs
  rw [getV_enc hxe (by simp [varEnt, hxk]) hen hk]
  simp only [hm, he, Option.bind_some, hy]
  obtain ⟨rfl, hxs⟩ := encRow_spec hy
  simp only [rowValue, if_pos rfl]
  rw [foldl_skip]
  · rfl
  · intro p hp hpe
    obtain ⟨c, -, hc⟩ := hxs p hp
    obtain ⟨y, b, hyv, hyk⟩ := colVar_spec hc
    rw [hpe, hxe] at hyv
    cases hyv
    rw [hxk] at hyk
    cases hyk

theorem encEx_zero (x : Ex) : (encEx x == 0) = (x == .absent) := by cases x <;> rfl
theorem encEx_one (x : Ex) : (encEx x == 1) = (x == .present) := by cases x <;> rfl

theorem filter_range_take_one {α : Type} (q : α → Bool) (d : α) :
    ∀ (l : List α), ((List.range l.length).filter fun k => q (l.getD k d)).take 1 =
      (l.findIdx? q).toList
  | [] => by simp
  | a :: l => by
    have ih := filter_range_take_one q d l
    rw [List.length_cons, List.range_succ_eq_map, List.filter_cons, List.findIdx?_cons]
    simp only [List.getD_cons_zero]
    cases hq : q a with
    | true => simp
    | false =>
      simp only [Bool.false_eq_true, ↓reduceIte, List.filter_map]
      have : (List.filter ((fun k => q ((a :: l).getD k d)) ∘ Nat.succ) (List.range l.length)) =
          List.filter (fun k => q (l.getD k d)) (List.range l.length) := by
        congr 1
      rw [this, ← List.map_take, ih]
      cases l.findIdx? q <;> rfl

/-- Lemma S2: a row-local built action binds the slots its model action binds. -/
theorem bindings_enc {s : State} {a : Act} {b : Built.Action} {bi i : Nat} {en : Built.Ent}
    {e : Ent} {x : Var}
    (hen : T.ent? bi = some en) (hm : ment M T bi = some i) (he : M.ents[i]? = some e)
    (hai : a.ent = i)
    (hb : b.params = [⟨bi, if a.kind = .create then .new else .existing⟩])
    (hxe : T.var? en.exists = some x) (hxk : x.kind = .exists bi)
    (hlen : (s.rows i).length = en.slots)
    (henc : ∀ k < en.slots, (encRow T bi e (s.row i k)).isSome) :
    T.bindings (enc M T s) b.params = (a.slots s).map ([·]) := by
  have hget : ∀ k ∈ List.range en.slots,
      getV (enc M T s) en.exists k = encEx ((s.rows i).getD k default).ex := by
    intro k hk
    have hk := List.mem_range.mp hk
    rw [getV_enc_exists hen hm he hxe hxk hk (henc k hk)]
    simp only [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem (hlen ▸ hk),
      Option.getD_some]
  have hcand : T.candidates (enc M T s) ⟨bi, if a.kind = .create then .new else .existing⟩ =
      a.slots s := by
    simp only [TS.candidates, hen, Act.slots, hai]
    cases hkind : a.kind with
    | create =>
      simp only [↓reduceIte]
      rw [List.filter_congr (q := fun k => ((s.rows i).getD k default).ex == .absent)
        (fun k hk => by rw [hget k hk, encEx_zero]), ← hlen]
      have h1 := filter_range_take_one (fun r : Row => r.ex == .absent) default (s.rows i)
      rw [h1]
      cases (s.rows i).findIdx? (·.ex == .absent) <;> rfl
    | update | delete =>
      simp only [reduceCtorEq, ↓reduceIte]
      rw [← hlen]
      exact List.filter_congr fun k hk => by rw [hget k (hlen ▸ hk), encEx_one]
  rw [hb]
  simp only [TS.bindings, List.foldr_cons, List.foldr_nil, List.map_cons, List.map_nil, hcand]
  induction a.slots s with
  | nil => rfl
  | cons k ks ih => simp [ih]

end RdraIsh.Deep

/-! ## The invariant -/

namespace RdraIsh.Deep

/-- `Inv` (docs/theory/local-check.md, "The invariant"): every entity a built entity names has
the built entity's slots, and each of its rows has no owners and no run marks, has an encoding,
holds values of the check's range when present and base values when absent. -/
def Inv (M : Model) (T : TS) (m : Nat) (s : State) : Prop :=
  ∀ bi en i e, T.ent? bi = some en → ment M T bi = some i → M.ents[i]? = some e →
    i < s.length ∧ (s.rows i).length = en.slots ∧
    ∀ r ∈ s.rows i, r.owners = [] ∧ r.runs = [] ∧ (encRow T bi e r).isSome ∧
      (r.ex = .present → r.vals ∈ rowVals T m bi e) ∧ (r.ex ≠ .present → r.vals = e.baseVals)

end RdraIsh.Deep

/-! ## From the check's Booleans -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

theorem rowLocal_of_local {bi : Nat} {kind : Kind} {b : Built.Action}
    (h : Built.Action.local T bi kind b = true) :
    RowLocal T bi b (if kind = .create then .new else .existing) := by
  simp only [Built.Action.local, Bool.and_eq_true, List.all_eq_true] at h
  obtain ⟨⟨hp, hg⟩, he⟩ := h
  refine ⟨?_, hg, he⟩
  split at hp
  · rename_i p hps
    simp only [Bool.and_eq_true, beq_iff_eq] at hp
    rw [hps]
    obtain ⟨pe, pr⟩ := p
    simp_all
  · cases hp

theorem entsOk_spec (h : entsOk T = true) {bi : Nat} {en : Built.Ent}
    (hen : T.ent? bi = some en) :
    (∃ x, T.var? en.exists = some x ∧ x.kind = .exists bi) ∧
      ∀ v ∈ en.columns, OfEnt T bi v := by
  simp only [entsOk, List.all_eq_true, Bool.and_eq_true] at h
  obtain ⟨hex, hcol⟩ := h (en, bi) (List.mem_zipIdx_iff_getElem?.mpr hen)
  simp only [Option.any_eq_true, beq_iff_eq] at hex
  refine ⟨hex, fun v hv => ?_⟩
  have := hcol v hv
  simp only [Option.any_eq_true] at this
  obtain ⟨x, hx, hk⟩ := this
  split at hk
  · rename_i e n b' hxk
    simp only [beq_iff_eq] at hk
    subst hk
    exact ofEnt_of_column hx hxk
  · cases hk

theorem entVars_of_entsOk (h : entsOk T = true) (bi : Nat) : EntVars T bi := fun _ hen =>
  let ⟨⟨x, hx, hk⟩, hc⟩ := entsOk_spec h hen
  ⟨⟨x, hx, Or.inl hk⟩, hc⟩

theorem ment_of_bent (hMn : (M.ents.map (·.name)).Nodup' = true) {i bi : Nat}
    (h : bent M T i = some bi) : ment M T bi = some i := by
  simp only [bent, Option.bind_eq_some_iff] at h
  obtain ⟨e, he, hf⟩ := h
  obtain ⟨hbi, hp, -⟩ := List.findIdx?_eq_some_iff_getElem.mp hf
  have hi : i < M.ents.length := (List.getElem?_eq_some_iff.mp he).1
  have hei : M.ents[i] = e := (List.getElem?_eq_some_iff.mp he).2
  simp only [beq_iff_eq] at hp
  simp only [ment, Built.TS.ent?, List.getElem?_eq_getElem hbi, Option.bind_some]
  rw [List.findIdx?_eq_some_iff_getElem]
  refine ⟨hi, by simp [hei, hp], fun j hj => ?_⟩
  simp only [beq_iff_eq, hp, ← hei]
  intro hjn
  have := nodup'_inj hMn (i := j) (j := i) (by simp; omega) (by simpa using hi)
    (by simpa using hjn)
  omega

/-- The element of a duplicate-free-named list with a given name is the one `find?` finds. -/
theorem find?_name {α : Type} {name : α → String} {l : List α}
    (hn : (l.map name).Nodup' = true) {b : α} (hb : b ∈ l) :
    l.find? (name · == name b) = some b := by
  cases hf : l.find? (name · == name b) with
  | none =>
    rw [List.find?_eq_none] at hf
    exact absurd (by simp) (hf b hb)
  | some b' =>
    have hb'm := List.mem_of_find?_eq_some hf
    have hb'n : name b' = name b := by simpa using List.find?_some hf
    obtain ⟨i, hi, rfl⟩ := List.getElem_of_mem hb'm
    obtain ⟨j, hj, rfl⟩ := List.getElem_of_mem hb
    have : i = j := nodup'_inj hn (by simpa using hi) (by simpa using hj) (by simpa using hb'n)
    subst this
    rfl

theorem row_mem {s : State} {i k : Nat} (h : k < (s.rows i).length) : s.row i k ∈ s.rows i := by
  simp only [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h, Option.getD_some]
  exact List.getElem_mem h

/-- What `check` says, unpacked. -/
structure Checked (M : Model) (T : TS) (β : Bounds) : Prop where
  core : Core0 M
  names : namesOk T = true
  tnames : (T.ents.map (·.name)).Nodup' = true
  anames : (T.acts.map (·.name)).Nodup' = true
  mnames : (M.ents.map (·.name)).Nodup' = true
  ents : entsOk T = true
  vars : varsOk M T = true
  named : ∀ b ∈ T.acts, ∃ a ∈ M.acts, a.name = b.name
  cnames : ∀ e ∈ M.ents, (e.cols.map (·.name)).Nodup' = true
  acts : ∀ a ∈ M.acts, ∃ b, T.acts.find? (·.name == a.name) = some b ∧
    actOk M T β.intMax a b = true
  init : initOk M T β = true

theorem Checked.of {β : Bounds} (h : check M T β = true) : Checked M T β := by
  simp only [check, Bool.and_eq_true, Bool.not_eq_true', List.all_eq_true, List.any_eq_true,
    beq_iff_eq] at h
  obtain ⟨⟨⟨⟨⟨⟨⟨⟨⟨⟨hc, -⟩, hn⟩, hmn⟩, he⟩, hi⟩, hv⟩, -⟩, hnamed⟩, hcn⟩, hacts⟩ := h
  have hn' := hn
  simp only [namesOk, Bool.and_eq_true] at hn'
  refine ⟨Core0.of hc, hn, hn'.1.1.1, hn'.2, hmn, he, hv, hnamed, hcn, fun a ha => ?_, hi⟩
  have := hacts a ha
  split at this
  · exact ⟨_, by assumption, this⟩
  · cases this

end RdraIsh.Deep

/-! ## One action, every slot -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

/-- What `actOk` gives at a row of the check's range. -/
theorem actOk_row {m : Nat} {a : Act} {b : Built.Action} (hab : actOk M T m a b = true)
    {e : Ent} {bi : Nat} {en : Built.Ent}
    (he : M.ents[a.ent]? = some e) (hbi : bent M T a.ent = some bi) (hen : T.ent? bi = some en)
    {x : Row} (hxo : x.owners = []) (hxr : x.runs = [])
    (hxv : x.vals ∈ (if a.kind = .create then [e.baseVals] else rowVals T m bi e))
    (hxe : x.ex = if a.kind = .create then .absent else .present) :
    Built.Action.local T bi a.kind b = true ∧ ∃ ex xs, encRow T bi e x = some (ex, xs) ∧
      (∀ r ∈ a.post m e rowHolds (fun _ _ _ => none) [] x,
        r.owners = [] ∧ r.runs = [] ∧ (encRow T bi e r).isSome ∧
        (r.ex = .present → r.vals ∈ rowVals T m bi e) ∧ (r.ex ≠ .present → r.vals = e.baseVals)) ∧
      sameSet (((a.post m e rowHolds (fun _ _ _ => none) [] x).map (encRow T bi e)).filterMap id)
        (builtPosts T bi en (e.cols.filterMap fun c => colVar T bi c.name) b
          (oneRow T bi en ex xs)) = true := by
  have hx : x = { ex := if a.kind = .create then .absent else .present, vals := x.vals } := by
    obtain ⟨ex, vals, owners, runs⟩ := x
    simp_all
  unfold actOk at hab
  simp only [he, hbi, hen, Bool.and_eq_true, List.all_eq_true] at hab
  obtain ⟨hloc, hrows⟩ := hab
  refine ⟨hloc, ?_⟩
  have h := hrows x.vals hxv
  rw [← hx] at h
  split at h
  · cases h
  · rename_i ex xs hy
    simp only [Bool.and_eq_true, List.all_eq_true] at h
    obtain ⟨⟨hc9, hsome⟩, hsame⟩ := h
    refine ⟨ex, xs, hy, fun r hr => ?_, hsame⟩
    have h9 := hc9 r hr
    simp only [Bool.and_eq_true, List.isEmpty_iff, bne_iff_ne, ne_eq, Bool.or_eq_true,
      Bool.not_eq_true', decide_eq_false_iff_not, List.contains_eq_mem, decide_eq_true_eq,
      beq_iff_eq] at h9
    obtain ⟨⟨⟨ho, hru⟩, hp⟩, hab⟩ := h9
    refine ⟨ho, hru, hsome _ (List.mem_map_of_mem hr), fun hpr => ?_, fun har => ?_⟩
    · rcases hp with hp | hp
      · exact absurd hpr hp
      · exact hp
    · rcases hab with hab | hab
      · exact absurd hab har
      · exact hab

/-- The successors of a model action's built action from `enc s`, over all its bindings, are
the encodings of the model's successors of that action. -/
theorem act_step {β : Bounds} (hc : Checked M T β) {s : State} (hI : Inv M T β.intMax s)
    {a : Act} {b : Built.Action} (hab : actOk M T β.intMax a b = true) (t : Built.State) :
    t ∈ (T.bindings (enc M T s) b.params).flatMap (fun bd =>
        (T.effects b bd (enc M T s)).filter fun t =>
          b.guards.all fun g => T.eval (enc M T s) t bd [] g) ↔
      ∃ e, M.ents[a.ent]? = some e ∧ ∃ k ∈ a.slots s,
        ∃ r ∈ a.post β.intMax e rowHolds (fun _ _ _ => none) [] (s.row a.ent k),
          t = enc M T (s.put a.ent k r) := by
  have hab' := hab
  unfold actOk at hab'
  cases he : M.ents[a.ent]? with
  | none => simp [he] at hab'
  | some e =>
  cases hbi : bent M T a.ent with
  | none => simp [he, hbi] at hab'
  | some bi =>
  cases hen : T.ent? bi with
  | none => simp [he, hbi, hen] at hab'
  | some en =>
  simp only [he, hbi, hen, Bool.and_eq_true] at hab'
  have hm := ment_of_bent hc.mnames hbi
  obtain ⟨hlt, hlen, hrowsI⟩ := hI bi en a.ent e hen hm he
  have hb := rowLocal_of_local hab'.1
  obtain ⟨⟨xe, hxe, hxk⟩, -⟩ := entsOk_spec hc.ents hen
  have hS2 := bindings_enc hen hm he rfl hb.params hxe hxk hlen
    (fun k hk => (hrowsI _ (row_mem (hlen ▸ hk))).2.2.1)
  rw [hS2]
  simp only [List.flatMap_map, List.mem_flatMap, Option.some.injEq, exists_eq_left']
  apply exists_congr; intro k
  apply and_congr_right; intro hk
  obtain ⟨hkl, hkex⟩ := Act.ex_of_mem_slots hk
  obtain ⟨hxo, hxr, -, hxp, hxa⟩ := hrowsI _ (row_mem hkl)
  have hxv : (s.row a.ent k).vals ∈
      (if a.kind = .create then [e.baseVals] else rowVals T β.intMax bi e) := by
    split
    · rename_i hcr; rw [if_pos hcr] at hkex; simp [hxa (by rw [hkex]; decide)]
    · rename_i hcr; rw [if_neg hcr] at hkex; exact hxp hkex
  obtain ⟨-, ex, xs, hy, hposts, hsame⟩ := actOk_row hab he hbi hen hxo hxr hxv hkex
  exact slot_step (entVars_of_entsOk hc.ents bi) hc.tnames hen
    (mem_vars_of_ok hc.vars hc.names hc.ents hc.mnames hen hm he) hm he hb (hlen ▸ hkl) hlt hkl
    hy (fun r hr => Option.isSome_iff_exists.mp (hposts r hr).2.2.1) hsame t

end RdraIsh.Deep

/-! ## The theorem: successors and the invariant -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

theorem mem_succ_iff (S : Built.State) (j : Nat) (t : Built.State) :
    (j, t) ∈ T.succ S ↔ ∃ b, T.acts[j]? = some b ∧
      t ∈ (T.bindings S b.params).flatMap (fun bd =>
        (T.effects b bd S).filter fun t => b.guards.all fun g => T.eval S t bd [] g) := by
  simp only [TS.succ, List.mem_flatMap, List.mem_map, List.mem_filter, Prod.mk.injEq,
    Prod.exists, List.mem_zipIdx_iff_getElem?]
  constructor
  · rintro ⟨b, i, hb, bd, hbd, t', ⟨ht', hg⟩, rfl, rfl⟩
    exact ⟨b, hb, bd, hbd, ht', hg⟩
  · rintro ⟨b, hb, bd, hbd, ht', hg⟩
    exact ⟨b, j, hb, bd, hbd, t, ⟨ht', hg⟩, rfl, rfl⟩

/-- Part 2 of the theorem: from the encoding of a state satisfying `Inv`, the built system's
successors by an action of a name are the encodings of the model's by the action of that name. -/
theorem succ_enc {β : Bounds} (hc : Checked M T β) {s : State} (hI : Inv M T β.intMax s)
    (t : Built.State) (n : String) :
    (∃ j b, T.acts[j]? = some b ∧ b.name = n ∧ (j, t) ∈ T.succ (enc M T s)) ↔
      ∃ l t0 a, (l, t0) ∈ M.succ β.intMax s ∧ M.acts[l.act]? = some a ∧ a.name = n ∧
        t = enc M T t0 := by
  constructor
  · rintro ⟨j, b, hb, rfl, hj⟩
    obtain ⟨b', hb', ht⟩ := (mem_succ_iff _ j t).mp hj
    rw [hb] at hb'; cases hb'
    have hbm := List.mem_of_getElem? hb
    obtain ⟨a, ha, han⟩ := hc.named b hbm
    obtain ⟨b', hf, hab⟩ := hc.acts a ha
    rw [han, find?_name (name := (·.name)) hc.anames hbm] at hf
    cases hf
    obtain ⟨e, he, k, hk, r, hr, rfl⟩ := (act_step hc hI hab t).mp ht
    obtain ⟨ja, hja⟩ := List.mem_iff_getElem?.mp ha
    obtain ⟨l, hl, hla⟩ := (succ_core0_label hc.core ja).mpr ⟨a, hja, e, he, k, hk, r, hr, rfl⟩
    exact ⟨l, _, a, hl, hla ▸ hja, han, rfl⟩
  · rintro ⟨l, t0, a, hl, hla, rfl, rfl⟩
    obtain ⟨a', hja, e, he, k, hk, r, hr, rfl⟩ := (succ_core0_label hc.core l.act).mp ⟨l, hl, rfl⟩
    rw [hla] at hja; cases hja
    obtain ⟨b, hf, hab⟩ := hc.acts a (List.mem_of_getElem? hla)
    have hbn : b.name = a.name := by simpa using List.find?_some hf
    obtain ⟨j, hj⟩ := List.mem_iff_getElem?.mp (List.mem_of_find?_eq_some hf)
    exact ⟨j, b, hj, hbn,
      (mem_succ_iff _ j _).mpr ⟨b, hj, (act_step hc hI hab _).mpr ⟨e, he, k, hk, r, hr, rfl⟩⟩⟩

theorem mem_rows_iff {s : State} {i : Nat} {r : Row} :
    r ∈ s.rows i ↔ ∃ k, k < (s.rows i).length ∧ s.row i k = r := by
  rw [List.mem_iff_getElem]
  constructor
  · rintro ⟨k, hk, rfl⟩
    exact ⟨k, hk, by simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hk]⟩
  · rintro ⟨k, hk, rfl⟩
    exact ⟨k, hk, by simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hk]⟩

/-- Lemma I1, the step: `Inv` holds of every successor of a state satisfying it. -/
theorem inv_succ {β : Bounds} (hc : Checked M T β) {s : State} (hI : Inv M T β.intMax s)
    {l : Label} {t : State} (hl : (l, t) ∈ M.succ β.intMax s) : Inv M T β.intMax t := by
  obtain ⟨a, ha, e, he, k, hk, r, hr, rfl⟩ := (succ_core0 hc.core).mp ⟨l, hl⟩
  obtain ⟨b, -, hab⟩ := hc.acts a ha
  have hab' := hab
  unfold actOk at hab'
  cases hbi : bent M T a.ent with
  | none => simp [he, hbi] at hab'
  | some bi =>
  cases hen : T.ent? bi with
  | none => simp [he, hbi, hen] at hab'
  | some en =>
  have hm := ment_of_bent hc.mnames hbi
  obtain ⟨hlt, hlen, hrowsI⟩ := hI bi en a.ent e hen hm he
  obtain ⟨hkl, hkex⟩ := Act.ex_of_mem_slots hk
  obtain ⟨hxo, hxr, -, hxp, hxa⟩ := hrowsI _ (row_mem hkl)
  have hxv : (s.row a.ent k).vals ∈
      (if a.kind = .create then [e.baseVals] else rowVals T β.intMax bi e) := by
    split
    · rename_i hcr; rw [if_pos hcr] at hkex; simp [hxa (by rw [hkex]; decide)]
    · rename_i hcr; rw [if_neg hcr] at hkex; exact hxp hkex
  obtain ⟨-, -, -, -, hposts, -⟩ := actOk_row hab he hbi hen hxo hxr hxv hkex
  have hr9 := hposts r hr
  intro bi' en' i' e' hen' hm' he'
  obtain ⟨hlt', hlen', hrows'⟩ := hI bi' en' i' e' hen' hm' he'
  refine ⟨by simpa [State.put] using hlt', by rw [State.length_rows_put]; exact hlen',
    fun r' hr' => ?_⟩
  obtain ⟨k', hk', rfl⟩ := mem_rows_iff.mp hr'
  rw [State.length_rows_put] at hk'
  by_cases hik : i' = a.ent ∧ k' = k
  · obtain ⟨rfl, rfl⟩ := hik
    have : bi' = bi := ment_inj hc.tnames hm' hm
    subst this
    rw [hen] at hen'; cases hen'
    rw [he] at he'; cases he'
    rw [State.row_put_same s _ _ r hlt hkl]
    exact hr9
  · rw [State.row_put_other s a.ent k i' k' r (by omega)]
    exact hrows' _ (row_mem hk')

end RdraIsh.Deep

/-! ## The reachable graphs -/

namespace RdraIsh.Deep

variable {M : Model} {T : TS}

/-- The built system as a transition system, each step labelled by its action's name. -/
def builtLts (T : TS) : LTS Built.State String where
  init t := t ∈ T.inits
  step s n t := ∃ j b, T.acts[j]? = some b ∧ b.name = n ∧ (j, t) ∈ T.succ s

/-- The model's transition system with each step labelled by its action's name. -/
def namedLts (M : Model) (β : Bounds) : LTS State String where
  init s := s ∈ M.inits β
  step s n t := ∃ l a, (l, t) ∈ M.succ β.intMax s ∧ M.acts[l.act]? = some a ∧ a.name = n

theorem inv_reach {β : Bounds} (hc : Checked M T β) (hinv0 : ∀ s ∈ M.inits β, Inv M T β.intMax s)
    {s : State} (h : (M.lts β).Reach s) : Inv M T β.intMax s := by
  induction h with
  | init h => exact hinv0 _ h
  | step _ hst ih => exact inv_succ hc ih hst

/-- The theorem (docs/theory/local-check.md): given the initial states, the built system's
reachable states are the encodings of the model's, and from each the built steps by an action
of a name are the encodings of the model's steps by the action of that name. -/
theorem reach_enc {β : Bounds} (hc : Checked M T β)
    (hinit : ∀ t, t ∈ T.inits ↔ ∃ s ∈ M.inits β, t = enc M T s)
    (hinv0 : ∀ s ∈ M.inits β, Inv M T β.intMax s) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc M T t0) := by
  have hstep : ∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc M T t0 := by
    intro s hs n t
    simp only [builtLts, namedLts]
    rw [succ_enc hc (inv_reach hc hinv0 hs) t n]
    constructor
    · rintro ⟨l, t0, a, hl, ha, hn, rfl⟩
      exact ⟨t0, ⟨l, a, hl, ha, hn⟩, rfl⟩
    · rintro ⟨t0, ⟨l, a, hl, ha, hn⟩, rfl⟩
      exact ⟨l, t0, a, hl, ha, hn, rfl⟩
  refine ⟨fun t => ⟨fun h => ?_, fun ⟨s, hs, ht⟩ => ?_⟩, hstep⟩
  · induction h with
    | init h =>
      obtain ⟨s, hs, rfl⟩ := (hinit _).mp h
      exact ⟨s, LTS.Reach.init hs, rfl⟩
    | step _ hst ih =>
      obtain ⟨s, hs, rfl⟩ := ih
      obtain ⟨t0, ⟨l, -, hl, -⟩, rfl⟩ := (hstep s hs _ _).mp hst
      exact ⟨t0, LTS.Reach.step hs (show (M.lts β).step s l t0 from hl), rfl⟩
  · subst ht
    induction hs with
    | init h => exact LTS.Reach.init ((hinit _).mpr ⟨_, h, rfl⟩)
    | @step s0 l t0 hs hst ih =>
      obtain ⟨a, ha, -⟩ := (succ_core0_label hc.core l.act).mp ⟨l, hst, rfl⟩
      exact LTS.Reach.step (ih ⟨s0, hs, rfl⟩) ((hstep s0 hs a.name _).mpr ⟨t0, ⟨l, a, hst, ha, rfl⟩, rfl⟩)

end RdraIsh.Deep
