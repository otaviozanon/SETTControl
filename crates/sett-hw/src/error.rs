//! Errors shared by every hardware backend.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HwError {
    /// PawnIO function names must be ASCII and shorter than 32 bytes.
    BadFunctionName(String),
    ShortOutput {
        func: String,
        expected: usize,
        got: usize,
    },
    Exec {
        func: String,
        code: u32,
    },
    Win32 {
        op: &'static str,
        code: u32,
    },
    Timeout(&'static str),
    Unsupported(String),
}

impl fmt::Display for HwError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HwError::BadFunctionName(name) => write!(f, "invalid PawnIO function name {name:?}"),
            HwError::ShortOutput {
                func,
                expected,
                got,
            } => {
                write!(f, "{func}: expected {expected} values, got {got}")
            }
            HwError::Exec { func, code } => write!(f, "PawnIO {func} failed (Win32 error {code})"),
            HwError::Win32 { op, code } => {
                write!(f, "{op} failed (Win32 error {code})")?;
                match code {
                    2 => write!(f, "; is PawnIO installed?"),
                    5 => write!(f, "; run as administrator"),
                    _ => Ok(()),
                }
            }
            HwError::Timeout(what) => write!(f, "timed out waiting for {what}"),
            HwError::Unsupported(what) => write!(f, "{what} is not supported"),
        }
    }
}

impl std::error::Error for HwError {}
