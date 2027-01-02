/// Wraps the key of vectors.json with the library as it is built now, for
/// main.go to open, and writes the wrap to a file, in hex: `make go-interop`.
library;

import 'dart:convert';
import 'dart:io';

import 'package:openmls/openmls.dart';

List<int> _bytes(String hex) => [
  for (var at = 0; at < hex.length; at += 2)
    int.parse(hex.substring(at, at + 2), radix: 16),
];

Future<void> main(List<String> args) async {
  final vectors =
      jsonDecode(
            File('test/fixtures/go_interop/vectors.json').readAsStringSync(),
          )
          as Map<String, dynamic>;
  final {'seed': String seed, 'purpose': String purpose, 'key': String key} =
      vectors['keyWrap'] as Map<String, dynamic>;

  await Openmls.init();
  final wrapped = wrapKey(
    recipientPublicKey: keyWrapPublicKey(seed: _bytes(seed)),
    purpose: purpose,
    key: _bytes(key),
  );
  File(args.single).writeAsStringSync(
    wrapped.map((byte) => byte.toRadixString(16).padLeft(2, '0')).join(),
  );
}
