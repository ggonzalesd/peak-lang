//! Calls functions of C that only a running program knows. What the program
//! declares has to be true: nobody can check it, and a wrong type can end or
//! damage the process.

use std::ffi::{CStr, CString, c_void};
use std::fs::File;
use std::io::{Error, Write};
use std::sync::{Mutex, PoisonError};

/// Registers of Linux for numbers and for floats, in x64 and arm64. The rest
/// of the numbers go on the stack.
pub const MAX_NUMBERS: usize = 12;
pub const MAX_REALS: usize = 8;

/// A function of a library that stays open until the process ends.
#[derive(Clone, Copy, Debug)]
pub struct Function(usize);

/// What a function takes. Each one lives until the call ends.
#[derive(Debug)]
pub enum Argument<'a> {
  Number(u64),
  Double(f64),
  Single(f32),
  Text(&'a CStr),
  Bytes(&'a mut [u8]),
  /// Where the function leaves a value.
  Out(&'a mut u64),
}

/// The registers of a result: who called knows which one has it.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
  Number,
  Real,
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
mod system {
  #![expect(unsafe_code, reason = "only the C library opens another one")]
  use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
  use std::fs::File;
  use std::io::Error;
  use std::os::fd::{AsRawFd, FromRawFd};

  const NOW: c_int = 2;
  /// A program that this one starts does not get the file.
  const CLOSE_ON_EXEC: c_uint = 1;

  unsafe extern "C" {
    fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
    fn memfd_create(name: *const c_char, flags: c_uint) -> c_int;
  }

  /// A file that no folder has.
  pub(super) fn memory_file() -> Result<File, Error> {
    // SAFETY: the name ends in zero, and nobody else has the number that it gives.
    unsafe {
      let number = memfd_create(c"peak-library".as_ptr(), CLOSE_ON_EXEC);
      if number < 0 { Err(Error::last_os_error()) } else { Ok(File::from_raw_fd(number)) }
    }
  }

  pub(super) fn path(file: &File) -> String {
    format!("/proc/self/fd/{}", file.as_raw_fd())
  }

  fn reason() -> String {
    // SAFETY: it gives null or a text that stays until the next call in this thread.
    unsafe {
      let text = dlerror();
      if text.is_null() { "unknown reason".to_owned() } else { CStr::from_ptr(text).to_string_lossy().into() }
    }
  }

  pub(super) fn find(library: &CStr, name: &CStr) -> Result<*mut c_void, String> {
    // SAFETY: both texts end in zero, and opening a library again gives the same one. What runs
    // while it opens is the code that the program asked for.
    unsafe {
      let library = dlopen(library.as_ptr(), NOW);
      if library.is_null() {
        return Err(reason());
      }
      let function = dlsym(library, name.as_ptr());
      if function.is_null() { Err(reason()) } else { Ok(function) }
    }
  }
}

#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
mod system {
  use std::ffi::{CStr, c_void};
  use std::fs::File;
  use std::io::{Error, ErrorKind};

  pub(super) fn memory_file() -> Result<File, Error> {
    Err(ErrorKind::Unsupported.into())
  }

  pub(super) fn path(_: &File) -> String {
    String::new()
  }

  pub(super) fn find(_: &CStr, _: &CStr) -> Result<*mut c_void, String> {
    Err("Peak only uses libraries of C on Linux".to_owned())
  }
}

/// The files in memory of the libraries that an executable carries, by name.
/// They stay open, because their path only works while they are.
static PROVIDED: Mutex<Vec<(String, File)>> = Mutex::new(Vec::new());

/// From now on this name is the library with these bytes.
pub fn provide(name: &str, bytes: &[u8]) -> Result<(), Error> {
  let mut file = system::memory_file()?;
  file.write_all(bytes)?;
  PROVIDED.lock().unwrap_or_else(PoisonError::into_inner).push((name.to_owned(), file));
  Ok(())
}

fn path_of(name: &str) -> String {
  let provided = PROVIDED.lock().unwrap_or_else(PoisonError::into_inner);
  match provided.iter().find(|(known, _)| known == name) {
    Some((_, file)) => system::path(file),
    None => name.to_owned(),
  }
}

impl Function {
  /// Opens the library, if it is not open, and looks for the function.
  pub fn find(library: &str, name: &str) -> Result<Self, String> {
    let text = |text: &str| CString::new(text).map_err(|_| "a name has a zero byte".to_owned());
    system::find(&text(&path_of(library))?, &text(name)?).map(|found| Self(found as usize))
  }

  /// `None` if it takes too many values.
  pub fn call(self, arguments: &mut [Argument<'_>], result: Kind) -> Option<u64> {
    #![expect(unsafe_code, reason = "the function is of C")]
    // With `...` both kinds of registers are ready whatever the order is, and a function without it
    // finds each value in the same place.
    type Number = unsafe extern "C" fn(u64, ...) -> u64;
    type Real = unsafe extern "C" fn(u64, ...) -> f64;
    let mut numbers = [0_u64; MAX_NUMBERS];
    let mut reals = [0_f64; MAX_REALS];
    let (mut next, mut next_real) = (0, 0);
    for argument in arguments {
      let number = match argument {
        Argument::Double(_) | Argument::Single(_) => {
          let value = match argument {
            Argument::Single(value) => f64::from_bits(u64::from(value.to_bits())),
            Argument::Double(value) => *value,
            _ => 0.0,
          };
          *reals.get_mut(next_real)? = value;
          next_real += 1;
          continue;
        }
        Argument::Number(value) => *value,
        Argument::Text(text) => text.as_ptr() as u64,
        Argument::Bytes(bytes) => bytes.as_mut_ptr() as u64,
        Argument::Out(value) => std::ptr::from_mut::<u64>(value) as u64,
      };
      *numbers.get_mut(next)? = number;
      next += 1;
    }
    let [a, b, c, d, e, f, g, h, i, j, k, l] = numbers;
    let [r, s, t, u, v, w, x, y] = reals;
    let address = self.0 as *const c_void;
    // SAFETY: `find` gave the address of a function that is never closed, and what the arguments
    // point to lives until here. That the function takes these values is what the program declared.
    unsafe {
      Some(match result {
        Kind::Number => {
          let call = std::mem::transmute::<*const c_void, Number>(address);
          call(a, b, c, d, e, f, g, h, i, j, k, l, r, s, t, u, v, w, x, y)
        }
        Kind::Real => {
          let call = std::mem::transmute::<*const c_void, Real>(address);
          call(a, b, c, d, e, f, g, h, i, j, k, l, r, s, t, u, v, w, x, y).to_bits()
        }
      })
    }
  }
}

/// A copy of a text of C, or `None` if the address is null.
pub fn copy_text(address: u64) -> Option<Vec<u8>> {
  #![expect(unsafe_code, reason = "the text is of C")]
  if address == 0 {
    return None;
  }
  // SAFETY: a function that the program declared with a text as its result gave this address.
  let text = unsafe { CStr::from_ptr(address as *const std::ffi::c_char) };
  Some(text.to_bytes().to_vec())
}

#[cfg(all(test, target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
mod tests {
  use super::{Argument, Function, Kind, copy_text};

  #[test]
  fn numbers_texts_and_outs() {
    let length = Function::find("libc.so.6", "strlen").unwrap();
    assert_eq!(length.call(&mut [Argument::Text(c"hello")], Kind::Number), Some(5));
    let power = Function::find("libm.so.6", "pow").unwrap();
    let bits = power.call(&mut [Argument::Double(2.0), Argument::Double(10.0)], Kind::Real).unwrap();
    assert_eq!(f64::from_bits(bits), 1024.0);
    let root = Function::find("libm.so.6", "sqrtf").unwrap();
    let bits = root.call(&mut [Argument::Single(9.0)], Kind::Real).unwrap();
    assert_eq!(f32::from_bits(bits as u32), 3.0);
    let mut exponent = 0;
    let parts = Function::find("libm.so.6", "frexp").unwrap();
    let mut arguments = [Argument::Double(8.0), Argument::Out(&mut exponent)];
    assert_eq!(f64::from_bits(parts.call(&mut arguments, Kind::Real).unwrap()), 0.5);
    assert_eq!(exponent, 4);
  }

  #[test]
  fn more_numbers_than_registers() {
    let print = Function::find("libc.so.6", "snprintf").unwrap();
    let mut room = [0_u8; 64];
    let mut arguments = vec![Argument::Bytes(&mut room), Argument::Number(64)];
    arguments.push(Argument::Text(c"%d %d %d %d %d %d %d %d %.1f"));
    arguments.extend((1..=8).map(Argument::Number));
    arguments.push(Argument::Double(0.5));
    assert_eq!(print.call(&mut arguments, Kind::Number), Some(19));
    drop(arguments);
    assert!(room.starts_with(b"1 2 3 4 5 6 7 8 0.5\0"));
  }

  #[test]
  fn what_is_missing() {
    assert!(Function::find("libnone.so.1", "a").unwrap_err().contains("libnone.so.1"));
    assert!(Function::find("libc.so.6", "no_such_function").unwrap_err().contains("no_such_function"));
    let any = Function::find("libc.so.6", "strlen").unwrap();
    let mut many: Vec<_> = (0..13).map(Argument::Number).collect();
    assert_eq!(any.call(&mut many, Kind::Number), None);
    assert_eq!(copy_text(0), None);
  }
}
