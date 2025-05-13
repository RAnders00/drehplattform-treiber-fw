use core::fmt::{self, Display, Write};
use heapless::String;

/// A newtype wrapper around `f32` that formats the number as a fixed-width,
/// space-padded, right-aligned string with two decimal places.
///
/// The output:
/// - Is always exactly `N` characters wide (compile-time constant).
/// - Shows two decimal places (e.g., `12.00`).
/// - Places a minus sign at the beginning for negative numbers.
/// - Uses a space in place of the minus sign for positive numbers.
/// - Pads with spaces **between** the sign and the digits to meet the width.
///
/// # Example (with `N = 7`)
///
/// ```rust
/// use heapless::String;
/// use core::fmt::Write;
///
/// let val = -1.0;
/// let mut s: String<7> = String::new();
/// write!(&mut s, "{}", PaddedF32::<7>(val)).unwrap();
/// assert_eq!(s.as_str(), "-  1.00");
/// ```
#[repr(transparent)]
pub struct PaddedF32<const N: usize>(pub f32);

impl<const N: usize> Display for PaddedF32<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let val = self.0;
        let sign = if val.is_sign_negative() { '-' } else { ' ' };
        let abs_val = val.abs();

        // Format abs value with 2 decimal places into buffer
        let mut buf: String<N> = String::new();
        write!(&mut buf, "{:.2}", abs_val).map_err(|_| fmt::Error)?;

        // Compute padding: total width (N) - 1 for sign - digits
        let pad_len = N.checked_sub(1 + buf.len()).ok_or(fmt::Error)?;

        f.write_char(sign)?;
        for _ in 0..pad_len {
            f.write_char(' ')?;
        }
        f.write_str(&buf)
    }
}
