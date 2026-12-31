//! Matches the arguments of a call with the parameters.

use crate::base::missing;
use crate::state::Checker;
use peak_ir::FunctionId;
use peak_source::{Diagnostic, Result, Span};
use peak_syntax::ast::{Expr, ExprKind};

impl<'t> Checker<'t> {
  /// The parameter that each argument gives.
  pub(crate) fn match_arguments(
    &self,
    function: FunctionId,
    node: &'t Expr,
    first: usize,
    extra_receiver: bool,
  ) -> Result<Vec<usize>> {
    Err(missing("match_arguments"))
  }

  /// Adds the default values and sorts the arguments.
  pub(crate) fn complete_arguments(
    &mut self,
    function: FunctionId,
    node: &'t Expr,
    first: usize,
    targets: &[usize],
  ) -> Result<()> {
    Err(missing("complete_arguments"))
  }
}

pub(crate) fn call_arguments<'t>(call: &'t Expr) -> &'t [Expr] {
  match &call.kind {
    ExprKind::Call { arguments, .. } => arguments,
    _ => &[],
  }
}

pub(crate) fn unexpected_argument(call: &Expr, index: usize) -> Span {
  call.close
}

pub(crate) fn wrong_argument(argument: &Expr, position: usize, function: &str) -> Box<Diagnostic> {
  missing("wrong_argument")
}

pub(crate) fn only_argument<'t>(call: &'t Expr) -> Result<&'t Expr> {
  Err(missing("only_argument"))
}

pub(crate) fn argument_value<'t>(argument: &'t Expr) -> &'t Expr {
  argument
}
