// Writes and checks vectors.json, which the Rust and Dart tests read, with Go's
// standard library alone. From this directory:
//
//	go run . write   writes what Go makes, and keeps wrappedByOpenmls
//	go run . check   checks every value, wrappedByOpenmls included
//
// wrappedByOpenmls is a wrap this package made for the same seed, purpose and
// key, which is how Go gets to open one. To make another:
//
//	make rust-test ARGS="print_a_wrap_for_go -- --ignored --nocapture"
package main

import (
	"bytes"
	"crypto/hpke"
	"crypto/mldsa"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
)

const vectorsPath = "vectors.json"

type hexBytes []byte

func (value hexBytes) MarshalText() ([]byte, error) {
	return []byte(hex.EncodeToString(value)), nil
}

func (value *hexBytes) UnmarshalText(text []byte) error {
	decoded, err := hex.DecodeString(string(text))
	*value = decoded
	return err
}

type keyWrapVector struct {
	Seed             hexBytes `json:"seed"`
	PublicKey        hexBytes `json:"publicKey"`
	Purpose          string   `json:"purpose"`
	Key              hexBytes `json:"key"`
	WrappedByGo      hexBytes `json:"wrappedByGo"`
	WrappedByOpenmls hexBytes `json:"wrappedByOpenmls"`
}

type mldsa44Vector struct {
	PrivateKey hexBytes `json:"privateKey"`
	PublicKey  hexBytes `json:"publicKey"`
	Message    string   `json:"message"`
	Signature  hexBytes `json:"signature"`
}

type vectors struct {
	KeyWrap keyWrapVector `json:"keyWrap"`
	Mldsa44 mldsa44Vector `json:"mldsa44"`
}

func countingBytes(first byte) hexBytes {
	value := make(hexBytes, 32)
	for index := range value {
		value[index] = first + byte(index)
	}
	return value
}

func write() error {
	kept, err := read()
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}

	wrap := keyWrapVector{
		Seed:             countingBytes(0x00),
		Purpose:          "creatika/v4/file-key",
		Key:              countingBytes(0xa0),
		WrappedByOpenmls: kept.KeyWrap.WrappedByOpenmls,
	}
	recipient, err := hpke.MLKEM768X25519().DeriveKeyPair(wrap.Seed)
	if err != nil {
		return err
	}
	wrap.PublicKey = recipient.PublicKey().Bytes()
	wrap.WrappedByGo, err = hpke.Seal(recipient.PublicKey(), hpke.HKDFSHA384(), hpke.AES256GCM(), []byte(wrap.Purpose), wrap.Key)
	if err != nil {
		return err
	}

	signed := mldsa44Vector{PrivateKey: countingBytes(0x40), Message: "signed by the key of a device"}
	signer, err := mldsa.NewPrivateKey(mldsa.MLDSA44(), signed.PrivateKey)
	if err != nil {
		return err
	}
	signed.PublicKey = signer.PublicKey().Bytes()
	signed.Signature, err = signer.SignDeterministic([]byte(signed.Message), nil)
	if err != nil {
		return err
	}

	encoded, err := json.MarshalIndent(vectors{KeyWrap: wrap, Mldsa44: signed}, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(vectorsPath, append(encoded, '\n'), 0o644)
}

func read() (vectors, error) {
	var stored vectors
	encoded, err := os.ReadFile(vectorsPath)
	if err != nil {
		return stored, err
	}
	return stored, json.Unmarshal(encoded, &stored)
}

func check() error {
	stored, err := read()
	if err != nil {
		return err
	}
	return errors.Join(checkKeyWrap(stored.KeyWrap), checkMldsa44(stored.Mldsa44))
}

func checkKeyWrap(vector keyWrapVector) error {
	recipient, err := hpke.MLKEM768X25519().DeriveKeyPair(vector.Seed)
	if err != nil {
		return err
	}
	if !bytes.Equal(recipient.PublicKey().Bytes(), vector.PublicKey) {
		return errors.New("DeriveKeyPair(seed) gives another public key")
	}
	for maker, wrapped := range map[string]hexBytes{"Go": vector.WrappedByGo, "openmls": vector.WrappedByOpenmls} {
		if len(wrapped) != 1168 {
			return fmt.Errorf("the wrap of %s has %d bytes", maker, len(wrapped))
		}
		key, err := hpke.Open(recipient, hpke.HKDFSHA384(), hpke.AES256GCM(), []byte(vector.Purpose), wrapped)
		if err != nil {
			return fmt.Errorf("the wrap of %s does not open: %w", maker, err)
		}
		if !bytes.Equal(key, vector.Key) {
			return fmt.Errorf("the wrap of %s holds another key", maker)
		}
		if _, err := hpke.Open(recipient, hpke.HKDFSHA384(), hpke.AES256GCM(), []byte("another purpose"), wrapped); err == nil {
			return fmt.Errorf("the wrap of %s opens for another purpose", maker)
		}
		fmt.Printf("Go opens the wrap of %s\n", maker)
	}
	return nil
}

func checkMldsa44(vector mldsa44Vector) error {
	signer, err := mldsa.NewPrivateKey(mldsa.MLDSA44(), vector.PrivateKey)
	if err != nil {
		return err
	}
	if !bytes.Equal(signer.PublicKey().Bytes(), vector.PublicKey) {
		return errors.New("the private key gives another public key")
	}
	publicKey, err := mldsa.NewPublicKey(mldsa.MLDSA44(), vector.PublicKey)
	if err != nil {
		return err
	}
	if err := mldsa.Verify(publicKey, []byte(vector.Message), vector.Signature, nil); err != nil {
		return err
	}
	fmt.Println("Go verifies the signature")
	return nil
}

func main() {
	commands := map[string]func() error{"write": write, "check": check}
	var command func() error
	if len(os.Args) == 2 {
		command = commands[os.Args[1]]
	}
	if command == nil {
		fmt.Fprintln(os.Stderr, "usage: go run . write|check")
		os.Exit(2)
	}
	if err := command(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
