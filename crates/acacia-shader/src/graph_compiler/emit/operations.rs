use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{NodeId, PortType};
use crate::graph_compiler::types::unify;

use super::EmitCtx;

impl EmitCtx<'_> {
    pub(super) fn bin_op(&mut self, id: NodeId, op: &str) -> Result<(String, PortType), CompileError> {
        let (a, at) = self.req(id, 0)?;
        let (b, bt) = self.req(id, 1)?;
        let t = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
        let a = self.coerce(&a, at, t)?;
        let b = self.coerce(&b, bt, t)?;
        Ok((format!("({a} {op} {b})"), t))
    }

    pub(super) fn bin_call(&mut self, id: NodeId, func: &str) -> Result<(String, PortType), CompileError> {
        let (a, at) = self.req(id, 0)?;
        let (b, bt) = self.req(id, 1)?;
        let t = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
        let a = self.coerce(&a, at, t)?;
        let b = self.coerce(&b, bt, t)?;
        Ok((format!("{func}({a}, {b})"), t))
    }

    pub(super) fn unary_call(&mut self, id: NodeId, func: &str) -> Result<(String, PortType), CompileError> {
        let (x, t) = self.req(id, 0)?;
        Ok((format!("{func}({x})"), t))
    }

    pub(super) fn ternary_call(&mut self, id: NodeId, func: &str) -> Result<(String, PortType), CompileError> {
        let (a, at) = self.req(id, 0)?;
        let (b, bt) = self.req(id, 1)?;
        let (c, ct) = self.req(id, 2)?;
        let t0 = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
        let t = unify(t0, ct).ok_or(CompileError::IncompatibleTypes { from: ct, to: t0 })?;
        let a = self.coerce(&a, at, t)?;
        let b = self.coerce(&b, bt, t)?;
        let c = self.coerce(&c, ct, t)?;
        Ok((format!("{func}({a}, {b}, {c})"), t))
    }

    /// `select` between the unified true and false inputs on a Bool, which
    /// is a `u32` holding 0 or 1. Only a Bool reads as the predicate.
    pub(super) fn branch(&mut self, id: NodeId) -> Result<(String, PortType), CompileError> {
        let predicate = self.req_coerced(id, 0, PortType::Bool)?;
        let (on_true, true_type) = self.req(id, 1)?;
        let (on_false, false_type) = self.req(id, 2)?;
        let t = unify(true_type, false_type).ok_or(CompileError::IncompatibleTypes {
            from: false_type,
            to: true_type,
        })?;
        let on_true = self.coerce(&on_true, true_type, t)?;
        let on_false = self.coerce(&on_false, false_type, t)?;
        Ok((format!("select({on_false}, {on_true}, {predicate} != 0u)"), t))
    }
}
