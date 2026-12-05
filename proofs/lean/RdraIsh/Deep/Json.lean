import Lean.Data.Json
import RdraIsh.Deep.Semantics

/-!
# A deep-embedding model as JSON

Lean's derived `ToJson` and `FromJson` for the syntax of `Deep/Syntax.lean` and the states of
`Deep/Semantics.lean`. The Rust test `dump_deep_models`
(`lifecycle/tests/reference/deep.rs`, through `semref/interp/deep.rs`) writes models and
states in this format, and `lake exe deep-check` (`DeepCheckMain.lean`) reads them.
-/

namespace RdraIsh.Deep
open Lean

deriving instance ToJson, FromJson for Val, Ty, Col, Key, Ent, Op, Rhs, Atom, Expr, Count,
  Linked, Quant, At, Read, Kind, Src, Choice, Write, Link, Other, Hop, Bound, PathRow, PathNode,
  Act, Body, Rule, Split, AfterRead, Anchor, After, GuardPath, PExpr, PLink, PKind, Property,
  Model,
  Ex, Row

end RdraIsh.Deep
