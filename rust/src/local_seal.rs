//! Windows current-user DPAPI, with UI disabled and no plaintext fallback.
use std::ptr;
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

pub(crate) fn transform(bytes: &mut [u8], encrypt: bool) -> Result<Vec<u8>, ()> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| ())?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let none = ptr::null();
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                none,
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                none,
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(());
        }
        let data = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let v = data.to_vec();
        data.fill(0);
        LocalFree(out.pbData.cast());
        Ok(v)
    }
}
