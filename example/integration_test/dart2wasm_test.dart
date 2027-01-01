import 'dart:convert';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:openmls/openmls.dart';

import 'capabilities/key_wrap.dart';
import 'support/harness.dart';

class Member {
  Member._(this.engine, this.identity, this.signerBytes, this.publicKey);

  final MlsEngine engine;
  final Uint8List identity;
  final Uint8List signerBytes;
  final Uint8List publicKey;

  static Future<Member> create(String name, MlsCiphersuite ciphersuite) async {
    final random = Random.secure();
    final storageKey = Uint8List.fromList(
      List.generate(32, (_) => random.nextInt(256)),
    );
    final engine = await MlsEngine.create(
      dbPath: ':memory:',
      encryptionKey: storageKey,
    );
    final keyPair = MlsSignatureKeyPair.generate(ciphersuite: ciphersuite);
    final signerBytes = serializeSigner(
      ciphersuite: ciphersuite,
      privateKey: keyPair.privateKey(),
      publicKey: keyPair.publicKey(),
    );
    return Member._(
      engine,
      Uint8List.fromList(utf8.encode(name)),
      signerBytes,
      keyPair.publicKey(),
    );
  }
}

void main() => declareCapabilities(
  initialize: Openmls.init,
  capabilities: () {
    // `make test-example` runs every entry point here on a device as well.
    if (kIsWeb) {
      capability('runs as dart2wasm, not the dart2js fallback', () async {
        expect(kIsWasm, isTrue);
      });
    }
    for (final ciphersuite in const [
      MlsCiphersuite.mls128DhkemX25519Aes128GcmSha256Ed25519,
      MlsCiphersuite.mls128Mlkem768X25519Chacha20Poly1305Sha384Mldsa44,
    ]) {
      capability(
        '${ciphersuite.name}: an external joiner and the creator agree on the '
        'epoch secret',
        () => _externalJoinerAgreesOnTheEpochSecret(ciphersuite),
      );
    }
    keyWrapCapabilities();
    capability('an ML-DSA-44 signature verifies', _mldsa44SignatureVerifies);
  },
);

Future<void> _mldsa44SignatureVerifies() async {
  final keys = MlsSignatureKeyPair.generate(
    ciphersuite:
        MlsCiphersuite.mls128Mlkem768X25519Chacha20Poly1305Sha384Mldsa44,
  );
  final message = utf8.encode('signed outside the group');
  final signature = mldsa44Sign(
    privateKey: keys.privateKey(),
    message: message,
  );
  bool verifies(List<int> message) => mldsa44Verify(
    publicKey: keys.publicKey(),
    message: message,
    signature: signature,
  );
  expect(verifies(message), isTrue);
  expect(verifies(utf8.encode('another message')), isFalse);
}

Future<void> _externalJoinerAgreesOnTheEpochSecret(
  MlsCiphersuite ciphersuite,
) async {
  final alice = await Member.create('alice', ciphersuite);
  final bob = await Member.create('bob', ciphersuite);
  final defaults = MlsGroupConfig.defaultConfig(ciphersuite: ciphersuite);
  final config = MlsGroupConfig(
    ciphersuite: ciphersuite,
    wireFormatPolicy: MlsWireFormatPolicy.plaintext,
    useRatchetTreeExtension: true,
    maxPastEpochs: defaults.maxPastEpochs,
    paddingSize: defaults.paddingSize,
    senderRatchetMaxOutOfOrder: defaults.senderRatchetMaxOutOfOrder,
    senderRatchetMaxForwardDistance: defaults.senderRatchetMaxForwardDistance,
    numberOfResumptionPsks: defaults.numberOfResumptionPsks,
  );

  final group = await alice.engine.createGroupWithBuilder(
    config: config,
    signerBytes: alice.signerBytes,
    credentialIdentity: alice.identity,
    signerPublicKey: alice.publicKey,
  );
  final groupInfo = await alice.engine.exportGroupInfo(
    groupIdBytes: group.groupId,
    signerBytes: alice.signerBytes,
  );
  final joined = await bob.engine.joinGroupExternalCommitV2(
    config: config,
    groupInfoBytes: groupInfo,
    signerBytes: bob.signerBytes,
    credentialIdentity: bob.identity,
    signerPublicKey: bob.publicKey,
    skipLifetimeValidation: false,
  );
  await alice.engine.processMessage(
    groupIdBytes: group.groupId,
    messageBytes: joined.commit,
  );

  Future<Uint8List> epochSecret(Member member) => member.engine.exportSecret(
    groupIdBytes: group.groupId,
    label: 'dart2wasm test',
    context: group.groupId,
    keyLength: 32,
  );
  final aliceSecret = await epochSecret(alice);
  expect(aliceSecret, hasLength(32));
  expect(await epochSecret(bob), equals(aliceSecret));
  await alice.engine.close();
  await bob.engine.close();
}
