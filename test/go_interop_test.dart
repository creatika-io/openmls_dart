import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:openmls/openmls.dart';
import 'package:test/test.dart';

/// The vectors that Go's standard library wrote and checks: `crypto/hpke` and
/// `crypto/mldsa`, in fixtures/go_interop/main.go.
final _vectors =
    jsonDecode(File('test/fixtures/go_interop/vectors.json').readAsStringSync())
        as Map<String, dynamic>;

String _text(String algorithm, String field) =>
    (_vectors[algorithm] as Map<String, dynamic>)[field] as String;

Uint8List _bytes(String algorithm, String field) {
  final hex = _text(algorithm, field);
  return Uint8List.fromList([
    for (var at = 0; at < hex.length; at += 2)
      int.parse(hex.substring(at, at + 2), radix: 16),
  ]);
}

Uint8List _tampered(Uint8List bytes, int index) =>
    Uint8List.fromList(bytes)..[index] ^= 1;

void main() {
  setUpAll(Openmls.init);

  group('key wrap', () {
    final seed = _bytes('keyWrap', 'seed');
    final publicKey = _bytes('keyWrap', 'publicKey');
    final purpose = _text('keyWrap', 'purpose');
    final key = _bytes('keyWrap', 'key');
    final wrappedByGo = _bytes('keyWrap', 'wrappedByGo');
    final doesNotOpen = throwsA(contains('Failed to unwrap key'));

    test('the public key of a seed is the one Go derives', () {
      expect(keyWrapPublicKey(seed: seed), equals(publicKey));
    });

    test('a wrap Go made opens', () {
      expect(
        unwrapKey(seed: seed, purpose: purpose, wrappedKey: wrappedByGo),
        equals(key),
      );
    });

    test('a wrap is 1,168 bytes and opens again', () {
      final wrapped = wrapKey(
        recipientPublicKey: publicKey,
        purpose: purpose,
        key: key,
      );
      expect(wrapped, hasLength(1168));
      expect(
        unwrapKey(seed: seed, purpose: purpose, wrappedKey: wrapped),
        equals(key),
      );
    });

    test('another purpose, another seed and a changed wrap do not open', () {
      final wrapped = wrapKey(
        recipientPublicKey: publicKey,
        purpose: purpose,
        key: key,
      );
      expect(
        () => unwrapKey(
          seed: seed,
          purpose: 'another purpose',
          wrappedKey: wrapped,
        ),
        doesNotOpen,
      );
      expect(
        () => unwrapKey(
          seed: _tampered(seed, 0),
          purpose: purpose,
          wrappedKey: wrappedByGo,
        ),
        doesNotOpen,
      );
      expect(
        () => unwrapKey(
          seed: seed,
          purpose: purpose,
          wrappedKey: _tampered(wrappedByGo, 1167),
        ),
        doesNotOpen,
      );
    });

    test('every input of another length is refused', () {
      final short = Uint8List(31);
      for (final (call, error) in [
        (() => keyWrapPublicKey(seed: short), 'Seed must be 32 bytes'),
        (
          () => wrapKey(recipientPublicKey: short, purpose: purpose, key: key),
          'Recipient public key must be 1216 bytes',
        ),
        (
          () => wrapKey(
            recipientPublicKey: publicKey,
            purpose: purpose,
            key: short,
          ),
          'Key must be 32 bytes',
        ),
        (
          () =>
              unwrapKey(seed: short, purpose: purpose, wrappedKey: wrappedByGo),
          'Seed must be 32 bytes',
        ),
        (
          () => unwrapKey(seed: seed, purpose: purpose, wrappedKey: short),
          'Wrapped key must be 1168 bytes',
        ),
      ]) {
        expect(call, throwsA('$error, got 31'));
      }
    });
  });

  group('ML-DSA-44', () {
    final privateKey = _bytes('mldsa44', 'privateKey');
    final publicKey = _bytes('mldsa44', 'publicKey');
    final message = utf8.encode(_text('mldsa44', 'message'));
    final signature = _bytes('mldsa44', 'signature');

    test('a signature is the one Go makes, and verifies', () {
      expect(
        mldsa44Sign(privateKey: privateKey, message: message),
        equals(signature),
      );
      expect(
        mldsa44Verify(
          publicKey: publicKey,
          message: message,
          signature: signature,
        ),
        isTrue,
      );
    });

    test('the key pair of a group member signs', () {
      final keys = MlsSignatureKeyPair.generate(
        ciphersuite:
            MlsCiphersuite.mls128Mlkem768X25519Chacha20Poly1305Sha384Mldsa44,
      );
      final own = mldsa44Sign(privateKey: keys.privateKey(), message: message);
      bool verifies(Uint8List by) =>
          mldsa44Verify(publicKey: by, message: message, signature: own);

      expect(verifies(keys.publicKey()), isTrue);
      expect(verifies(publicKey), isFalse, reason: 'another key');
    });

    test('a changed message or signature is false', () {
      expect(
        mldsa44Verify(
          publicKey: publicKey,
          message: utf8.encode('another message'),
          signature: signature,
        ),
        isFalse,
      );
      expect(
        mldsa44Verify(
          publicKey: publicKey,
          message: message,
          signature: _tampered(signature, 0),
        ),
        isFalse,
      );
    });

    test('every input of another length is refused', () {
      final short = Uint8List(31);
      expect(
        () => mldsa44Sign(privateKey: short, message: message),
        throwsA('Private key must be 32 bytes, got 31'),
      );
      expect(
        () => mldsa44Verify(
          publicKey: short,
          message: message,
          signature: signature,
        ),
        throwsA('Public key must be 1312 bytes, got 31'),
      );
      expect(
        () => mldsa44Verify(
          publicKey: publicKey,
          message: message,
          signature: short,
        ),
        throwsA('Signature must be 2420 bytes, got 31'),
      );
    });
  });
}
