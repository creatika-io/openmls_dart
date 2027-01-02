//! Wraps a 32-byte key for the holder of another key.
//!
//! HPKE (RFC 9180) in base mode, single shot, with the post-quantum hybrid KEM
//! `MLKEM768-X25519` (0x647a), HKDF-SHA384 and AES-256-GCM. No ciphersuite of
//! MLS is involved, so it runs on RustCrypto in every build, past the suites
//! the crypto backend of the build accepts.

use openmls_rust_crypto::RustCrypto;
use openmls_traits::{
    crypto::OpenMlsCrypto,
    types::{HpkeAeadType, HpkeCiphertext, HpkeConfig, HpkeKdfType, HpkeKemType, HpkeKeyPair},
};
use zeroize::Zeroizing;

use super::types::require_length;

const SEED_LENGTH: usize = 32;
const PUBLIC_KEY_LENGTH: usize = 1216;
const ENCAPSULATED_KEY_LENGTH: usize = 1120;
const KEY_LENGTH: usize = 32;
const AEAD_TAG_LENGTH: usize = 16;
const WRAPPED_KEY_LENGTH: usize = ENCAPSULATED_KEY_LENGTH + KEY_LENGTH + AEAD_TAG_LENGTH;

fn hpke_config() -> HpkeConfig {
    HpkeConfig(HpkeKemType::XWingKemDraft6, HpkeKdfType::HkdfSha384, HpkeAeadType::AesGcm256)
}

fn key_pair_from_seed(crypto: &RustCrypto, seed: Vec<u8>) -> Result<HpkeKeyPair, String> {
    let seed = Zeroizing::new(seed);
    require_length("Seed", &seed, SEED_LENGTH)?;
    crypto
        .derive_hpke_keypair(hpke_config(), &seed)
        .map_err(|e| format!("Failed to derive key pair: {}", e))
}

/// Returns the public key, 1,216 bytes, that `wrapKey` wraps for and whose
/// wraps `unwrapKey` opens with the same `seed`.
///
/// The seed is 32 bytes from a cryptographic random source and is the private
/// key: keep it secret, and zero your copy when done. The key pair is the one
/// HPKE's `DeriveKeyPair` derives from it (draft-ietf-hpke-pq).
#[flutter_rust_bridge::frb(sync)]
pub fn key_wrap_public_key(seed: Vec<u8>) -> Result<Vec<u8>, String> {
    Ok(key_pair_from_seed(&RustCrypto::default(), seed)?.public)
}

/// Wraps a 32-byte key so that only the seed behind `recipientPublicKey`
/// opens it, and only for the same `purpose`.
///
/// Returns exactly 1,168 bytes, other ones on every call: the encapsulated key
/// (1,120 bytes), then the encrypted key with its tag. The construction is
/// HPKE (RFC 9180) in base mode with `MLKEM768-X25519` (0x647a), HKDF-SHA384
/// and AES-256-GCM; `purpose` is its `info`, in UTF-8.
///
/// A wrap does not say who made it: anyone with the public key can.
#[flutter_rust_bridge::frb(sync)]
pub fn wrap_key(
    recipient_public_key: Vec<u8>,
    purpose: String,
    key: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let key = Zeroizing::new(key);
    require_length("Recipient public key", &recipient_public_key, PUBLIC_KEY_LENGTH)?;
    require_length("Key", &key, KEY_LENGTH)?;
    let sealed = RustCrypto::default()
        .hpke_seal(hpke_config(), &recipient_public_key, purpose.as_bytes(), &[], &key)
        .map_err(|e| format!("Failed to wrap key: {}", e))?;
    Ok([sealed.kem_output.as_slice(), sealed.ciphertext.as_slice()].concat())
}

/// Opens what `wrapKey` returned, with the seed of the public key it was
/// wrapped for, and returns the 32-byte key.
///
/// Fails with one and the same error for another seed, another `purpose` and a
/// changed wrap.
///
/// # Security
/// The returned bytes are key material. The caller is responsible for securely
/// zeroing them when done.
#[flutter_rust_bridge::frb(sync)]
pub fn unwrap_key(
    seed: Vec<u8>,
    purpose: String,
    wrapped_key: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let crypto = RustCrypto::default();
    let key_pair = key_pair_from_seed(&crypto, seed)?;
    require_length("Wrapped key", &wrapped_key, WRAPPED_KEY_LENGTH)?;
    let (encapsulated_key, ciphertext) = wrapped_key.split_at(ENCAPSULATED_KEY_LENGTH);
    let sealed = HpkeCiphertext {
        kem_output: encapsulated_key.into(),
        ciphertext: ciphertext.into(),
    };
    crypto
        .hpke_open(hpke_config(), &sealed, &key_pair.private, purpose.as_bytes(), &[])
        .map_err(|e| format!("Failed to unwrap key: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{go_bytes, go_text, tampered};

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::{wasm_bindgen_test as test, wasm_bindgen_test_configure};

    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_test_configure!(run_in_browser);

    fn seed() -> Vec<u8> {
        go_bytes("/keyWrap/seed")
    }

    fn public_key() -> Vec<u8> {
        go_bytes("/keyWrap/publicKey")
    }

    fn purpose() -> String {
        go_text("/keyWrap/purpose")
    }

    fn key() -> Vec<u8> {
        go_bytes("/keyWrap/key")
    }

    fn wrapped_by_go() -> Vec<u8> {
        go_bytes("/keyWrap/wrappedByGo")
    }

    const DOES_NOT_OPEN: &str = "Failed to unwrap key: HpkeDecryptionError";

    #[test]
    fn the_public_key_of_a_seed_is_the_one_go_derives() {
        assert_eq!(key_wrap_public_key(seed()), Ok(public_key()));
    }

    #[test]
    fn a_wrap_go_made_opens() {
        assert_eq!(unwrap_key(seed(), purpose(), wrapped_by_go()), Ok(key()));
    }

    #[test]
    fn a_wrap_is_1168_bytes_and_new_every_time() {
        let wrap = || wrap_key(public_key(), purpose(), key()).expect("wraps");
        let (first, second) = (wrap(), wrap());
        assert_eq!(first.len(), 1168);
        assert_ne!(first, second);
        for wrapped in [first, second] {
            assert_eq!(unwrap_key(seed(), purpose(), wrapped), Ok(key()));
        }
    }

    #[test]
    fn a_wrap_opens_for_its_own_purpose_alone() {
        for wrapped in [wrapped_by_go(), wrap_key(public_key(), purpose(), key()).expect("wraps")] {
            for other in ["", "creatika/v4/file-ke", "creatika/v4/archive-key"] {
                let refused = unwrap_key(seed(), other.to_string(), wrapped.clone());
                assert_eq!(refused, Err(DOES_NOT_OPEN.to_string()), "{other}");
            }
        }
    }

    #[test]
    fn a_wrap_opens_for_its_own_seed_alone() {
        let refused = unwrap_key(tampered(seed(), 31), purpose(), wrapped_by_go());
        assert_eq!(refused, Err(DOES_NOT_OPEN.to_string()));
    }

    #[test]
    fn a_changed_wrap_does_not_open() {
        const LAST_OF_ML_KEM: usize = 1087;
        for index in [0, LAST_OF_ML_KEM, LAST_OF_ML_KEM + 1, 1120, 1151, 1152, 1167] {
            let refused = unwrap_key(seed(), purpose(), tampered(wrapped_by_go(), index));
            assert_eq!(refused, Err(DOES_NOT_OPEN.to_string()), "byte {index}");
        }
    }

    #[test]
    fn a_public_key_that_encodes_none_is_refused() {
        let refused = wrap_key(vec![0xff; PUBLIC_KEY_LENGTH], purpose(), key());
        assert!(refused.expect_err("no ML-KEM key").contains("Failed to wrap key"));
    }

    #[test]
    fn every_input_of_another_length_is_refused() {
        for length in [0, 31, 33] {
            let wrong = || vec![1; length];
            let seed_error = Err(format!("Seed must be 32 bytes, got {length}"));
            assert_eq!(key_wrap_public_key(wrong()), seed_error);
            assert_eq!(unwrap_key(wrong(), purpose(), wrapped_by_go()), seed_error);
            assert_eq!(
                wrap_key(public_key(), purpose(), wrong()),
                Err(format!("Key must be 32 bytes, got {length}"))
            );
        }
        for length in [0, 32, 1215, 1217] {
            assert_eq!(
                wrap_key(vec![1; length], purpose(), key()),
                Err(format!("Recipient public key must be 1216 bytes, got {length}"))
            );
        }
        for length in [0, 1120, 1167, 1169] {
            assert_eq!(
                unwrap_key(seed(), purpose(), vec![1; length]),
                Err(format!("Wrapped key must be 1168 bytes, got {length}"))
            );
        }
    }
}
