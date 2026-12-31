# std/crypto proposal

The first version delegates complete operations to maintained libraries. Evaluate libsodium and a TLS provider with identity verification with Rust bindings, or a Rust library. Dependency selection remains open.

| Tentative API | Contract |
| --- | --- |
| random.bytes(32)? | Draw 32 bytes from a cryptographic generator. |
| hash.sha256(data) | Return a 32-byte content digest. |
| password.hash(secret).await? | Encode the algorithm, parameters and salt in a record. |
| password.verify(record, secret).await? | Return a boolean match or an operation error. |
| SecretKey.generate()? | Create an opaque key for authenticated encryption. |
| key.seal(data)? | Generate the nonce internally and return an authenticated packet. |
| key.open(packet)? | Return bytes after checking authenticity. |

## Passwords

```ts
from "std/crypto" import { password };

let record = password.hash(secret).await?;
let valid = password.verify(record, candidate).await?;
```

Evaluate Argon2id with memory and concurrency limits. Use a bounded pool so other tasks can progress. Try needsRehash(record) for parameter upgrades after successful login. Define secret representations that console, JSON, traces and assert redact by default.

## Message encryption

```ts
from "std/crypto" import { SecretKey };

let key = SecretKey.generate()?;
let packet = key.seal(data)?;
let original = key.open(packet)?;
```

Packets should identify their format, include the nonce and authentication tag and support validation of relevant metadata. Select a standard format and a provider that manages nonces. Evaluate streaming encryption for large files. Use [std/tls](network.md) for network connections.

## Open decisions

- Consider separate SecretKey types for encryption and signing.
- Separate message signing and verification from content digests.
- Define runtime guarantees when releasing memory containing secrets.
- Decide how to distribute native providers across platforms.

See the libsodium references for [randomness](https://doc.libsodium.org/generating_random_data), [passwords](https://doc.libsodium.org/password_hashing/default_phf) and [authenticated encryption](https://doc.libsodium.org/secret-key_cryptography/secretbox).
