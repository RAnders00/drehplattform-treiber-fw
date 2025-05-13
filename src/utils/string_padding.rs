use heapless::String;

/// Add spaces to the right side (end) of `str` to make it at least `to_length` long.
/// Does nothing if `str` is already at least `to_length` long.
///
/// Returns an error if `str` does not have the capacity to be padded to `to_length`.
pub fn pad_spaces_right<const N: usize>(str: &mut String<N>, to_length: usize) -> Result<(), ()> {
    let spaces_to_add = usize::saturating_sub(to_length, str.len());
    for _ in 0..spaces_to_add {
        str.push(' ')?;
    }
    Ok(())
}

/// Add spaces to the left side (start) of `str` to make it as long as its capacity (`N`).
/// Does nothing if `str` is already at length `N`.
pub fn pad_spaces_left<const N: usize>(str: &mut String<N>) {
    let str_len = str.len();
    let spaces_to_add = usize::saturating_sub(N, str_len);

    // SAFETY: The invariant we must uphold is that the string contains
    // valid UTF-8. Because we are only moving the existing string, and adding
    // simple spaces at the start, we cannot introduce invalid byte sequences.
    let str_bytes = unsafe { str.as_bytes_mut() };
    str_bytes.copy_within(0..str_len, spaces_to_add);
    str_bytes[0..spaces_to_add].fill(' ' as u8);
}
