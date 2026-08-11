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
}
