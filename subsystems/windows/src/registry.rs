//! Zero-alloc (`#![no_std]`) Win32 Registry serializer/parser and handle helper
//! for `advapi32.dll`, backed persistently by `/c/Windows/System32/config/system.reg`.
//!
//! All storage management lives on the `SyscallHost` side (which has `alloc` + VFS),
//! while this module owns the `HKEY` decoding, path canonicalization, and `LSTATUS` constants.

pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_FILE_NOT_FOUND: u32 = 2;
pub const ERROR_INVALID_HANDLE: u32 = 6;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_MORE_DATA: u32 = 234;

pub const REG_CREATED_NEW_KEY: u32 = 1;
pub const REG_OPENED_EXISTING_KEY: u32 = 2;

/// Decodes a predefined Win32 root `HKEY` (`0x8000_0000..=0x8000_0003`, either
/// zero-extended or sign-extended to 64-bit `ULONG_PTR`) into its canonical hive prefix.
pub fn predefined_root_prefix(hkey: u64) -> Option<&'static str> {
    let hi = hkey >> 32;
    if hi != 0 && hi != 0xFFFF_FFFF {
        return None;
    }
    match hkey as u32 {
        0x8000_0000 => Some("HKCR"),
        0x8000_0001 => Some("HKCU"),
        0x8000_0002 => Some("HKLM"),
        0x8000_0003 => Some("HKU"),
        _ => None,
    }
}

/// Normalizes `<base_key>\\<subkey>` into `out` (`/` converted to `\\`, duplicate
/// and trailing backslashes collapsed). Returns normalized byte length.
pub fn join_registry_path(base: &str, subkey: &str, out: &mut [u8]) -> Option<usize> {
    let mut len = 0usize;
    for &b in base.as_bytes() {
        if len >= out.len() {
            return None;
        }
        out[len] = if b == b'/' { b'\\' } else { b };
        len += 1;
    }

    let trimmed = subkey.trim_matches(|c| c == '\\' || c == '/');
    if trimmed.is_empty() {
        return Some(len);
    }

    if len > 0 && out[len - 1] != b'\\' {
        if len >= out.len() {
            return None;
        }
        out[len] = b'\\';
        len += 1;
    }

    let mut prev_sep = false;
    for &b in trimmed.as_bytes() {
        let ch = if b == b'/' { b'\\' } else { b };
        if ch == b'\\' {
            if prev_sep {
                continue;
            }
            prev_sep = true;
        } else {
            prev_sep = false;
        }
        if len >= out.len() {
            return None;
        }
        out[len] = ch;
        len += 1;
    }
    while len > 0 && out[len - 1] == b'\\' {
        len -= 1;
    }
    Some(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_sign_extended_and_zero_extended_hkeys() {
        assert_eq!(predefined_root_prefix(0x8000_0002), Some("HKLM"));
        assert_eq!(predefined_root_prefix(0xFFFF_FFFF_8000_0002), Some("HKLM"));
        assert_eq!(predefined_root_prefix(0xFFFF_FFFF_8000_0001), Some("HKCU"));
        assert_eq!(predefined_root_prefix(0x4000_0001), None);
    }

    #[test]
    fn normalizes_registry_subkeys() {
        let mut buf = [0u8; 128];
        let n = join_registry_path("HKLM", "\\Software//Roket\\Runtime\\", &mut buf).unwrap();
        assert_eq!(&buf[..n], b"HKLM\\Software\\Roket\\Runtime");
    }
}
