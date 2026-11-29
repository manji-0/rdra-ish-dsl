import RdraIsh.Deep.Props
open RdraIsh.Deep

theorem getD_set {α : Type} (l : List α) (kk ki : Nat) (v d : α) :
    (l.set kk v).getD ki d = if kk = ki ∧ ki < l.length then v else l.getD ki d := by
  simp only [List.getD_eq_getElem?_getD, List.getElem?_set]
  by_cases h : kk = ki
  · subst h
    by_cases hl : kk < l.length
    · simp [hl]
    · simp [hl]
  · simp [h]

theorem deleteOkExcept_no_child {M : Model} {s : State} {p i : Nat} {spare : Option (Nat × Nat)}
    {c ki : Nat} {ce : Ent} {k : Key} (hc : M.ents[c]? = some ce) (hk : ce.keys[ki]? = some k)
    (hpar : k.parent = p) (hrestr : k.restricts = true)
    (hok : M.deleteOkExcept s p i spare = true) {x : Nat} (hx : x < (s.rows c).length)
    (hpres : (s.row c x).ex = .present) (hown : (s.row c x).owners.getD ki none = some i)
    (hnot : spare ≠ some (c, x)) : False := by
  unfold Model.deleteOkExcept at hok
  rw [List.all_eq_true] at hok
  have hce := hok (ce, c) (List.mem_zipIdx_iff_getElem?.mpr hc)
  simp only [List.all_eq_true] at hce
  have hkk := hce (k, ki) (List.mem_zipIdx_iff_getElem?.mpr hk)
  simp only [hpar, hrestr, bne_self_eq_false, Bool.not_true, Bool.false_or,
    List.all_eq_true, List.mem_range] at hkk
  have := hkk x hx
  rw [hpres, hown] at this
  simp [hnot] at this

theorem ownerSkip_of_create {kind : Kind} {e : Ent} {s : State} {skip : Option Nat}
    {os : List (Option Nat)} {k : Key} {ki : Nat} (hk : kind = .create)
    (hos : os ∈ ownerChoicesSkip kind e s skip) (hkey : e.keys[ki]? = some k) :
    os.length = e.keys.length ∧
      (skip ≠ some ki →
        (k.optional = true ∧ os.getD ki none = none) ∨
        (k.optional = false ∧ ∃ j, os.getD ki none = some j ∧ (s.row k.parent j).ex = .present)) := by
  unfold ownerChoicesSkip at hos
  simp only [hk, ↓reduceIte] at hos
  have hlen := length_of_mem_cartesian hos
  simp only [List.length_map, List.length_zipIdx] at hlen
  refine ⟨hlen, fun hskip => ?_⟩
  have hki : ki < os.length := by
    rw [hlen]; exact (List.getElem?_eq_some_iff.mp hkey).1
  obtain ⟨xs, hxs, hmem⟩ := mem_cartesian hos (List.getElem?_eq_getElem hki)
  simp [List.getElem?_map, List.getElem?_zipIdx, hkey] at hxs
  subst hxs
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hki, Option.getD_some]
  have hne : ¬ (skip = some ki) := hskip
  cases hopt : k.optional <;> simp [hopt, hne, Key.base] at hmem ⊢
  · obtain ⟨j, hj, hjeq⟩ := hmem
    refine ⟨j, hjeq.symm, ?_⟩
    simp [State.presentSlots] at hj
    simpa using hj.2
  · exact hmem

theorem rows2_owners {a : Act} {o : Other} {start : Row × Row}
    {pick : List ((Bool × Nat) × Val × Option Guard)} :
    (a.rows2 o start pick).1.owners = start.1.owners ∧
      (a.rows2 o start pick).2.owners = start.2.owners := by
  unfold Act.rows2
  by_cases h1 : a.kind = .delete <;> by_cases h2 : o.kind = .delete <;> simp [h1, h2]
