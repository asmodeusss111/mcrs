use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem;
use core::ops::ControlFlow;

use hashbrown::HashMap;

use crate::compile_options::CompileOptions;
use crate::diagnostic::{Diagnostic, ErrorKind, Span, Warning, WarningKind};
use crate::ir::{Function, Op, Region, ValueData, ValueId};
use crate::layout::VariableLayout;
use crate::math::{BinaryFn, MathName, RandomFn, TernaryFn, UnaryFn};
use crate::query::{Argument, Literal, QueryBinding, QueryHost, Resolution, UseContext};
use crate::resource::ResourceSet;
use crate::syntax::{
    BinaryOp, Body, Expr, ExprKind, Stmt, StmtKind, Syntax, UnaryOp, VariableSpace,
};
use crate::value::{Milestone, Rate, ValueType};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Lowered {
    pub(crate) value: ValueId,
    pub(crate) value_type: ValueType,
    pub(crate) missing: Option<ValueId>,
    pub(crate) binding: Option<QueryBinding>,
    pub(crate) poisoned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Temp {
    pub(crate) value: ValueId,
    pub(crate) value_type: ValueType,
    pub(crate) missing: ValueId,
}

struct Merge {
    then: ValueId,
    otherwise: ValueId,
    value_type: ValueType,
}

enum TempMerge {
    Same(Temp),
    Merged(ValueType),
}

struct BranchEnd {
    result: Lowered,
    temps: HashMap<Box<str>, Temp>,
    terminated: bool,
    region: Region,
}

pub(crate) struct Lowering<'a, H> {
    pub(crate) host: &'a mut H,
    pub(crate) layout: &'a mut VariableLayout,
    pub(crate) milestone: Milestone,
    pub(crate) resources: Option<&'a ResourceSet>,
    pub(crate) random: bool,
    pub(crate) values: Vec<ValueData>,
    pub(crate) regions: Vec<Region>,
    pub(crate) tables: Vec<Vec<u64>>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) warnings: Vec<Warning>,
    pub(crate) temps: HashMap<Box<str>, Temp>,
    pub(crate) coalesce_depth: u32,
    pub(crate) miss_checks: u32,
    pub(crate) output: Option<ValueType>,
    pub(crate) terminated: bool,
}

impl<H: QueryHost> Lowering<'_, H> {
    pub(crate) fn error(
        &mut self,
        kind: ErrorKind,
        span: Span,
        message: impl Into<String>,
    ) -> Lowered {
        self.diagnostics.push(Diagnostic::new(kind, span, message));
        let mut zero = self.number(0.0, span);
        zero.poisoned = true;
        zero
    }

    fn rate_of(&self, op: &Op) -> Rate {
        op.operands()
            .as_slice()
            .iter()
            .filter_map(|id| self.values.get(id.index()))
            .map(|data| data.rate)
            .max()
            .unwrap_or(Rate::Constant)
    }

    pub(crate) fn push(
        &mut self,
        op: Op,
        value_type: ValueType,
        rate: Rate,
        span: Span,
    ) -> ValueId {
        let id = ValueId(u32::try_from(self.values.len()).unwrap_or(u32::MAX));
        self.values.push(ValueData {
            op,
            value_type,
            rate,
            span,
        });
        if let Some(region) = self.regions.last_mut() {
            region.insts.push(id);
        }
        id
    }

    pub(crate) fn emit(&mut self, op: Op, value_type: ValueType, span: Span) -> ValueId {
        let rate = self.rate_of(&op);
        self.push(op, value_type, rate, span)
    }

    pub(crate) fn plain(&self, value: ValueId, value_type: ValueType) -> Lowered {
        Lowered {
            value,
            value_type,
            missing: None,
            binding: None,
            poisoned: false,
        }
    }

    pub(crate) fn number(&mut self, value: f32, span: Span) -> Lowered {
        let id = self.push(Op::Const(value), ValueType::Number, Rate::Constant, span);
        self.plain(id, ValueType::Number)
    }

    pub(crate) fn constant_id(&mut self, value: f32) -> ValueId {
        self.push(
            Op::Const(value),
            ValueType::Number,
            Rate::Constant,
            Span::default(),
        )
    }

    pub(crate) fn zero_of(&mut self, value_type: ValueType) -> ValueId {
        if value_type.is_bits() {
            self.push(
                Op::ConstBits(0),
                value_type,
                Rate::Constant,
                Span::default(),
            )
        } else {
            self.constant_id(0.0)
        }
    }

    pub(crate) fn ret(&mut self, result: Lowered, span: Span) {
        self.unify_output(result, span);
        self.emit(Op::Return(result.value), result.value_type, span);
        self.terminated = true;
    }

    fn unify_output(&mut self, result: Lowered, span: Span) {
        if result.poisoned {
            return;
        }
        match self.output {
            None => self.output = Some(result.value_type),
            Some(output) if output == result.value_type => {}
            Some(_) => {
                self.error(
                    ErrorKind::StaticType,
                    span,
                    "the results of the expression have different types",
                );
            }
        }
    }

    pub(crate) fn discarded(&mut self, lower: impl FnOnce(&mut Self)) {
        let temps = self.temps.clone();
        let terminated = self.terminated;
        let output = self.output;
        self.regions.push(Region::default());
        self.terminated = false;
        lower(self);
        self.regions.pop();
        self.temps = temps;
        self.terminated = terminated;
        self.output = output.or(self.output);
    }

    pub(crate) fn poisoned_zero(&mut self, span: Span) -> Lowered {
        let mut zero = self.number(0.0, span);
        zero.poisoned = true;
        zero
    }

    pub(crate) fn expect_number(&mut self, operand: Lowered, span: Span) -> Option<ValueId> {
        if operand.poisoned {
            return None;
        }
        if operand.value_type == ValueType::Number {
            return Some(operand.value);
        }
        self.error(
            ErrorKind::StaticType,
            span,
            "the operator takes numbers only",
        );
        None
    }

    pub(crate) fn check_missing(&mut self, missing: ValueId, span: Span) {
        let never = matches!(
            self.values.get(missing.index()).map(|data| &data.op),
            Some(Op::Const(value)) if value.to_bits() == 0
        );
        if self.coalesce_depth > 0 && !never {
            self.miss_checks += 1;
            self.emit(Op::MissOr(missing), ValueType::Number, span);
        }
    }

    pub(crate) fn missing_value(&mut self, span: Span) -> Lowered {
        let value = self.constant_id(0.0);
        let missing = self.constant_id(1.0);
        self.check_missing(missing, span);
        Lowered {
            value,
            value_type: ValueType::Number,
            missing: Some(missing),
            binding: None,
            poisoned: false,
        }
    }

    pub(crate) fn bound_query(&mut self, binding: QueryBinding, span: Span) -> Lowered {
        let value = self.push(
            Op::Query(binding.slot),
            binding.value_type,
            binding.rate,
            span,
        );
        let missing = self.push(
            Op::QueryMissing(binding.slot),
            ValueType::Number,
            binding.rate,
            span,
        );
        self.check_missing(missing, span);
        Lowered {
            value,
            value_type: binding.value_type,
            missing: Some(missing),
            binding: Some(binding),
            poisoned: false,
        }
    }

    pub(crate) fn branches(
        &mut self,
        condition: ValueId,
        span: Span,
        then: impl FnOnce(&mut Self) -> Lowered,
        otherwise: impl FnOnce(&mut Self) -> Lowered,
    ) -> Lowered {
        let before = self.temps.clone();
        let then_end = self.branch(then);
        self.temps = before.clone();
        let else_end = self.branch(otherwise);
        let (a, b) = (then_end.result, else_end.result);
        let poisoned = a.poisoned || b.poisoned;
        if a.value_type != b.value_type && !poisoned {
            self.error(
                ErrorKind::StaticType,
                span,
                "the branches give values of different types",
            );
        }
        let mut merges = alloc::vec![Merge {
            then: a.value,
            otherwise: b.value,
            value_type: a.value_type,
        }];
        let has_missing = a.missing.is_some() || b.missing.is_some();
        if has_missing {
            let then = self.flag_or_zero(a.missing);
            let otherwise = self.flag_or_zero(b.missing);
            merges.push(Merge {
                then,
                otherwise,
                value_type: ValueType::Number,
            });
        }
        let temps = self.merge_temps(&then_end.temps, &else_end.temps, span, &mut merges);
        let phis = self.emit_if(condition, then_end.region, else_end.region, &merges, span);

        let mut phi = phis.into_iter();
        let value = phi.next().unwrap_or(condition);
        let missing = if has_missing { phi.next() } else { None };
        self.temps = before;
        for (name, merged) in temps {
            let temp = match merged {
                TempMerge::Same(temp) => temp,
                TempMerge::Merged(value_type) => match (phi.next(), phi.next()) {
                    (Some(value), Some(missing)) => Temp {
                        value,
                        value_type,
                        missing,
                    },
                    _ => continue,
                },
            };
            self.temps.insert(name, temp);
        }
        self.terminated = then_end.terminated && else_end.terminated;
        Lowered {
            value,
            value_type: a.value_type,
            missing,
            binding: None,
            poisoned,
        }
    }

    fn flag_or_zero(&mut self, flag: Option<ValueId>) -> ValueId {
        match flag {
            Some(flag) => flag,
            None => self.constant_id(0.0),
        }
    }

    fn merge_temps(
        &mut self,
        then: &HashMap<Box<str>, Temp>,
        otherwise: &HashMap<Box<str>, Temp>,
        span: Span,
        merges: &mut Vec<Merge>,
    ) -> Vec<(Box<str>, TempMerge)> {
        let mut names: Vec<&Box<str>> = then.keys().chain(otherwise.keys()).collect();
        names.sort();
        names.dedup();
        let mut temps = Vec::with_capacity(names.len());
        for name in names {
            let (then_temp, else_temp) = (then.get(name).copied(), otherwise.get(name).copied());
            if then_temp == else_temp {
                if let Some(temp) = then_temp {
                    temps.push((name.clone(), TempMerge::Same(temp)));
                }
                continue;
            }
            let value_type = then_temp
                .or(else_temp)
                .map_or(ValueType::Number, |temp| temp.value_type);
            let then_temp = self.temp_or_missing(then_temp, value_type);
            let else_temp = self.temp_or_missing(else_temp, value_type);
            if then_temp.value_type != else_temp.value_type {
                self.error(
                    ErrorKind::StaticType,
                    span,
                    format!("`temp.{name}` holds values of different types in the branches"),
                );
                continue;
            }
            merges.push(Merge {
                then: then_temp.value,
                otherwise: else_temp.value,
                value_type,
            });
            merges.push(Merge {
                then: then_temp.missing,
                otherwise: else_temp.missing,
                value_type: ValueType::Number,
            });
            temps.push((name.clone(), TempMerge::Merged(value_type)));
        }
        temps
    }

    fn emit_if(
        &mut self,
        condition: ValueId,
        mut then: Region,
        mut otherwise: Region,
        merges: &[Merge],
        span: Span,
    ) -> Vec<ValueId> {
        then.yields.extend(merges.iter().map(|merge| merge.then));
        otherwise
            .yields
            .extend(merges.iter().map(|merge| merge.otherwise));
        let rate = then
            .yields
            .iter()
            .chain(&otherwise.yields)
            .chain([&condition])
            .filter_map(|id| self.values.get(id.index()))
            .map(|data| data.rate)
            .max()
            .unwrap_or(Rate::Constant);
        let mut results = Vec::with_capacity(merges.len());
        for merge in merges {
            results.push(self.values_len());
            self.values.push(ValueData {
                op: Op::Phi,
                value_type: merge.value_type,
                rate,
                span,
            });
        }
        let value_type = merges
            .first()
            .map_or(ValueType::Number, |merge| merge.value_type);
        self.emit(
            Op::If {
                condition,
                then,
                otherwise,
                results: results.clone(),
            },
            value_type,
            span,
        );
        results
    }

    fn values_len(&self) -> ValueId {
        ValueId(u32::try_from(self.values.len()).unwrap_or(u32::MAX))
    }

    fn temp_or_missing(&mut self, temp: Option<Temp>, value_type: ValueType) -> Temp {
        if let Some(temp) = temp {
            return temp;
        }
        let value = self.zero_of(value_type);
        let missing = self.constant_id(1.0);
        Temp {
            value,
            value_type,
            missing,
        }
    }

    fn branch(&mut self, lower: impl FnOnce(&mut Self) -> Lowered) -> BranchEnd {
        self.regions.push(Region::default());
        let terminated = mem::replace(&mut self.terminated, false);
        let result = lower(self);
        let branch_terminated = mem::replace(&mut self.terminated, terminated);
        let region = self.regions.pop().unwrap_or_default();
        BranchEnd {
            result,
            temps: self.temps.clone(),
            terminated: branch_terminated,
            region,
        }
    }
}

pub(crate) struct ArrayElements {
    raw: Vec<u64>,
    value_type: ValueType,
}

impl<H: QueryHost> Lowering<'_, H> {
    pub(crate) fn resolved_query(
        &mut self,
        name: &str,
        given: Option<&[Argument<'_>]>,
        path: &[Box<str>],
        span: Span,
    ) -> Lowered {
        let resolution = match self.host.resolve_query(name, given, self.milestone) {
            Ok(resolution) => resolution,
            Err(error) => return self.error(error.kind, span, error.message),
        };
        match resolution {
            Resolution::Bound(binding) => {
                if !path.is_empty() {
                    return self.error(
                        ErrorKind::StaticType,
                        span,
                        format!("`query.{name}` has no members"),
                    );
                }
                self.bound_query(binding, span)
            }
            Resolution::Unknown if self.host.use_context() == UseContext::Block => self.error(
                ErrorKind::UnknownQuery,
                span,
                format!("no query `query.{name}` in a block condition"),
            ),
            Resolution::Unknown => {
                self.warn_query(WarningKind::UnknownQuery, name.into(), span);
                self.missing_value(span)
            }
            Resolution::OutOfContext => {
                self.warn_query(WarningKind::QueryOutOfContext, name.into(), span);
                self.missing_value(span)
            }
            Resolution::UnknownCase => {
                let cases: Vec<String> = given
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|argument| match argument {
                        Argument::Literal(Literal::String(text)) => Some(format!("'{text}'")),
                        _ => None,
                    })
                    .collect();
                let name = format!("{name}({})", cases.join(", "));
                self.warn_query(WarningKind::UnknownQuery, name, span);
                self.number(0.0, span)
            }
        }
    }

    fn warn_query(&mut self, kind: WarningKind, name: String, span: Span) {
        if !self
            .warnings
            .iter()
            .any(|warning| warning.kind == kind && warning.name == name)
        {
            self.warnings.push(Warning { kind, span, name });
        }
    }

    pub(crate) fn pure_query_check(
        &mut self,
        pure: PureQuery,
        name: &str,
        argument_count: usize,
        path: &[Box<str>],
        span: Span,
    ) -> ControlFlow<Lowered> {
        if self.milestone < Milestone::Two {
            return ControlFlow::Break(self.error(
                ErrorKind::Unsupported,
                span,
                format!("`query.{name}` belongs to a later milestone"),
            ));
        }
        if !pure.accepts(argument_count) {
            return ControlFlow::Break(self.error(
                ErrorKind::Arity,
                span,
                format!("`query.{name}` does not take {argument_count} arguments"),
            ));
        }
        if !path.is_empty() {
            return ControlFlow::Break(self.error(
                ErrorKind::StaticType,
                span,
                format!("`query.{name}` has no members"),
            ));
        }
        ControlFlow::Continue(())
    }

    pub(crate) fn pure_query_op(
        &mut self,
        pure: PureQuery,
        values: &[ValueId],
        span: Span,
    ) -> Lowered {
        let Some((&subject, rest)) = values.split_first() else {
            return self.poisoned_zero(span);
        };
        let id = match pure {
            PureQuery::InRange => match rest {
                [lo, hi] => self.emit(
                    Op::Ternary(TernaryFn::InRange, subject, *lo, *hi),
                    ValueType::Number,
                    span,
                ),
                _ => return self.poisoned_zero(span),
            },
            PureQuery::ApproxEq | PureQuery::All | PureQuery::Any => {
                let (test, join) = match pure {
                    PureQuery::ApproxEq => (BinaryFn::ApproxEqual, BinaryFn::BothTruthy),
                    PureQuery::All => (BinaryFn::Equal, BinaryFn::BothTruthy),
                    _ => (BinaryFn::Equal, BinaryFn::EitherTruthy),
                };
                let mut joined: Option<ValueId> = None;
                for value in rest {
                    let tested =
                        self.emit(Op::Binary(test, subject, *value), ValueType::Number, span);
                    joined = Some(match joined {
                        Some(previous) => {
                            self.emit(Op::Binary(join, previous, tested), ValueType::Number, span)
                        }
                        None => tested,
                    });
                }
                match joined {
                    Some(joined) => joined,
                    None => return self.poisoned_zero(span),
                }
            }
        };
        self.plain(id, ValueType::Number)
    }

    pub(crate) fn math_callee(
        &mut self,
        name: &str,
        argument_count: Option<usize>,
        span: Span,
    ) -> ControlFlow<Lowered, MathName> {
        let Some(function) = MathName::lookup(name) else {
            return ControlFlow::Break(self.error(
                ErrorKind::UnknownFunction,
                span,
                format!("no function `math.{name}`"),
            ));
        };
        if function == MathName::Pi {
            if argument_count.is_some() {
                return ControlFlow::Break(self.error(
                    ErrorKind::Arity,
                    span,
                    "`math.pi` has no argument list",
                ));
            }
            return ControlFlow::Break(self.number(core::f32::consts::PI, span));
        }
        let Some(argument_count) = argument_count else {
            return ControlFlow::Break(self.error(
                ErrorKind::Arity,
                span,
                format!("`math.{name}` needs an argument list"),
            ));
        };
        if argument_count != function.arity() {
            return ControlFlow::Break(self.error(
                ErrorKind::Arity,
                span,
                format!(
                    "`math.{name}` takes {} arguments, not {}",
                    function.arity(),
                    argument_count
                ),
            ));
        }
        if matches!(function, MathName::Random(_) | MathName::DieRoll(_)) && !self.random {
            return ControlFlow::Break(self.error(
                ErrorKind::Unsupported,
                span,
                format!("`math.{name}` needs a random stream, which this context does not have"),
            ));
        }
        if function.milestone() > self.milestone {
            return ControlFlow::Break(self.error(
                ErrorKind::Unsupported,
                span,
                format!("`math.{name}` belongs to a later milestone"),
            ));
        }
        ControlFlow::Continue(function)
    }

    pub(crate) fn math_op(
        &mut self,
        function: MathName,
        values: &[ValueId],
        span: Span,
    ) -> Lowered {
        let op = match (function, values) {
            (MathName::Unary(function), [a]) => Op::Unary(function, *a),
            (MathName::Binary(function), [a, b]) => Op::Binary(function, *a, *b),
            (MathName::Ternary(function), [a, b, c]) => Op::Ternary(function, *a, *b, *c),
            (MathName::Random(function), [a, b]) => {
                let count = self.constant_id(1.0);
                return self.random_op(function, [count, *a, *b], span);
            }
            (MathName::DieRoll(function), [count, a, b]) => {
                return self.random_op(function, [*count, *a, *b], span);
            }
            _ => return self.poisoned_zero(span),
        };
        let id = self.emit(op, ValueType::Number, span);
        self.plain(id, ValueType::Number)
    }

    fn random_op(
        &mut self,
        function: RandomFn,
        [count, a, b]: [ValueId; 3],
        span: Span,
    ) -> Lowered {
        let op = Op::Random {
            function,
            count,
            a,
            b,
        };
        let rate = self.rate_of(&op).max(Rate::EntityFrame);
        let id = self.push(op, ValueType::Number, rate, span);
        self.plain(id, ValueType::Number)
    }

    pub(crate) fn array_elements(
        &mut self,
        name: &str,
        span: Span,
    ) -> ControlFlow<Lowered, ArrayElements> {
        let Some(resources) = self.resources else {
            return ControlFlow::Break(self.error(
                ErrorKind::Misplaced,
                span,
                "an array outside a render controller",
            ));
        };
        let Some(elements) = resources.array(name) else {
            return ControlFlow::Break(self.error(
                ErrorKind::Misplaced,
                span,
                format!("no array `array.{name}`"),
            ));
        };
        let raw = elements.raw();
        let value_type = elements.element_type();
        if raw.is_empty() {
            return ControlFlow::Break(self.error(
                ErrorKind::StaticType,
                span,
                format!("`array.{name}` is empty"),
            ));
        }
        ControlFlow::Continue(ArrayElements { raw, value_type })
    }

    pub(crate) fn table_lookup(
        &mut self,
        elements: ArrayElements,
        index: ValueId,
        span: Span,
    ) -> Lowered {
        let ArrayElements { raw, value_type } = elements;
        let table = match u16::try_from(self.tables.len()) {
            Ok(table) => table,
            Err(_) => return self.error(ErrorKind::StaticType, span, "too many arrays"),
        };
        self.tables.push(raw);
        let id = self.emit(Op::Table(table, index), value_type, span);
        let rate = self
            .values
            .get(id.index())
            .map_or(Rate::Load, |data| data.rate.max(Rate::Load));
        if let Some(data) = self.values.get_mut(id.index()) {
            data.rate = rate;
        }
        self.plain(id, value_type)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PureQuery {
    InRange,
    ApproxEq,
    All,
    Any,
}

impl PureQuery {
    pub(crate) fn lookup(name: &str) -> Option<Self> {
        match name {
            "in_range" => Some(Self::InRange),
            "approx_eq" => Some(Self::ApproxEq),
            "all" => Some(Self::All),
            "any" => Some(Self::Any),
            _ => None,
        }
    }

    fn accepts(self, count: usize) -> bool {
        match self {
            Self::InRange => count == 3,
            Self::ApproxEq => count >= 2,
            Self::All | Self::Any => count >= 3,
        }
    }
}

pub(crate) struct LowerOutput {
    pub function: Function,
    pub warnings: Vec<Warning>,
}

pub(crate) fn lower<H: QueryHost>(
    syntax: &Syntax,
    layout: &mut VariableLayout,
    host: &mut H,
    options: &CompileOptions<'_>,
) -> Result<LowerOutput, Vec<Diagnostic>> {
    let mut lowering = Lowering {
        host,
        layout,
        milestone: options.milestone,
        resources: options.resources,
        random: options.random,
        values: Vec::new(),
        regions: alloc::vec![Region::default()],
        tables: Vec::new(),
        diagnostics: Vec::new(),
        warnings: Vec::new(),
        temps: HashMap::new(),
        coalesce_depth: 0,
        miss_checks: 0,
        output: None,
        terminated: false,
    };
    match &syntax.body {
        Body::Simple(expr) => {
            let result = lowering.expr(expr);
            lowering.ret(result, expr.span);
        }
        Body::Complex(statements) => {
            lowering.statements(statements);
            if !lowering.terminated {
                let zero = lowering.number(0.0, Span::default());
                lowering.ret(zero, Span::default());
            }
        }
    }
    if !lowering.diagnostics.is_empty() {
        return Err(lowering.diagnostics);
    }
    let body = lowering.regions.pop().unwrap_or_default();
    Ok(LowerOutput {
        function: Function {
            values: lowering.values,
            body,
            tables: lowering.tables,
            output: lowering.output.unwrap_or(ValueType::Number),
        },
        warnings: lowering.warnings,
    })
}

impl<H: QueryHost> Lowering<'_, H> {
    fn statements(&mut self, statements: &[Stmt]) {
        for statement in statements {
            if self.terminated {
                self.discarded(|this| this.statement(statement));
            } else {
                self.statement(statement);
            }
        }
    }

    fn statement(&mut self, statement: &Stmt) {
        match &statement.kind {
            StmtKind::Empty => {}
            StmtKind::Expr(expr) => {
                self.expr(expr);
            }
            StmtKind::Assign(target, value) => self.assign(target, value, statement.span),
            StmtKind::Return(expr) => {
                let result = self.expr(expr);
                self.ret(result, statement.span);
            }
            StmtKind::Block(statements) => self.statements(statements),
            StmtKind::Break | StmtKind::Continue => {
                self.error(
                    ErrorKind::Misplaced,
                    statement.span,
                    "`break` and `continue` need a loop",
                );
            }
            StmtKind::Loop(..) => {
                self.error(
                    ErrorKind::Unsupported,
                    statement.span,
                    "`loop` is not supported",
                );
            }
            StmtKind::ForEach(..) => {
                self.error(
                    ErrorKind::Unsupported,
                    statement.span,
                    "`for_each` is not supported",
                );
            }
        }
    }

    fn assign(&mut self, target: &Expr, value: &Expr, span: Span) {
        match &target.kind {
            ExprKind::Variable {
                space: VariableSpace::Variable,
                path,
            } => {
                if path.len() > 1 {
                    self.error(
                        ErrorKind::Unsupported,
                        target.span,
                        "struct variables are not supported",
                    );
                    return;
                }
                let name = path.first().map_or("", |name| &**name);
                let result = self.expr(value);
                if result.poisoned {
                    return;
                }
                if result.value_type == ValueType::Resource {
                    self.error(
                        ErrorKind::StaticType,
                        value.span,
                        "a resource cannot be stored in a variable",
                    );
                    return;
                }
                let slot = if let Ok(slot) = self.layout.declare(name, result.value_type) {
                    slot
                } else {
                    self.error(
                        ErrorKind::StaticType,
                        span,
                        format!("`variable.{name}` holds a value of another type"),
                    );
                    return;
                };
                let missing = match result.missing {
                    Some(missing) => missing,
                    None => self.constant_id(0.0),
                };
                let op = Op::StoreVar {
                    slot,
                    value: result.value,
                    missing,
                };
                let rate = self.rate_of(&op).max(Rate::EntityFrame);
                self.push(op, result.value_type, rate, span);
            }
            ExprKind::Variable {
                space: VariableSpace::Temp,
                path,
            } => {
                if path.len() > 1 {
                    self.error(
                        ErrorKind::TempStruct,
                        target.span,
                        "a temporary variable has one name",
                    );
                    return;
                }
                let name = path.first().map_or("", |name| &**name);
                let result = self.expr(value);
                if result.value_type == ValueType::Resource && !result.poisoned {
                    self.error(
                        ErrorKind::StaticType,
                        value.span,
                        "a resource cannot be stored in a variable",
                    );
                    return;
                }
                let missing = match result.missing {
                    Some(missing) => missing,
                    None => self.constant_id(0.0),
                };
                self.temps.insert(
                    name.into(),
                    Temp {
                        value: result.value,
                        value_type: result.value_type,
                        missing,
                    },
                );
            }
            _ => {
                self.error(
                    ErrorKind::Unsupported,
                    target.span,
                    "an assignment through `->` is not supported",
                );
            }
        }
    }

    fn expr(&mut self, expr: &Expr) -> Lowered {
        let span = expr.span;
        match &expr.kind {
            ExprKind::Number(value) => self.number(*value, span),
            ExprKind::Bool(value) => self.number(if *value { 1.0 } else { 0.0 }, span),
            ExprKind::String(text) => {
                let id = self.push(
                    Op::ConstBits(crate::value::string_hash(text)),
                    ValueType::String,
                    Rate::Constant,
                    span,
                );
                self.plain(id, ValueType::String)
            }
            ExprKind::This => {
                let id = self.push(Op::This, ValueType::Number, Rate::AnimationFrame, span);
                self.plain(id, ValueType::Number)
            }
            ExprKind::Unary(op, operand) => {
                let operand = self.expr(operand);
                let Some(operand) = self.expect_number(operand, span) else {
                    return self.poisoned_zero(span);
                };
                let function = match op {
                    UnaryOp::Not => UnaryFn::Not,
                    UnaryOp::Negate => UnaryFn::Negate,
                };
                let id = self.emit(Op::Unary(function, operand), ValueType::Number, span);
                self.plain(id, ValueType::Number)
            }
            ExprKind::Binary(BinaryOp::And, left, right) => self.and(left, right, span),
            ExprKind::Binary(BinaryOp::Or, left, right) => self.or(left, right, span),
            ExprKind::Binary(op, left, right) => self.binary(*op, left, right, span),
            ExprKind::Conditional {
                condition,
                then,
                otherwise,
            } => self.conditional(condition, then, otherwise.as_deref(), span),
            ExprKind::Coalesce(left, right) => self.coalesce(left, right, span),
            ExprKind::Block(statements) => {
                self.statements(statements);
                self.number(0.0, span)
            }
            ExprKind::AssignGroup(target, value) => {
                self.assign(target, value, span);
                self.number(0.0, span)
            }
            ExprKind::Query {
                name,
                arguments,
                path,
            } => self.query(name, arguments.as_deref(), path, span),
            ExprKind::Math { name, arguments } => self.math(name, arguments.as_deref(), span),
            ExprKind::Variable { space, path } => self.variable(*space, path, span),
            ExprKind::Resource { kind, name } => {
                let Some(resources) = self.resources else {
                    return self.error(
                        ErrorKind::Misplaced,
                        span,
                        "a resource outside a render controller",
                    );
                };
                let Some(resource) = resources.resource(*kind, name) else {
                    return self.error(
                        ErrorKind::UnknownResource,
                        span,
                        format!("no resource with the short name `{name}`"),
                    );
                };
                let id = self.push(
                    Op::ConstBits(resource.to_bits()),
                    ValueType::Resource,
                    Rate::Load,
                    span,
                );
                self.plain(id, ValueType::Resource)
            }
            ExprKind::Array(_) => {
                self.error(ErrorKind::StaticType, span, "an array needs an index")
            }
            ExprKind::Index(array, index) => self.index(array, index, span),
            ExprKind::Arrow(..) => {
                self.error(ErrorKind::Unsupported, span, "`->` is not supported")
            }
        }
    }

    fn binary(&mut self, op: BinaryOp, left_expr: &Expr, right_expr: &Expr, span: Span) -> Lowered {
        let left = self.expr(left_expr);
        let right = self.expr(right_expr);
        if left.poisoned || right.poisoned {
            return self.poisoned_zero(span);
        }
        let function = match op {
            BinaryOp::Add => BinaryFn::Add,
            BinaryOp::Subtract => BinaryFn::Subtract,
            BinaryOp::Multiply => BinaryFn::Multiply,
            BinaryOp::Divide => BinaryFn::Divide,
            BinaryOp::Less => BinaryFn::Less,
            BinaryOp::LessEqual => BinaryFn::LessEqual,
            BinaryOp::Greater => BinaryFn::Greater,
            BinaryOp::GreaterEqual => BinaryFn::GreaterEqual,
            BinaryOp::Equal | BinaryOp::NotEqual => {
                return self.equality(
                    op == BinaryOp::NotEqual,
                    left,
                    right,
                    left_expr,
                    right_expr,
                    span,
                );
            }
            BinaryOp::And | BinaryOp::Or => BinaryFn::BothTruthy,
        };
        if left.value_type != ValueType::Number || right.value_type != ValueType::Number {
            return self.error(
                ErrorKind::StaticType,
                span,
                "the operator takes numbers only",
            );
        }
        let id = self.emit(
            Op::Binary(function, left.value, right.value),
            ValueType::Number,
            span,
        );
        self.plain(id, ValueType::Number)
    }

    fn equality(
        &mut self,
        negate: bool,
        left: Lowered,
        right: Lowered,
        left_expr: &Expr,
        right_expr: &Expr,
        span: Span,
    ) -> Lowered {
        for (operand, other) in [(left, right_expr), (right, left_expr)] {
            if let (Some(binding), Some(literal)) = (operand.binding, literal_of(other))
                && let Err(error) = self.host.check_comparison(binding, literal)
            {
                return self.error(error.kind, span, error.message);
            }
        }
        let id = match (left.value_type, right.value_type) {
            (ValueType::Number, ValueType::Number) => {
                let function = if negate {
                    BinaryFn::NotEqual
                } else {
                    BinaryFn::Equal
                };
                self.emit(
                    Op::Binary(function, left.value, right.value),
                    ValueType::Number,
                    span,
                )
            }
            (ValueType::String, ValueType::String) => self.emit(
                Op::CompareBits {
                    negate,
                    a: left.value,
                    b: right.value,
                },
                ValueType::Number,
                span,
            ),
            (ValueType::String, ValueType::Number) | (ValueType::Number, ValueType::String) => {
                self.constant_id(if negate { 1.0 } else { 0.0 })
            }
            _ => {
                return self.error(ErrorKind::StaticType, span, "a resource cannot be compared");
            }
        };
        self.plain(id, ValueType::Number)
    }

    fn variable(&mut self, space: VariableSpace, path: &[Box<str>], span: Span) -> Lowered {
        match space {
            VariableSpace::Variable => {
                if path.len() > 1 {
                    return self.error(
                        ErrorKind::Unsupported,
                        span,
                        "struct variables are not supported",
                    );
                }
                let name = path.first().map_or("", |name| &**name);
                let (slot, value_type) = match self.layout.slot(name) {
                    Some(slot) => (
                        slot,
                        self.layout.value_type(name).unwrap_or(ValueType::Number),
                    ),
                    None => match self.layout.declare(name, ValueType::Number) {
                        Ok(slot) => (slot, ValueType::Number),
                        Err(_) => {
                            return self.error(ErrorKind::StaticType, span, "too many variables");
                        }
                    },
                };
                let value = self.push(Op::LoadVar(slot), value_type, Rate::EntityFrame, span);
                let missing = self.push(
                    Op::VarMissing(slot),
                    ValueType::Number,
                    Rate::EntityFrame,
                    span,
                );
                self.check_missing(missing, span);
                Lowered {
                    value,
                    value_type,
                    missing: Some(missing),
                    binding: None,
                    poisoned: false,
                }
            }
            VariableSpace::Temp => {
                if path.len() > 1 {
                    return self.error(
                        ErrorKind::TempStruct,
                        span,
                        "a temporary variable has one name",
                    );
                }
                let name = path.first().map_or("", |name| &**name);
                let Some(temp) = self.temps.get(name).copied() else {
                    return self.missing_value(span);
                };
                self.check_missing(temp.missing, span);
                Lowered {
                    value: temp.value,
                    value_type: temp.value_type,
                    missing: Some(temp.missing),
                    binding: None,
                    poisoned: false,
                }
            }
            VariableSpace::Context => {
                let name = path.join(".");
                match self.host.resolve_context(&name) {
                    Some(binding) => self.bound_query(binding, span),
                    None => self.missing_value(span),
                }
            }
        }
    }

    fn and(&mut self, left: &Expr, right: &Expr, span: Span) -> Lowered {
        let condition = self.expr(left);
        let Some(condition) = self.expect_number(condition, left.span) else {
            return self.poisoned_zero(span);
        };
        self.branches(
            condition,
            span,
            |this| {
                let operand = this.expr(right);
                let Some(operand) = this.expect_number(operand, right.span) else {
                    return this.poisoned_zero(span);
                };
                let id = this.emit(Op::Unary(UnaryFn::Truthy, operand), ValueType::Number, span);
                this.plain(id, ValueType::Number)
            },
            |this| this.number(0.0, span),
        )
    }

    fn or(&mut self, left: &Expr, right: &Expr, span: Span) -> Lowered {
        let condition = self.expr(left);
        let Some(condition) = self.expect_number(condition, left.span) else {
            return self.poisoned_zero(span);
        };
        self.branches(
            condition,
            span,
            |this| this.number(1.0, span),
            |this| {
                let operand = this.expr(right);
                let Some(operand) = this.expect_number(operand, right.span) else {
                    return this.poisoned_zero(span);
                };
                let id = this.emit(Op::Unary(UnaryFn::Truthy, operand), ValueType::Number, span);
                this.plain(id, ValueType::Number)
            },
        )
    }

    fn conditional(
        &mut self,
        condition: &Expr,
        then: &Expr,
        otherwise: Option<&Expr>,
        span: Span,
    ) -> Lowered {
        let test = self.expr(condition);
        let Some(test) = self.expect_number(test, condition.span) else {
            return self.poisoned_zero(span);
        };
        self.branches(
            test,
            span,
            |this| this.expr(then),
            |this| match otherwise {
                Some(otherwise) => this.expr(otherwise),
                None => this.number(0.0, span),
            },
        )
    }

    fn coalesce(&mut self, left: &Expr, right: &Expr, span: Span) -> Lowered {
        let outer = self.coalesce_depth > 0;
        let saved = outer.then(|| self.emit(Op::MissTake, ValueType::Number, span));
        let checks = self.miss_checks;
        self.coalesce_depth += 1;
        let value = self.expr(left);
        self.coalesce_depth -= 1;
        if value.value_type == ValueType::Resource && !value.poisoned {
            return self.error(
                ErrorKind::StaticType,
                span,
                "`??` does not apply to a resource",
            );
        }
        if self.miss_checks == checks {
            if let Some(saved) = saved
                && let Some(region) = self.regions.last_mut()
            {
                region.insts.retain(|id| *id != saved);
            }
            self.discarded(|this| {
                this.expr(right);
            });
            return value;
        }
        let missing = self.emit(Op::MissTake, ValueType::Number, span);
        if let Some(saved) = saved {
            self.emit(Op::MissOr(saved), ValueType::Number, span);
        }
        let mut chosen_left = value;
        chosen_left.missing = None;
        chosen_left.binding = None;
        self.branches(missing, span, |this| this.expr(right), |_| chosen_left)
    }

    fn numbers(&mut self, arguments: &[Expr]) -> Option<Vec<ValueId>> {
        let mut values = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let lowered = self.expr(argument);
            values.push(self.expect_number(lowered, argument.span)?);
        }
        Some(values)
    }

    fn query(
        &mut self,
        name: &str,
        arguments: Option<&[Expr]>,
        path: &[Box<str>],
        span: Span,
    ) -> Lowered {
        if let Some(pure) = PureQuery::lookup(name) {
            let arguments = arguments.unwrap_or_default();
            if let ControlFlow::Break(refused) =
                self.pure_query_check(pure, name, arguments.len(), path, span)
            {
                return refused;
            }
            let Some(values) = self.numbers(arguments) else {
                return self.poisoned_zero(span);
            };
            return self.pure_query_op(pure, &values, span);
        }
        let mut lowered_arguments = Vec::new();
        for argument in arguments.unwrap_or_default() {
            lowered_arguments.push(if let Some(literal) = literal_of(argument) {
                Argument::Literal(literal)
            } else {
                self.expr(argument);
                Argument::Dynamic
            });
        }
        let given = arguments.map(|_| lowered_arguments.as_slice());
        self.resolved_query(name, given, path, span)
    }

    fn math(&mut self, name: &str, arguments: Option<&[Expr]>, span: Span) -> Lowered {
        let function = match self.math_callee(name, arguments.map(<[Expr]>::len), span) {
            ControlFlow::Continue(function) => function,
            ControlFlow::Break(done) => return done,
        };
        let Some(values) = self.numbers(arguments.unwrap_or_default()) else {
            return self.poisoned_zero(span);
        };
        self.math_op(function, &values, span)
    }

    fn index(&mut self, array: &Expr, index: &Expr, span: Span) -> Lowered {
        let ExprKind::Array(name) = &array.kind else {
            return self.error(ErrorKind::StaticType, span, "only an array takes an index");
        };
        let elements = match self.array_elements(name, span) {
            ControlFlow::Continue(elements) => elements,
            ControlFlow::Break(refused) => return refused,
        };
        let index = self.expr(index);
        let Some(index) = self.expect_number(index, span) else {
            return self.poisoned_zero(span);
        };
        self.table_lookup(elements, index, span)
    }
}

fn literal_of(expr: &Expr) -> Option<Literal<'_>> {
    match &expr.kind {
        ExprKind::Number(value) => Some(Literal::Number(*value)),
        ExprKind::Bool(value) => Some(Literal::Bool(*value)),
        ExprKind::String(text) => Some(Literal::String(text)),
        _ => None,
    }
}
