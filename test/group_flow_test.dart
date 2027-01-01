import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:openmls/openmls.dart';
import 'package:test/test.dart';

import 'test_helpers.dart';

/// A suite of the default build, with its code point and that of the scheme it
/// signs with.
typedef _Suite = ({MlsCiphersuite suite, int codePoint, int signatureScheme});

const _classical = (
  suite: MlsCiphersuite.mls128DhkemX25519Aes128GcmSha256Ed25519,
  codePoint: 0x0001,
  signatureScheme: 0x0807,
);
const _postQuantum = (
  suite: MlsCiphersuite.mls128Mlkem768X25519Chacha20Poly1305Sha384Mldsa44,
  codePoint: 0x0020,
  signatureScheme: 0x0904,
);
const _unexecutedSuite = MlsCiphersuite.mls128DhkemP256Aes128GcmSha256P256;
const _ecdsaP256SignatureScheme = 0x0403;
const _basicCredentialType = 1;
const _exporterLabel = 'group flow test';
final _groupId = Uint8List.fromList(utf8.encode('group-flow'));

MlsGroupConfig _plaintextConfig(MlsCiphersuite suite) {
  final defaults = defaultConfig(suite: suite);
  return MlsGroupConfig(
    ciphersuite: defaults.ciphersuite,
    wireFormatPolicy: MlsWireFormatPolicy.plaintext,
    useRatchetTreeExtension: true,
    maxPastEpochs: 0,
    paddingSize: defaults.paddingSize,
    senderRatchetMaxOutOfOrder: defaults.senderRatchetMaxOutOfOrder,
    senderRatchetMaxForwardDistance: defaults.senderRatchetMaxForwardDistance,
    numberOfResumptionPsks: defaults.numberOfResumptionPsks,
  );
}

MlsCapabilities _capabilitiesListing(int codePoint) => MlsCapabilities(
  versions: Uint16List(0),
  ciphersuites: Uint16List.fromList([codePoint]),
  extensions: Uint16List(0),
  proposals: Uint16List(0),
  credentials: Uint16List.fromList([_basicCredentialType]),
);

FlexibleCommitOptions _commitOptions({
  List<int> removeIndices = const [],
  bool forceSelfUpdate = false,
}) => FlexibleCommitOptions(
  addKeyPackages: const [],
  removeIndices: Uint32List.fromList(removeIndices),
  forceSelfUpdate: forceSelfUpdate,
  consumePendingProposals: false,
  createGroupInfo: true,
  useRatchetTreeExtension: true,
);

void main() {
  setUpAll(Openmls.init);

  test('the build executes 0x0001 and 0x0020, or every suite', () {
    expect(
      supportedCiphersuites(),
      anyOf(
        equals([_classical.suite, _postQuantum.suite]),
        unorderedEquals(MlsCiphersuite.values),
      ),
    );
  });

  group('on 0x0001', () => _groupFlow(_classical, other: _postQuantum));
  group('on 0x0020', () => _groupFlow(_postQuantum, other: _classical));
}

void _groupFlow(_Suite on, {required _Suite other}) {
  late MlsEngine alice;
  late MlsEngine bob;
  late TestIdentity aliceId;
  late TestIdentity bobId;

  setUp(() async {
    alice = await createTestEngine();
    bob = await createTestEngine();
    aliceId = TestIdentity.create('alice', ciphersuite: on.suite);
    bobId = TestIdentity.create('bob', ciphersuite: on.suite);
  });

  tearDown(() async {
    await alice.close();
    await bob.close();
  });

  Future<void> createGroup(MlsEngine engine, TestIdentity identity) =>
      engine.createGroupWithBuilder(
        config: _plaintextConfig(on.suite),
        signerBytes: identity.signerBytes,
        credentialIdentity: identity.credentialIdentity,
        signerPublicKey: identity.publicKey,
        groupId: _groupId,
        capabilities: _capabilitiesListing(on.codePoint),
        credentialBytes: identity.serializedCredential,
      );

  Future<ExternalJoinResult> joinByExternalCommit(
    MlsEngine engine,
    TestIdentity identity,
    Uint8List groupInfo,
  ) => engine.joinGroupExternalCommitV2(
    config: _plaintextConfig(on.suite),
    groupInfoBytes: groupInfo,
    signerBytes: identity.signerBytes,
    credentialIdentity: identity.credentialIdentity,
    signerPublicKey: identity.publicKey,
    skipLifetimeValidation: false,
  );

  Future<Uint8List> exportSecret(MlsEngine engine) => engine.exportSecret(
    groupIdBytes: _groupId,
    label: _exporterLabel,
    context: _groupId,
    keyLength: 32,
  );

  Future<void> aliceCreatesAndBobJoins() async {
    await createGroup(alice, aliceId);
    final groupInfo = await alice.exportGroupInfo(
      groupIdBytes: _groupId,
      signerBytes: aliceId.signerBytes,
    );
    final joined = await joinByExternalCommit(bob, bobId, groupInfo);
    await alice.processMessage(
      groupIdBytes: _groupId,
      messageBytes: joined.commit,
    );
  }

  test('a client on the other suite cannot join', () async {
    await createGroup(alice, aliceId);
    final groupInfo = await alice.exportGroupInfo(
      groupIdBytes: _groupId,
      signerBytes: aliceId.signerBytes,
    );
    final carolId = TestIdentity.create('carol', ciphersuite: other.suite);

    await expectLater(
      joinByExternalCommit(bob, carolId, groupInfo),
      throwsA(contains('make a signature key pair for that ciphersuite')),
    );
    await expectLater(
      bob.groupEpoch(groupIdBytes: _groupId),
      throwsA(contains('No group found')),
    );
  });

  group('on a build without the P-256 suite', () {
    final refusedAsUnsupported = throwsA(
      isA<String>().having(
        (message) => message,
        'message',
        contains('is not supported by this build'),
      ),
    );

    bool skipWhenP256IsExecuted() {
      if (!supportedCiphersuites().contains(_unexecutedSuite)) return false;
      markTestSkipped('this build executes $_unexecutedSuite');
      return true;
    }

    test('its signature keys are refused', () {
      if (skipWhenP256IsExecuted()) return;
      expect(
        () => MlsSignatureKeyPair.generate(ciphersuite: _unexecutedSuite),
        refusedAsUnsupported,
      );
      expect(
        () => serializeSigner(
          ciphersuite: _unexecutedSuite,
          privateKey: Uint8List(32),
          publicKey: aliceId.publicKey,
        ),
        refusedAsUnsupported,
      );
    });

    test('creating a group on it is refused', () async {
      if (skipWhenP256IsExecuted()) return;
      await expectLater(
        alice.createGroupWithBuilder(
          config: MlsGroupConfig.defaultConfig(ciphersuite: _unexecutedSuite),
          signerBytes: aliceId.signerBytes,
          credentialIdentity: aliceId.credentialIdentity,
          signerPublicKey: aliceId.publicKey,
        ),
        refusedAsUnsupported,
      );
    });

    test('advertising it in explicit capabilities is refused', () async {
      if (skipWhenP256IsExecuted()) return;
      await expectLater(
        alice.createGroupWithBuilder(
          config: defaultConfig(suite: on.suite),
          signerBytes: aliceId.signerBytes,
          credentialIdentity: aliceId.credentialIdentity,
          signerPublicKey: aliceId.publicKey,
          capabilities: MlsCapabilities(
            versions: Uint16List(0),
            ciphersuites: Uint16List.fromList([on.codePoint, 0x0002]),
            extensions: Uint16List(0),
            proposals: Uint16List(0),
            credentials: Uint16List(0),
          ),
        ),
        throwsA(contains('Ciphersuite 0x0002 is not one this build runs')),
      );
    });

    test('a stored signer with its signature scheme is refused', () async {
      if (skipWhenP256IsExecuted()) return;
      final p256Signer = utf8.encode(
        jsonEncode({
          'private': List.filled(32, 1),
          'public': List.filled(65, 2),
          'scheme': _ecdsaP256SignatureScheme,
        }),
      );
      await expectLater(
        alice.createGroupWithBuilder(
          config: defaultConfig(suite: on.suite),
          signerBytes: p256Signer,
          credentialIdentity: aliceId.credentialIdentity,
          signerPublicKey: aliceId.publicKey,
        ),
        refusedAsUnsupported,
      );
    });
  });

  test('serializeSigner writes the JSON shape signers are stored in', () {
    final decoded =
        jsonDecode(utf8.decode(aliceId.signerBytes)) as Map<String, dynamic>;
    expect(decoded.keys, unorderedEquals(['private', 'public', 'scheme']));
    expect(decoded['public'], equals(aliceId.publicKey));
    expect(decoded['scheme'], equals(on.signatureScheme));
  });

  test('a basic credential round-trips through its wire form', () {
    final credential = MlsCredential.deserialize(
      bytes: aliceId.serializedCredential,
    );
    expect(credential.identity(), equals(aliceId.credentialIdentity));
  });

  test(
    'a created group starts at epoch 0 with its creator as member',
    () async {
      await createGroup(alice, aliceId);

      expect(await alice.groupIsActive(groupIdBytes: _groupId), isTrue);
      expect(await alice.groupEpoch(groupIdBytes: _groupId), BigInt.zero);
      final members = await alice.groupMembers(groupIdBytes: _groupId);
      expect(members, hasLength(1));
      expect(members.single.signatureKey, equals(aliceId.publicKey));
      expect(
        identityFromCredential(members.single.credential),
        equals(aliceId.credentialIdentity),
      );
    },
  );

  test(
    'an external joiner and the creator agree on the epoch secret',
    () async {
      await createGroup(alice, aliceId);
      final groupInfo = await alice.exportGroupInfo(
        groupIdBytes: _groupId,
        signerBytes: aliceId.signerBytes,
      );
      final joined = await joinByExternalCommit(bob, bobId, groupInfo);

      expect(joined.groupId, equals(_groupId));
      expect(mlsMessageContentType(messageBytes: joined.commit), 'commit');
      expect(mlsMessageExtractEpoch(messageBytes: joined.commit), BigInt.zero);

      final processed = await alice.processMessage(
        groupIdBytes: _groupId,
        messageBytes: joined.commit,
      );
      expect(processed.messageType, ProcessedMessageType.stagedCommit);

      expect(await alice.groupEpoch(groupIdBytes: _groupId), BigInt.one);
      expect(await bob.groupEpoch(groupIdBytes: _groupId), BigInt.one);
      expect(await bob.groupMembers(groupIdBytes: _groupId), hasLength(2));
      final aliceSecret = await exportSecret(alice);
      expect(aliceSecret, hasLength(32));
      expect(await exportSecret(bob), equals(aliceSecret));
    },
  );

  test('a self-update commit moves both members to a new secret', () async {
    await aliceCreatesAndBobJoins();
    final previousSecret = await exportSecret(alice);

    final committed = await bob.flexibleCommit(
      groupIdBytes: _groupId,
      signerBytes: bobId.signerBytes,
      options: _commitOptions(forceSelfUpdate: true),
    );
    await bob.mergePendingCommit(groupIdBytes: _groupId);
    expect(committed.groupInfo, isNotNull);
    expect(mlsMessageExtractEpoch(messageBytes: committed.commit), BigInt.one);

    await alice.processMessage(
      groupIdBytes: _groupId,
      messageBytes: committed.commit,
    );

    expect(await alice.groupEpoch(groupIdBytes: _groupId), BigInt.two);
    expect(await bob.groupEpoch(groupIdBytes: _groupId), BigInt.two);
    final secret = await exportSecret(alice);
    expect(secret, isNot(equals(previousSecret)));
    expect(await exportSecret(bob), equals(secret));
  });

  test(
    'processMessage names the epoch a commit was sent in and its sender',
    () async {
      await aliceCreatesAndBobJoins();
      final committed = await bob.flexibleCommit(
        groupIdBytes: _groupId,
        signerBytes: bobId.signerBytes,
        options: _commitOptions(forceSelfUpdate: true),
      );
      await bob.mergePendingCommit(groupIdBytes: _groupId);

      final processed = await alice.processMessage(
        groupIdBytes: _groupId,
        messageBytes: committed.commit,
      );

      expect(processed.messageEpoch, BigInt.one);
      expect(processed.senderCredential, equals(bobId.serializedCredential));
    },
  );

  test('a removed member learns from the commit that it left', () async {
    await aliceCreatesAndBobJoins();
    final members = await alice.groupMembers(groupIdBytes: _groupId);
    final bobLeaf = members.singleWhere(
      (member) => _sameBytes(member.signatureKey, bobId.publicKey),
    );

    final committed = await alice.flexibleCommit(
      groupIdBytes: _groupId,
      signerBytes: aliceId.signerBytes,
      options: _commitOptions(removeIndices: [bobLeaf.index]),
    );
    await bob.processMessage(
      groupIdBytes: _groupId,
      messageBytes: committed.commit,
    );

    expect(await alice.groupMembers(groupIdBytes: _groupId), hasLength(1));
    expect(await bob.groupIsActive(groupIdBytes: _groupId), isFalse);
  });

  test('a deleted group is gone', () async {
    await createGroup(alice, aliceId);
    await alice.deleteGroup(groupIdBytes: _groupId);

    await expectLater(
      alice.groupEpoch(groupIdBytes: _groupId),
      throwsA(anything),
    );
  });

  test('group state survives closing and reopening the engine', () async {
    final directory = Directory.systemTemp.createTempSync('openmls_flow_test');
    addTearDown(() => directory.deleteSync(recursive: true));
    final dbPath = '${directory.path}/mls.db';
    final encryptionKey = testEncryptionKey();

    final first = await MlsEngine.create(
      dbPath: dbPath,
      encryptionKey: encryptionKey,
    );
    await createGroup(first, aliceId);
    final secretBeforeClose = await exportSecret(first);
    await first.close();

    final reopened = await MlsEngine.create(
      dbPath: dbPath,
      encryptionKey: encryptionKey,
    );
    expect(await reopened.groupEpoch(groupIdBytes: _groupId), BigInt.zero);
    expect(await exportSecret(reopened), equals(secretBeforeClose));
    await reopened.close();
  });
}

bool _sameBytes(List<int> first, List<int> second) =>
    first.length == second.length &&
    Iterable<int>.generate(first.length).every((i) => first[i] == second[i]);
