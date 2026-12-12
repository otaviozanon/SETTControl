//! PawnIO transport: request encoding plus the `Executor` seam used by every module driver.

#[cfg(windows)]
mod device;
#[cfg(windows)]
pub use device::{AMD17_MODULE, INTEL_MSR_MODULE, LPCIO_MODULE, PawnIo};

use crate::error::HwError;

/// Bytes reserved for the function name at the start of every execute request.
pub const FN_NAME_LEN: usize = 32;

/// Runs a function exported by a loaded PawnIO module.
pub trait Executor {
    /// Returns exactly `out_len` values or an error.
    fn exec(&mut self, func: &str, args: &[u64], out_len: usize) -> Result<Vec<u64>, HwError>;
}

/// Name (NUL-padded to 32 bytes) followed by each argument as little-endian `u64`.
pub fn encode_input(func: &str, args: &[u64]) -> Result<Vec<u8>, HwError> {
    if !func.is_ascii() || func.len() >= FN_NAME_LEN {
        return Err(HwError::BadFunctionName(func.to_owned()));
    }
    let mut buf = vec![0u8; FN_NAME_LEN + args.len() * 8];
    buf[..func.len()].copy_from_slice(func.as_bytes());
    for (i, arg) in args.iter().enumerate() {
        let at = FN_NAME_LEN + i * 8;
        buf[at..at + 8].copy_from_slice(&arg.to_le_bytes());
    }
    Ok(buf)
}

/// Reads `expected` little-endian `u64` values from the bytes the driver returned.
pub fn decode_output(func: &str, bytes: &[u8], expected: usize) -> Result<Vec<u64>, HwError> {
    let got = bytes.len() / 8;
    if got < expected {
        return Err(HwError::ShortOutput {
            func: func.to_owned(),
            expected,
            got,
        });
    }
    let (chunks, _) = bytes[..expected * 8].as_chunks::<8>();
    Ok(chunks.iter().map(|c| u64::from_le_bytes(*c)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_name_then_little_endian_args() {
        let buf = encode_input("ioctl_pio_outb", &[0x2E, 0x87]).unwrap();
        assert_eq!(buf.len(), FN_NAME_LEN + 16);
        assert_eq!(&buf[..14], b"ioctl_pio_outb");
        assert!(buf[14..FN_NAME_LEN].iter().all(|&b| b == 0));
        assert_eq!(&buf[32..40], &0x2Eu64.to_le_bytes());
        assert_eq!(&buf[40..48], &0x87u64.to_le_bytes());
    }

    #[test]
    fn no_args_is_just_the_name_block() {
        assert_eq!(
            encode_input("ioctl_find_bars", &[]).unwrap().len(),
            FN_NAME_LEN
        );
    }

    #[test]
    fn rejects_name_that_fills_the_block() {
        let name = "a".repeat(FN_NAME_LEN);
        assert_eq!(
            encode_input(&name, &[]),
            Err(HwError::BadFunctionName(name.clone()))
        );
    }

    #[test]
    fn rejects_non_ascii_name() {
        assert_eq!(
            encode_input("leitura_ç", &[]),
            Err(HwError::BadFunctionName("leitura_ç".into()))
        );
    }

    #[test]
    fn decodes_little_endian_values() {
        let mut bytes = Vec::new();
        bytes.extend(7u64.to_le_bytes());
        bytes.extend(0xD42Bu64.to_le_bytes());
        assert_eq!(decode_output("f", &bytes, 2).unwrap(), vec![7, 0xD42B]);
    }

    #[test]
    fn short_output_is_an_error() {
        let err = decode_output("f", &[0u8; 8], 2).unwrap_err();
        assert_eq!(
            err,
            HwError::ShortOutput {
                func: "f".into(),
                expected: 2,
                got: 1
            }
        );
    }
}
