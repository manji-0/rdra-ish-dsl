use super::effects::EffectValue;
use super::keys::{EntityKey, UseCaseKey};

/// 比較演算子（モデル層）。`ast::CmpOp` の写し。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CmpOpModel {
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    /// `col in (a, b)`: the right-hand side is `Values`, read as `col == a or col == b`.
    In,
    /// `col not in (a, b)`: the right-hand side is `Values`, read as `col != a and col != b`.
    NotIn,
}

impl CmpOpModel {
    pub fn as_str(&self) -> &'static str {
        match self {
            CmpOpModel::Lt => "<",
            CmpOpModel::Gt => ">",
            CmpOpModel::Le => "<=",
            CmpOpModel::Ge => ">=",
            CmpOpModel::Eq => "==",
            CmpOpModel::Ne => "!=",
            CmpOpModel::In => "in",
            CmpOpModel::NotIn => "not in",
        }
    }

    /// `<`, `>`, `<=`, `>=`.
    pub fn is_ordered(&self) -> bool {
        matches!(
            self,
            CmpOpModel::Lt | CmpOpModel::Gt | CmpOpModel::Le | CmpOpModel::Ge
        )
    }
}

/// `(a, b)`: the values of an `in` / `not in`, each shown by `show`.
pub fn values_display(
    values: &[EffectValue],
    show: impl Fn(&EffectValue) -> std::string::String,
) -> std::string::String {
    let shown: Vec<_> = values.iter().map(show).collect();
    format!("({})", shown.join(", "))
}

/// 比較式の右辺。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CmpRhs {
    /// 同エンティティの別カラム参照（例: `selling`）。
    Column(std::string::String),
    /// 整数リテラル。
    IntLit(i64),
    /// 組み込み時間参照 `now`。
    Now,
    /// A value of the left-hand column's type (`status != open`, `@check(status == open)`).
    Value(EffectValue),
    /// The values of `in` / `not in`, distinct and never empty (`status in (open, paid)`).
    Values(Vec<EffectValue>),
}

impl CmpRhs {
    /// 軸キー・診断メッセージ用の表示文字列。
    pub fn display(&self) -> std::string::String {
        match self {
            CmpRhs::Column(c) => c.clone(),
            CmpRhs::IntLit(n) => n.to_string(),
            CmpRhs::Now => "now".to_string(),
            CmpRhs::Value(v) => v.literal(),
            CmpRhs::Values(vs) => values_display(vs, EffectValue::literal),
        }
    }
}

/// `stock < selling` のような比較命題。
/// BFS 状態空間では「デフォルト false の派生 Bool 軸」として扱われる。
/// 真偽は `drives(origin, Entity.column op rhs, true/false)` によって駆動される。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ComparisonProp {
    /// 比較左辺のカラム名（必ずカラム参照）。
    pub lhs_column: std::string::String,
    pub op: CmpOpModel,
    pub rhs: CmpRhs,
}

impl ComparisonProp {
    /// 軸キー文字列を返す（例: `"stock<selling"`, `"expired_at<now"`）。
    /// 同一比較式を一意な軸に対応付けるためのキーとして使用。
    pub fn axis_key(&self) -> std::string::String {
        format!(
            "{}{}{}",
            self.lhs_column,
            self.op.as_str(),
            self.rhs.display()
        )
    }

    /// 人が読める表示文字列（例: `"stock < selling"`）。
    pub fn display(&self) -> std::string::String {
        format!(
            "{} {} {}",
            self.lhs_column,
            self.op.as_str(),
            self.rhs.display()
        )
    }
}

/// What a comparison of a logical `@derived` column `d` with values gives where `d` is true,
/// where it is false, and where it is null: `Some(holds)`, or `None` for unknown.
pub type DerivedOutcomes = [Option<bool>; 3];

impl ComparisonProp {
    /// `d op v` over a logical `@derived` column `d` and values (`d == true`, `d != false`,
    /// `d in (true, present)`, `d == null`): what the comparison gives where `d` is true,
    /// false, and null. `in` is the `or` of its equalities, `!=` and `not in` their negation:
    /// a Bool value is unknown on a null `d`, `null` holds there and `present` fails there,
    /// as for a column with a variable. `None` for any other right-hand side or operator.
    pub fn derived_outcomes(&self) -> Option<DerivedOutcomes> {
        let values: &[EffectValue] = match &self.rhs {
            CmpRhs::Value(v) => std::slice::from_ref(v),
            CmpRhs::Values(vs) => vs,
            CmpRhs::Column(_) | CmpRhs::IntLit(_) | CmpRhs::Now => return None,
        };
        if !values.iter().all(|v| {
            matches!(
                v,
                EffectValue::Bool(_) | EffectValue::Null | EffectValue::Present
            )
        }) {
            return None;
        }
        let negated = match self.op {
            CmpOpModel::Eq | CmpOpModel::In => false,
            CmpOpModel::Ne | CmpOpModel::NotIn => true,
            CmpOpModel::Lt | CmpOpModel::Gt | CmpOpModel::Le | CmpOpModel::Ge => return None,
        };
        let present = values.contains(&EffectValue::Present);
        let on = |b: bool| Some(present || values.contains(&EffectValue::Bool(b)));
        let on_null = if values.contains(&EffectValue::Null) {
            Some(true)
        } else if values.iter().any(|v| matches!(v, EffectValue::Bool(_))) {
            None
        } else {
            Some(false)
        };
        Some([on(true), on(false), on_null].map(|o| o.map(|holds| holds != negated)))
    }
}

/// How the lifecycle reads a comparison with `outcomes` over `d` at `polarity` (where it is
/// not `not polarity`), through `passes(e, true)` (`e` is not false) and `passes(e, false)`
/// (`e` is not true) of `d`'s expression `e`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DerivedReading {
    /// No read: the comparison is the constant.
    Const(bool),
    /// `passes(e, polarity)`, negated when `negated`.
    One { polarity: bool, negated: bool },
    /// `passes(e, true) and passes(e, false)` (`d` is null), negated when `negated`.
    Both { negated: bool },
}

impl DerivedReading {
    pub fn of(outcomes: DerivedOutcomes, polarity: bool) -> Self {
        let fails = outcomes.map(|o| o == Some(!polarity));
        let one = |polarity, negated| DerivedReading::One { polarity, negated };
        match fails {
            [false, false, false] => DerivedReading::Const(true),
            [true, true, true] => DerivedReading::Const(false),
            // Not true.
            [true, false, false] => one(false, false),
            // Not false.
            [false, true, false] => one(true, false),
            // False.
            [true, false, true] => one(true, true),
            // True.
            [false, true, true] => one(false, true),
            // Null.
            [true, true, false] => DerivedReading::Both { negated: false },
            // Not null.
            [false, false, true] => DerivedReading::Both { negated: true },
        }
    }

    /// How many times the reading builds `d`'s expression.
    pub fn reads(self) -> u64 {
        match self {
            DerivedReading::Const(_) => 0,
            DerivedReading::One { .. } => 1,
            DerivedReading::Both { .. } => 2,
        }
    }

    /// The most times a comparison with `outcomes` builds `d`'s expression at either
    /// polarity: a `not` around it flips the polarity it is read at.
    pub fn most_reads(outcomes: DerivedOutcomes) -> u64 {
        [true, false]
            .map(|p| DerivedReading::of(outcomes, p).reads())
            .into_iter()
            .max()
            .unwrap_or(0)
    }
}

/// `drives(origin, Entity.column op rhs, true/false)` で宣言された
/// 比較命題の真偽効果（解析後）。
#[derive(Debug, Clone)]
pub struct PropositionEffect {
    /// 効果を起こす usecase。
    pub origin: UseCaseKey,
    /// 対象 entity のキー。
    pub entity: EntityKey,
    /// 真偽を変化させる比較命題。
    pub prop: ComparisonProp,
    /// 設定する真偽値。
    pub truth: bool,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,
}

/// A condition over one entity's columns: a `@check`, or a logical `@derived`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CheckExpr {
    Cmp(ComparisonProp),
    Not(Box<CheckExpr>),
    And(Box<CheckExpr>, Box<CheckExpr>),
    Or(Box<CheckExpr>, Box<CheckExpr>),
}

impl CheckExpr {
    /// The canonical text, as `rdra-ish fmt` prints it.
    pub fn display(&self) -> std::string::String {
        match self {
            CheckExpr::Cmp(prop) => prop.display(),
            CheckExpr::Not(inner) => format!("not ({})", inner.display()),
            CheckExpr::And(a, b) => format!("({}) and ({})", a.display(), b.display()),
            CheckExpr::Or(a, b) => format!("({}) or ({})", a.display(), b.display()),
        }
    }

    /// Every comparison leaf, left to right.
    pub fn comparisons(&self) -> Vec<&ComparisonProp> {
        match self {
            CheckExpr::Cmp(prop) => vec![prop],
            CheckExpr::Not(inner) => inner.comparisons(),
            CheckExpr::And(a, b) | CheckExpr::Or(a, b) => {
                let mut out = a.comparisons();
                out.extend(b.comparisons());
                out
            }
        }
    }
}

/// One `@check(expr)` of a column.
#[derive(Debug, Clone)]
pub struct ColumnCheck {
    pub expr: CheckExpr,
    pub site: Option<crate::location::LocatedSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArithOperand {
    Column(std::string::String),
    Int(i64),
}

impl ArithOperand {
    fn display(&self) -> std::string::String {
        match self {
            ArithOperand::Column(c) => c.clone(),
            ArithOperand::Int(n) => n.to_string(),
        }
    }
}

/// `lhs op rhs` with `op` one of `+ - *`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArithExpr {
    pub lhs: ArithOperand,
    pub op: rdra_ish_syntax::ast::ArithOp,
    pub rhs: ArithOperand,
}

impl ArithExpr {
    /// The columns it reads, left to right.
    pub fn columns(&self) -> impl Iterator<Item = &str> {
        [&self.lhs, &self.rhs].into_iter().filter_map(|o| match o {
            ArithOperand::Column(c) => Some(c.as_str()),
            ArithOperand::Int(_) => None,
        })
    }
}

/// The expression of `@derived(expr)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DerivedExpr {
    /// Derives a Bool column; the lifecycle substitutes it where a construct reads it.
    Logical(CheckExpr),
    /// Derives a numeric column; the lifecycle works it out where a construct reads it.
    Arith(ArithExpr),
    /// Derives a `Date` or a `DateTime`, which the lifecycle works out the same way.
    Moved(MovedDate),
}

/// `delivered_at + days(30)`: a date column of the same type, moved by a length of time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedDate {
    pub column: std::string::String,
    pub shift: super::Duration,
}

impl DerivedExpr {
    /// The columns a number or a date is worked out from, left to right; `None` for a condition.
    pub fn operands(&self) -> Option<Vec<&str>> {
        match self {
            DerivedExpr::Logical(_) => None,
            DerivedExpr::Arith(a) => Some(a.columns().collect()),
            DerivedExpr::Moved(d) => Some(vec![&d.column]),
        }
    }

    /// The canonical text, as `rdra-ish fmt` prints it.
    pub fn display(&self) -> std::string::String {
        match self {
            DerivedExpr::Logical(expr) => expr.display(),
            DerivedExpr::Arith(a) => {
                format!("{} {} {}", a.lhs.display(), a.op.as_str(), a.rhs.display())
            }
            DerivedExpr::Moved(d) => format!("{}{}", d.column, d.shift.offset_text()),
        }
    }
}
