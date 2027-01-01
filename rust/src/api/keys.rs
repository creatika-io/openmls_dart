//! Signature key pair management for OpenMLS.
//!
//! Wraps `SignatureKeyPair` from `openmls_basic_credential`.
//! Security-critical — follows zeroization patterns.

use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::{crypto::OpenMlsCrypto, signatures::Signer, types::CryptoError};
use zeroize::Zeroize;

use super::types::{
    ciphersuite_to_native, require_executed_signature_scheme, require_length, MlsCiphersuite,
};

/// An opaque wrapper around an OpenMLS SignatureKeyPair.
pub struct MlsSignatureKeyPair {
    inner: SignatureKeyPair,
}

impl MlsSignatureKeyPair {
    pub(crate) fn from_native(kp: SignatureKeyPair) -> Self {
        Self { inner: kp }
    }

    pub(crate) fn native(&self) -> &SignatureKeyPair {
        &self.inner
    }

    /// Generate a new signature key pair for the given ciphersuite's signature scheme.
    #[flutter_rust_bridge::frb(sync)]
    pub fn generate(ciphersuite: MlsCiphersuite) -> Result<MlsSignatureKeyPair, String> {
        let cs = ciphersuite_to_native(&ciphersuite)?;
        let kp = SignatureKeyPair::new(cs.signature_algorithm())
            .map_err(|e| format!("Failed to generate signature key pair: {}", e))?;
        Ok(MlsSignatureKeyPair { inner: kp })
    }

    /// Reconstruct a key pair from raw private and public key bytes.
    ///
    /// # Security
    /// `privateKey` is moved (not copied) into the key pair.
    #[flutter_rust_bridge::frb(sync)]
    #[cfg(feature = "full-api")]
    pub fn from_raw(
        ciphersuite: MlsCiphersuite,
        private_key: Vec<u8>,
        public_key: Vec<u8>,
    ) -> Result<MlsSignatureKeyPair, String> {
        let cs = ciphersuite_to_native(&ciphersuite)?;
        let kp = SignatureKeyPair::from_raw(cs.signature_algorithm(), private_key, public_key);
        Ok(MlsSignatureKeyPair { inner: kp })
    }

    /// Returns the public key bytes.
    #[flutter_rust_bridge::frb(sync)]
    pub fn public_key(&self) -> Vec<u8> {
        self.inner.public().to_vec()
    }

    /// Returns the private key bytes.
    ///
    /// # Security
    /// The returned bytes contain private key material. The caller is responsible
    /// for securely zeroing these bytes when done.
    #[flutter_rust_bridge::frb(sync)]
    pub fn private_key(&self) -> Vec<u8> {
        self.inner.private().to_vec()
    }

    /// Returns the signature scheme as a u16.
    #[flutter_rust_bridge::frb(sync)]
    #[cfg(feature = "full-api")]
    pub fn signature_scheme(&self) -> u16 {
        self.inner.signature_scheme() as u16
    }

    /// Serialize the key pair to bytes for storage.
    ///
    /// The returned bytes contain the **public key and signature scheme only** —
    /// no private key material. To reconstruct a full key pair with private key,
    /// use `fromRaw()` with the original private key bytes.
    #[flutter_rust_bridge::frb(sync)]
    #[cfg(feature = "full-api")]
    pub fn serialize(&self) -> Result<Vec<u8>, String> {
        // The private key is left out on purpose: `serialize_signer` is the call
        // that writes it.
        serde_json::to_vec(&SerializableKeyPair {
            public: self.inner.public().to_vec(),
            scheme: self.inner.signature_scheme() as u16,
        })
        .map_err(|e| format!("Failed to serialize key pair: {}", e))
    }

    /// Deserialize a key pair from bytes (public key + scheme only).
    ///
    /// Note: This only restores the public key and scheme. To reconstruct
    /// a full key pair with private key, use `fromRaw()`.
    #[flutter_rust_bridge::frb(sync)]
    #[cfg(feature = "full-api")]
    pub fn deserialize_public(bytes: Vec<u8>) -> Result<MlsSignatureKeyPair, String> {
        let skp: SerializableKeyPair = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Failed to deserialize key pair: {}", where_it_stopped(&e)))?;
        let scheme = SignatureScheme::try_from(skp.scheme)
            .map_err(|_| format!("Invalid signature scheme: {}", skp.scheme))?;
        // Reconstruct with empty private key — only use for public key operations
        let kp = SignatureKeyPair::from_raw(scheme, Vec::new(), skp.public);
        Ok(MlsSignatureKeyPair { inner: kp })
    }
}

/// Helper for serde serialization of key pair fields.
#[derive(serde::Serialize, serde::Deserialize)]
struct SerializableKeyPair {
    public: Vec<u8>,
    scheme: u16,
}

/// Serializable signer data (private + public + scheme).
#[derive(serde::Serialize, serde::Deserialize, zeroize::Zeroize, zeroize::ZeroizeOnDrop)]
pub(crate) struct SerializableSigner {
    pub private: Vec<u8>,
    pub public: Vec<u8>,
    pub scheme: u16,
}

/// Serialize a `SignatureKeyPair` to JSON bytes including private key.
///
/// # Security
/// The returned bytes contain private key material.
#[flutter_rust_bridge::frb(sync)]
pub fn serialize_signer(
    ciphersuite: MlsCiphersuite,
    private_key: Vec<u8>,
    public_key: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let cs = ciphersuite_to_native(&ciphersuite)?;
    let signer = SerializableSigner {
        private: private_key,
        public: public_key,
        scheme: cs.signature_algorithm() as u16,
    };
    let result = serde_json::to_vec(&signer)
        .map_err(|e| format!("Failed to serialize signer: {}", e));
    drop(signer);
    result
}

const MLDSA44_PRIVATE_KEY_LENGTH: usize = 32;
const MLDSA44_PUBLIC_KEY_LENGTH: usize = 1312;
const MLDSA44_SIGNATURE_LENGTH: usize = 2420;

/// Signs `message` with ML-DSA-44 (FIPS 204) and returns the signature, 2,420
/// bytes.
///
/// `privateKey` is the 32-byte seed that `MlsSignatureKeyPair.privateKey`
/// returns on a suite that signs with ML-DSA-44. It is pure ML-DSA with an
/// empty context, deterministic: the same message gives the same signature.
///
/// # Security
/// The same key signs what a member sends in MLS, and there is no context to
/// tell the two apart. Let what you sign here begin with a label of your own:
/// MLS's begins with the length of a label that starts with `MLS 1.0 `.
#[flutter_rust_bridge::frb(sync)]
pub fn mldsa44_sign(private_key: Vec<u8>, message: Vec<u8>) -> Result<Vec<u8>, String> {
    let signer = SignatureKeyPair::from_raw(SignatureScheme::MLDSA44, private_key, Vec::new());
    require_length("Private key", signer.private(), MLDSA44_PRIVATE_KEY_LENGTH)?;
    signer.sign(&message).map_err(|e| format!("Failed to sign: {:?}", e))
}

/// Whether `signature` is the ML-DSA-44 signature of `message` by the key
/// behind `publicKey`, as `mldsa44Sign` makes it.
///
/// Fails when the public key is not 1,312 bytes long or the signature not
/// 2,420. Any other signature that does not fit is `false`.
#[flutter_rust_bridge::frb(sync)]
pub fn mldsa44_verify(
    public_key: Vec<u8>,
    message: Vec<u8>,
    signature: Vec<u8>,
) -> Result<bool, String> {
    require_length("Public key", &public_key, MLDSA44_PUBLIC_KEY_LENGTH)?;
    require_length("Signature", &signature, MLDSA44_SIGNATURE_LENGTH)?;
    match crate::CryptoBackend::new().verify_signature(
        SignatureScheme::MLDSA44,
        &message,
        &public_key,
        &signature,
    ) {
        Ok(()) => Ok(true),
        Err(CryptoError::InvalidSignature) => Ok(false),
        Err(e) => Err(format!("Failed to verify signature: {}", e)),
    }
}

/// Where the parser stopped, and nothing of what it read. `serde_json` quotes a
/// value it did not expect, and in a signer that value can be the private key:
/// one an application stored as text, for example. Error messages end up in logs.
fn where_it_stopped(error: &serde_json::Error) -> String {
    format!("unexpected content at line {}, column {}", error.line(), error.column())
}

/// Reconstruct a `SignatureKeyPair` from raw signer bytes (JSON-serialized).
/// Zeroizes the input bytes regardless of success or failure.
pub(crate) fn signer_from_bytes(mut signer_bytes: Vec<u8>) -> Result<SignatureKeyPair, String> {
    let result = serde_json::from_slice::<SerializableSigner>(&signer_bytes)
        .map_err(|e| format!("Failed to deserialize signer: {}", where_it_stopped(&e)));
    signer_bytes.zeroize(); // Always zeroize, even on error
    let mut skp = result?;
    let scheme = SignatureScheme::try_from(skp.scheme)
        .map_err(|_| format!("Invalid signature scheme: {}", skp.scheme))?;
    require_executed_signature_scheme(scheme)?;
    Ok(SignatureKeyPair::from_raw(
        scheme,
        std::mem::take(&mut skp.private),
        std::mem::take(&mut skp.public),
    ))
}

#[cfg(all(test, feature = "full-api"))]
mod tests {
    use super::*;

    /// What `serde_json` did not expect it quotes, and in signer bytes that can
    /// be the private key. It must not get into a message an application logs.
    #[test]
    fn unreadable_key_bytes_are_not_quoted_in_the_error() {
        const SECRET: &str = "VEhFLVBSSVZBVEUtS0VZ";
        let private = format!(r#"{{"private":"{SECRET}","public":[1],"scheme":2055}}"#);
        let public = format!(r#"{{"public":"{SECRET}","scheme":2055}}"#);
        let bare = format!(r#""{SECRET}""#);

        for error in [
            signer_from_bytes(private.into_bytes()).err(),
            signer_from_bytes(bare.clone().into_bytes()).err(),
            MlsSignatureKeyPair::deserialize_public(public.into_bytes()).err(),
            MlsSignatureKeyPair::deserialize_public(bare.into_bytes()).err(),
        ] {
            let error = error.expect("such bytes are refused");
            assert!(!error.contains(SECRET), "{error}");
            assert!(error.contains("line 1, column"), "{error}");
        }
    }
}

#[cfg(test)]
mod mldsa44_tests {
    use super::*;
    use crate::test_support::{go_bytes, go_text, tampered};

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::{wasm_bindgen_test as test, wasm_bindgen_test_configure};

    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_test_configure!(run_in_browser);

    fn private_key() -> Vec<u8> {
        go_bytes("/mldsa44/privateKey")
    }

    fn public_key() -> Vec<u8> {
        go_bytes("/mldsa44/publicKey")
    }

    fn message() -> Vec<u8> {
        go_text("/mldsa44/message").into_bytes()
    }

    fn signature() -> Vec<u8> {
        go_bytes("/mldsa44/signature")
    }

    /// Go verifies this signature too, so equal bytes prove both directions.
    #[test]
    fn a_signature_is_the_one_go_makes() {
        assert_eq!(mldsa44_sign(private_key(), message()), Ok(signature()));
        assert_eq!(mldsa44_verify(public_key(), message(), signature()), Ok(true));
    }

    #[test]
    fn the_key_pair_of_a_group_member_signs() {
        let keys = MlsSignatureKeyPair::generate(
            MlsCiphersuite::Mls128Mlkem768x25519Chacha20poly1305Sha384Mldsa44,
        )
        .expect("key pair");
        let signature = mldsa44_sign(keys.private_key(), message()).expect("signs");
        assert_eq!(signature.len(), 2420);
        assert_eq!(mldsa44_verify(keys.public_key(), message(), signature.clone()), Ok(true));
        assert_eq!(mldsa44_verify(public_key(), message(), signature), Ok(false), "another key");
    }

    #[test]
    fn a_signature_that_does_not_fit_is_false() {
        assert_eq!(mldsa44_verify(public_key(), b"another".to_vec(), signature()), Ok(false));
        assert_eq!(mldsa44_verify(tampered(public_key(), 1311), message(), signature()), Ok(false));
        for index in [0, 31, 32, 2335, 2336, 2419] {
            let changed = tampered(signature(), index);
            assert_eq!(mldsa44_verify(public_key(), message(), changed), Ok(false), "{index}");
        }
        for filler in [0x00, 0xff] {
            assert_eq!(mldsa44_verify(public_key(), message(), vec![filler; 2420]), Ok(false));
        }
    }

    #[test]
    fn every_input_of_another_length_is_refused() {
        for length in [0, 31, 33, 64] {
            assert_eq!(
                mldsa44_sign(vec![1; length], message()),
                Err(format!("Private key must be 32 bytes, got {length}"))
            );
        }
        for length in [0, 32, 1311, 1313] {
            assert_eq!(
                mldsa44_verify(vec![1; length], message(), signature()),
                Err(format!("Public key must be 1312 bytes, got {length}"))
            );
        }
        for length in [0, 64, 2419, 2421] {
            assert_eq!(
                mldsa44_verify(public_key(), message(), vec![1; length]),
                Err(format!("Signature must be 2420 bytes, got {length}"))
            );
        }
    }
}
