//! Crypto backend of a build without `all-ciphersuites`: RustCrypto, accepting
//! only the two ciphersuites the creatika app uses, 0x0001 and 0x0020.
//!
//! Every accepted call reaches RustCrypto with one of their own algorithms as a
//! constant rather than the caller's value, so link-time optimisation can drop
//! code neither suite uses. That is verifying with ML-DSA-65 and -87. What
//! hpke-rs and openmls_basic_credential link whatever the suite stays: K-256,
//! P-256, P-384, ML-KEM-1024, and signing with ML-DSA-65 and -87.

use openmls::prelude::tls_codec::SecretVLBytes;
use openmls_rust_crypto::{RandError, RustCrypto};
use openmls_traits::{
    crypto::OpenMlsCrypto,
    random::OpenMlsRand,
    types::{
        AeadType, Ciphersuite, CryptoError, ExporterSecret, HashType, HpkeCiphertext, HpkeConfig,
        HpkeKeyPair, KemOutput, SignatureScheme,
    },
};

// To drop 0x0001, take it out here, and its algorithm, the first, out of each
// `match` below: a test compares the two.
pub(crate) const EXECUTED_CIPHERSUITES: [Ciphersuite; 2] = [
    Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519,
    Ciphersuite::MLS_128_MLKEM768X25519_CHACHA20POLY1305_SHA384_MLDSA44,
];

#[derive(Default)]
pub struct DefaultCiphersuitesCrypto {
    rust: RustCrypto,
}

impl DefaultCiphersuitesCrypto {
    pub fn new() -> Self {
        Self::default()
    }
}

// Literals, not `ciphersuite.hash_algorithm()` and friends: the optimiser does
// not fold those calls, and the code of the other algorithms stays.
fn executed_hash(requested: HashType) -> Result<HashType, CryptoError> {
    match requested {
        HashType::Sha2_256 => Ok(HashType::Sha2_256),
        HashType::Sha2_384 => Ok(HashType::Sha2_384),
        _ => Err(CryptoError::UnsupportedHashAlgorithm),
    }
}

fn executed_aead(requested: AeadType) -> Result<AeadType, CryptoError> {
    match requested {
        AeadType::Aes128Gcm => Ok(AeadType::Aes128Gcm),
        AeadType::ChaCha20Poly1305 => Ok(AeadType::ChaCha20Poly1305),
        _ => Err(CryptoError::UnsupportedAeadAlgorithm),
    }
}

fn executed_signature_scheme(requested: SignatureScheme) -> Result<SignatureScheme, CryptoError> {
    match requested {
        SignatureScheme::ED25519 => Ok(SignatureScheme::ED25519),
        SignatureScheme::MLDSA44 => Ok(SignatureScheme::MLDSA44),
        _ => Err(CryptoError::UnsupportedSignatureScheme),
    }
}

fn executed_hpke_config(requested: HpkeConfig) -> Result<HpkeConfig, CryptoError> {
    EXECUTED_CIPHERSUITES
        .map(|suite| suite.hpke_config())
        .into_iter()
        .find(|executed| {
            requested.0 == executed.0 && requested.1 == executed.1 && requested.2 == executed.2
        })
        .ok_or(CryptoError::UnsupportedCiphersuite)
}

impl OpenMlsCrypto for DefaultCiphersuitesCrypto {
    fn supports(&self, ciphersuite: Ciphersuite) -> Result<(), CryptoError> {
        if EXECUTED_CIPHERSUITES.contains(&ciphersuite) {
            Ok(())
        } else {
            Err(CryptoError::UnsupportedCiphersuite)
        }
    }

    fn supported_ciphersuites(&self) -> Vec<Ciphersuite> {
        EXECUTED_CIPHERSUITES.to_vec()
    }

    fn hkdf_extract(
        &self,
        hash_type: HashType,
        salt: &[u8],
        ikm: &[u8],
    ) -> Result<SecretVLBytes, CryptoError> {
        self.rust
            .hkdf_extract(executed_hash(hash_type)?, salt, ikm)
    }

    fn hmac(
        &self,
        hash_type: HashType,
        key: &[u8],
        message: &[u8],
    ) -> Result<SecretVLBytes, CryptoError> {
        self.rust.hmac(executed_hash(hash_type)?, key, message)
    }

    fn hkdf_expand(
        &self,
        hash_type: HashType,
        prk: &[u8],
        info: &[u8],
        okm_len: usize,
    ) -> Result<SecretVLBytes, CryptoError> {
        self.rust
            .hkdf_expand(executed_hash(hash_type)?, prk, info, okm_len)
    }

    fn hash(&self, hash_type: HashType, data: &[u8]) -> Result<Vec<u8>, CryptoError> {
        self.rust.hash(executed_hash(hash_type)?, data)
    }

    fn aead_encrypt(
        &self,
        alg: AeadType,
        key: &[u8],
        data: &[u8],
        nonce: &[u8],
        aad: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        self.rust
            .aead_encrypt(executed_aead(alg)?, key, data, nonce, aad)
    }

    fn aead_decrypt(
        &self,
        alg: AeadType,
        key: &[u8],
        ct_tag: &[u8],
        nonce: &[u8],
        aad: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        self.rust
            .aead_decrypt(executed_aead(alg)?, key, ct_tag, nonce, aad)
    }

    fn signature_key_gen(&self, alg: SignatureScheme) -> Result<(Vec<u8>, Vec<u8>), CryptoError> {
        self.rust
            .signature_key_gen(executed_signature_scheme(alg)?)
    }

    fn verify_signature(
        &self,
        alg: SignatureScheme,
        data: &[u8],
        pk: &[u8],
        signature: &[u8],
    ) -> Result<(), CryptoError> {
        self.rust
            .verify_signature(executed_signature_scheme(alg)?, data, pk, signature)
    }

    fn sign(&self, alg: SignatureScheme, data: &[u8], key: &[u8]) -> Result<Vec<u8>, CryptoError> {
        self.rust.sign(executed_signature_scheme(alg)?, data, key)
    }

    fn hpke_seal(
        &self,
        config: HpkeConfig,
        pk_r: &[u8],
        info: &[u8],
        aad: &[u8],
        ptxt: &[u8],
    ) -> Result<HpkeCiphertext, CryptoError> {
        self.rust
            .hpke_seal(executed_hpke_config(config)?, pk_r, info, aad, ptxt)
    }

    fn hpke_open(
        &self,
        config: HpkeConfig,
        input: &HpkeCiphertext,
        sk_r: &[u8],
        info: &[u8],
        aad: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        self.rust
            .hpke_open(executed_hpke_config(config)?, input, sk_r, info, aad)
    }

    fn hpke_setup_sender_and_export(
        &self,
        config: HpkeConfig,
        pk_r: &[u8],
        info: &[u8],
        exporter_context: &[u8],
        exporter_length: usize,
    ) -> Result<(KemOutput, ExporterSecret), CryptoError> {
        self.rust.hpke_setup_sender_and_export(
            executed_hpke_config(config)?,
            pk_r,
            info,
            exporter_context,
            exporter_length,
        )
    }

    fn hpke_setup_receiver_and_export(
        &self,
        config: HpkeConfig,
        enc: &[u8],
        sk_r: &[u8],
        info: &[u8],
        exporter_context: &[u8],
        exporter_length: usize,
    ) -> Result<ExporterSecret, CryptoError> {
        self.rust.hpke_setup_receiver_and_export(
            executed_hpke_config(config)?,
            enc,
            sk_r,
            info,
            exporter_context,
            exporter_length,
        )
    }

    fn derive_hpke_keypair(
        &self,
        config: HpkeConfig,
        ikm: &[u8],
    ) -> Result<HpkeKeyPair, CryptoError> {
        self.rust
            .derive_hpke_keypair(executed_hpke_config(config)?, ikm)
    }
}

impl OpenMlsRand for DefaultCiphersuitesCrypto {
    type Error = RandError;

    fn random_array<const N: usize>(&self) -> Result<[u8; N], Self::Error> {
        self.rust.random_array()
    }

    fn random_vec(&self, len: usize) -> Result<Vec<u8>, Self::Error> {
        self.rust.random_vec(len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_other_ciphersuite() -> Vec<Ciphersuite> {
        (0..=u16::MAX)
            .filter_map(|code_point| Ciphersuite::try_from(code_point).ok())
            .filter(|suite| !EXECUTED_CIPHERSUITES.contains(suite))
            .collect()
    }

    /// `algorithm` itself when one of the two suites uses it.
    fn expected<T: PartialEq>(
        algorithm: T,
        of: impl Fn(Ciphersuite) -> T,
        unsupported: CryptoError,
    ) -> Result<T, CryptoError> {
        let is_used = EXECUTED_CIPHERSUITES.into_iter().any(|suite| of(suite) == algorithm);
        is_used.then_some(algorithm).ok_or(unsupported)
    }

    #[test]
    fn only_0x0001_and_0x0020_are_supported() {
        let crypto = DefaultCiphersuitesCrypto::new();
        assert_eq!(
            crypto.supported_ciphersuites().into_iter().map(u16::from).collect::<Vec<_>>(),
            [0x0001, 0x0020]
        );
        for suite in EXECUTED_CIPHERSUITES {
            assert_eq!(crypto.supports(suite), Ok(()));
        }
        let others = every_other_ciphersuite();
        assert!(others.len() > 10, "OpenMLS knows many more: {others:?}");
        for other in others {
            assert_eq!(crypto.supports(other), Err(CryptoError::UnsupportedCiphersuite));
        }
    }

    /// The literals in the `match`es are the algorithms of the two suites: all
    /// of them, and no other.
    #[test]
    fn exactly_the_algorithms_of_the_two_suites_are_accepted() {
        for hash in [HashType::Sha2_256, HashType::Sha2_384, HashType::Sha2_512] {
            let unsupported = CryptoError::UnsupportedHashAlgorithm;
            let expected = expected(hash, |suite| suite.hash_algorithm(), unsupported);
            assert_eq!(executed_hash(hash), expected, "{hash:?}");
        }
        for aead in [AeadType::Aes128Gcm, AeadType::Aes256Gcm, AeadType::ChaCha20Poly1305] {
            let unsupported = CryptoError::UnsupportedAeadAlgorithm;
            let expected = expected(aead, |suite| suite.aead_algorithm(), unsupported);
            assert_eq!(executed_aead(aead), expected, "{aead:?}");
        }
        for scheme in [
            SignatureScheme::ECDSA_SECP256R1_SHA256,
            SignatureScheme::ECDSA_SECP384R1_SHA384,
            SignatureScheme::ED25519,
            SignatureScheme::MLDSA44,
            SignatureScheme::MLDSA65,
            SignatureScheme::MLDSA87,
        ] {
            let unsupported = CryptoError::UnsupportedSignatureScheme;
            let expected = expected(scheme, |suite| suite.signature_algorithm(), unsupported);
            assert_eq!(executed_signature_scheme(scheme), expected, "{scheme:?}");
        }
    }

    #[test]
    fn algorithms_outside_the_two_suites_are_refused() {
        let crypto = DefaultCiphersuitesCrypto::new();
        assert_eq!(
            crypto.hash(HashType::Sha2_512, b"data"),
            Err(CryptoError::UnsupportedHashAlgorithm)
        );
        assert_eq!(
            crypto.aead_encrypt(AeadType::Aes256Gcm, &[1; 32], b"data", &[2; 12], b""),
            Err(CryptoError::UnsupportedAeadAlgorithm)
        );
        assert_eq!(
            crypto.signature_key_gen(SignatureScheme::MLDSA65).map(|_| ()),
            Err(CryptoError::UnsupportedSignatureScheme)
        );
        for other in every_other_ciphersuite() {
            assert_eq!(
                crypto.derive_hpke_keypair(other.hpke_config(), &[3; 32]).map(|_| ()),
                Err(CryptoError::UnsupportedCiphersuite),
                "{other:?}"
            );
        }
    }

    /// Every code point is tried, so that a suite a later openmls adds cannot
    /// slip through.
    #[test]
    fn capabilities_may_list_the_two_suites_alone() {
        use crate::api::types::{capabilities_to_native, LeafUses, MlsCapabilities};
        use openmls::prelude::CredentialType;

        for code_point in 0..=u16::MAX {
            let converted = capabilities_to_native(
                &MlsCapabilities {
                    versions: vec![],
                    ciphersuites: vec![code_point],
                    extensions: vec![],
                    proposals: vec![],
                    credentials: vec![],
                },
                &LeafUses {
                    ciphersuite: EXECUTED_CIPHERSUITES[0],
                    credential: CredentialType::Basic,
                    extensions: vec![],
                    last_resort: false,
                },
            );
            let is_executed = [0x0001, 0x0020].contains(&code_point);
            assert_eq!(converted.is_ok(), is_executed, "{code_point:#06x}: {converted:?}");
        }
    }

    #[test]
    fn each_ciphersuite_full_group_lifecycle() {
        for suite in EXECUTED_CIPHERSUITES {
            crate::test_support::full_group_lifecycle(suite);
        }
    }
}
