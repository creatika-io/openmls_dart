import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:openmls/openmls.dart';

// Not support/party.dart, which needs `full-api`: dart2wasm_test.dart runs this
// on the default bindings.
import '../support/harness.dart';

void signingCapabilities() {
  group('ML-DSA-44', () {
    capability('the key a member signs with in MLS signs a message of the '
        'application', () async {
      final keys = MlsSignatureKeyPair.generate(
        ciphersuite:
            MlsCiphersuite.mls128Mlkem768X25519Chacha20Poly1305Sha384Mldsa44,
      );
      final message = utf8.encode('signed outside the group');
      final signature = mldsa44Sign(
        privateKey: keys.privateKey(),
        message: message,
      );
      bool verifies(List<int> message, List<int> signature) => mldsa44Verify(
        publicKey: keys.publicKey(),
        message: message,
        signature: signature,
      );

      expect(signature, hasLength(2420));
      expect(verifies(message, signature), isTrue);
      expect(verifies(utf8.encode('another message'), signature), isFalse);
      expect(verifies(message, Uint8List(64)), isFalse);
    });
  });
}
