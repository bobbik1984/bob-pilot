//! Only verify the organization's signature. No private keys or key generation.
use std::ptr::{null, null_mut};
use windows_sys::Win32::Security::Cryptography::*;

struct Algorithm(BCRYPT_ALG_HANDLE);
impl Algorithm {
    fn open(name: *const u16) -> Option<Self> {
        let mut h = null_mut();
        (unsafe { BCryptOpenAlgorithmProvider(&mut h, name, null(), 0) } >= 0).then(|| Self(h))
    }
}
impl Drop for Algorithm {
    fn drop(&mut self) {
        unsafe {
            BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}
pub(super) fn random_id() -> Option<String> {
    let mut bytes = [0; 16];
    (unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } >= 0)
        .then(|| hex(&bytes))
}
pub(super) fn hex(b: &[u8]) -> String {
    b.iter().map(|n| format!("{n:02x}")).collect()
}
pub(super) fn digest(data: &[u8]) -> Option<[u8; 32]> {
    let alg = Algorithm::open(BCRYPT_SHA256_ALGORITHM)?;
    let mut out = [0; 32];
    (unsafe {
        BCryptHash(
            alg.0,
            null(),
            0,
            data.as_ptr(),
            data.len().try_into().ok()?,
            out.as_mut_ptr(),
            32,
        )
    } >= 0)
        .then_some(out)
}
pub(super) struct PublicKey {
    key: BCRYPT_KEY_HANDLE,
    _alg: Algorithm,
}
impl Drop for PublicKey {
    fn drop(&mut self) {
        unsafe {
            BCryptDestroyKey(self.key);
        }
    }
}
impl PublicKey {
    pub(super) fn import(xy: &[u8]) -> Option<Self> {
        if xy.len() != 64 {
            return None;
        }
        let alg = Algorithm::open(BCRYPT_ECDSA_P256_ALGORITHM)?;
        let mut blob = [0; 72];
        blob[..4].copy_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
        blob[4..8].copy_from_slice(&32u32.to_le_bytes());
        blob[8..].copy_from_slice(xy);
        let mut h = null_mut();
        (unsafe {
            BCryptImportKeyPair(
                alg.0,
                null_mut(),
                BCRYPT_ECCPUBLIC_BLOB,
                &mut h,
                blob.as_ptr(),
                72,
                0,
            )
        } >= 0)
            .then(|| Self { key: h, _alg: alg })
    }
    pub(super) fn verifies(&self, data: &[u8], signature: &[u8]) -> bool {
        if signature.len() != 64 {
            return false;
        }
        let Some(hash) = digest(data) else {
            return false;
        };
        unsafe {
            BCryptVerifySignature(
                self.key,
                null(),
                hash.as_ptr(),
                32,
                signature.as_ptr(),
                64,
                0,
            ) >= 0
        }
    }
}
