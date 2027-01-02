import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:openmls/openmls.dart';

// Not support/party.dart, which needs `full-api`: dart2wasm_test.dart runs this
// on the default bindings.
import '../support/harness.dart';

Uint8List _randomKey() {
  final random = Random.secure();
  return Uint8List.fromList(List.generate(32, (_) => random.nextInt(256)));
}

void keyWrapCapabilities() {
  group('key wrap', () {
    capability('a key wrapped for a seed opens with it, for its purpose '
        'alone', () async {
      final seed = _randomKey();
      final key = _randomKey();
      final wrapped = wrapKey(
        recipientPublicKey: keyWrapPublicKey(seed: seed),
        purpose: 'file key',
        key: key,
      );

      expect(wrapped, hasLength(1168));
      expect(
        unwrapKey(seed: seed, purpose: 'file key', wrappedKey: wrapped),
        key,
      );
      expect(
        () => unwrapKey(seed: seed, purpose: 'chat key', wrappedKey: wrapped),
        throwsA(contains('Failed to unwrap key')),
      );
      expect(
        () => unwrapKey(
          seed: _randomKey(),
          purpose: 'file key',
          wrappedKey: wrapped,
        ),
        throwsA(contains('Failed to unwrap key')),
      );
    });
  });
}
