//! A decimal is kept as its text, which is the same one for equal values.

use peak_bytecode::decimal::Decimal;
use peak_bytecode::number::{self, Number};
use peak_bytecode::program::{Type, types};

use crate::machine::{Machine, Run, fail, internal};
use crate::value::Value;

impl Machine<'_> {
  pub(super) fn decimal(&self, value: &Value) -> Run<Decimal> {
    Decimal::parse(self.text(value)?).map_err(|_| internal("not a decimal"))
  }

  pub(super) fn push_decimal(&mut self, value: Decimal) -> Run {
    let text = self.new_text(value.to_string().into_bytes())?;
    self.push(text);
    Ok(())
  }

  fn pop_decimal(&mut self) -> Run<Decimal> {
    let value = self.pop()?;
    self.decimal(&value)
  }

  pub(super) fn operate_decimals(&mut self, operator: u8) -> Run {
    let right = self.pop_decimal()?;
    if operator == b'_' {
      return self.push_decimal(right.negated());
    }
    let left = self.pop_decimal()?;
    let holds = match operator {
      b'=' => left == right,
      b'~' => left != right,
      b'<' => left < right,
      b'[' => left <= right,
      b'>' => left > right,
      b']' => left >= right,
      _ => return self.push_decimal(left.operate(operator, right).map_err(fail)?),
    };
    self.push(Value::boolean(holds));
    Ok(())
  }

  pub(super) fn convert_decimal(&mut self, from: Type, to: Type) -> Run {
    if to == types::DECIMAL {
      // A float gives the digits that it prints.
      let text = number::format(Number(self.pop()?.bits), from);
      return match Decimal::parse(text.as_bytes()) {
        Ok(value) => self.push_decimal(value),
        Err(_) => self.does_not_fit(&text, to),
      };
    }
    let value = self.pop_decimal()?;
    if number::is_float(to) {
      let text = value.to_string();
      let real = if to == types::F32 { text.parse().map(f32::into) } else { text.parse::<f64>() };
      let real = real.map_err(|_| internal("not a decimal"))?;
      self.push(Value::number(Number::from_real(real).0));
      return Ok(());
    }
    let whole = value.whole();
    let bits = if to == types::U64 {
      whole.and_then(|whole| u64::try_from(whole).ok()).map(u64::cast_signed)
    } else {
      let whole = whole.and_then(|whole| i64::try_from(whole).ok());
      whole.filter(|&whole| number::fits(whole, false, to))
    };
    match bits {
      Some(bits) => {
        self.push(Value::number(bits));
        Ok(())
      }
      None => self.does_not_fit(&value.to_string(), to),
    }
  }
}
