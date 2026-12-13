# EasyTransfer browser probe — JS SPAKE2 role-B interop (P4 SPIKE)

From-scratch TypeScript/JavaScript (plain ESM `.mjs`) implementation of the
**role B (joiner/sender)** side of the EasyTransfer PAKE + tunnel, written to
prove a browser-side JS implementation derives byte-identical
keys/tags/frames as the Rust engine (`core/transfer-core/src/crypto/pake.rs`,
`core/transfer-core/src/tunnel.rs`, RustCrypto `spake2` 0.4.0
`Ed25519Group`). All cryptographic primitives come from
[@noble](https://github.com/paulmillr/noble-curves) — there is **no
`node:crypto`** anywhere; Node APIs (`node:fs/promises`, `process.argv/env`)
are used only for the file-exchange driver at the bottom of `probe.mjs`.

## Files

| File | Purpose |
|---|---|
| `package.json` | `"type": "module"`, deps `@noble/curves`, `@noble/hashes`, `@noble/ciphers` (`^2.5.0`, lockfile pins 2.5.0) |
| `probe.mjs` | SPAKE2 role-B + EasyTransfer confirm/tunnel implementation **and** the file-exchange driver |
| `README.md` | This document |
| `package-lock.json`, `node_modules/` | Installed deps (`npm install`) |

## Fixed test inputs

- `password` = 16 bytes of `0x07`
- `idA` = ASCII `"host-device-id"`, `idB` = ASCII `"joiner-device-id"`
- Role-B scalar: `yInt` = little-endian integer mod `L` of 64 bytes each
  `0xCD` (mirrors curve25519-dalek `Scalar::random` /
  `from_bytes_mod_order_wide` fed a fixed-pattern RNG stream).

## Protocol (exactly as implemented)

Ed25519 group order `L = 2^252 + 27742317777372353535851937790883648493`.

1. Password scalar (spake2 crate `ed25519_hash_to_scalar`):
   `w = BEint(HKDF-SHA256(ikm=password, salt=b"", info="SPAKE2 pw", len=48)) mod L`.
   (The Rust code reverses the 48 OKM bytes into a LE wide scalar — the same
   integer.)
2. Blinding elements (compressed Edwards Y, as in `ed25519.rs`):
   - `M` (`const_m`) = `15cfd18e385952982b6a8f8c7854963b58e34388c8e6dae891db756481a02312`
   - `N` (`const_n`) = `f04f2e7eb734b2a8f8b472eaf9c3c632576ac64aea650b496a8a20ff00e583c3`
3. Role-B message: `Y = y·G + w·N`; `b_msg = 0x42 || compress(Y)` (33 bytes).
4. Finish on peer `a_msg` (must be 33 bytes, `a_msg[0] == 0x41`;
   `X = decompress(a_msg[1..33])`):
   `K_elem = y·(X − w·M)`;
   `K = SHA256( SHA256(pw) || SHA256(idA) || SHA256(idB) || Xbytes || Ybytes || compress(K_elem) )`
   where `Xbytes` is the **raw received** 32 bytes (as in the crate's
   `hash_ab`, not a re-compression) and `Ybytes = compress(Y)`.
5. EasyTransfer layer (`pake.rs`):
   - Transcript `th = SHA256(a_msg || b_msg)` (full 33-byte messages, A then B).
   - `Kc_a = HKDF-SHA256(K, info="easytransfer-wan-v1-confirm-a" || th, 32)`,
     `Kc_b` likewise with `-confirm-b` (salt empty/none — see Ambiguities).
   - `tag_a = HMAC-SHA256(Kc_a, "confirm-a" || th)`,
     `tag_b = HMAC-SHA256(Kc_b, "confirm-b" || th)`.
   - `Kb = HKDF-SHA256(K, info="easytransfer-wan-v1" || th, 64)`;
     role B: `b_send_key = Kb[32..64]`, `b_recv_key = Kb[0..32]`
     (role A is the mirror image). Role B's `own_tag = tag_b`,
     `peer_tag = tag_a`.
6. Tunnel frame self-test (`tunnel.rs`): plaintext = 1000 bytes, byte
   `i % 251`; `frame_self = 0x03 || u64be(0) || ChaCha20Poly1305(key=b_send_key,
   nonce=12 zero bytes, plaintext)` (ciphertext‖16-byte tag; nonce for
   counter `c` is `0u32be || u64be(c)`).

## How to run (file exchange with the Rust probe)

```sh
cd experiments/browser-probe/ts
npm install          # or: npm ci
node probe.mjs <a.json> <ts-out.json> <rust-out.json>
```

1. Polls (default up to **120 s per stage**, 100 ms interval; missing files
   and partially-written JSON are retried) for `<a.json>` to appear with
   `{"a_msg": "<hex>"}` (written by the Rust **role-A** probe).
   It may be started before the Rust probe writes the file.
2. Computes everything and writes `<ts-out.json>`:
   `{b_msg, K, th, b_send_key, b_recv_key, own_tag, peer_tag, frame_self}`,
   all hex. (Written atomically via temp-file + rename.)
3. Polls up to 120 s for `<rust-out.json>` containing
   `{"frame_from_a": "<hex>"}` (a tunnel frame from A: A-send-key encrypted,
   counter 0). Strips the 1+8-byte header (checks `0x03` and counter == 0),
   decrypts with `b_recv_key` (nonce = 12 zero bytes) and verifies the
   1000-byte `i % 251` plaintext pattern. Appends
   `"decrypt_frame_from_a": "PASS"` or `"FAIL <detail>"` to `<ts-out.json>`,
   prints a final `RESULT ...` summary line, and **exits 0 only on PASS**
   (1 on timeout/mismatch, 2 on usage/env errors).

### Poll override

`PROBE_POLL_MS=<ms>` overrides the **per-stage** poll budget (both stages),
e.g. `PROBE_POLL_MS=1500 node probe.mjs ...` for a quick smoke run. Default
is `120000`. Invalid values are a usage error (exit 2).

## noble v2.5 API adaptations

Installed: `@noble/curves@2.5.0`, `@noble/hashes@2.5.0`,
`@noble/ciphers@2.5.0` (verified against the `.d.ts` files in
`node_modules/`). Relevant v2 realities handled in `probe.mjs`:

- Import paths: `@noble/curves/ed25519.js` (`ed25519.Point` with
  `fromBytes`/`toBytes`/`BASE`/`multiply(bigint)`/`add`/`negate`, plus
  `Point.Fn.ORDER`), `@noble/hashes/sha2.js` (`sha256`),
  `@noble/hashes/hkdf.js` (`hkdf(hash, ikm, salt, info, len)`),
  `@noble/hashes/hmac.js` (`hmac(hash, key, msg)`),
  `@noble/ciphers/chacha.js` (`chacha20poly1305(key, nonce).encrypt/decrypt`,
  ciphertext‖tag layout), `@noble/hashes/utils.js`
  (`bytesToHex`/`hexToBytes`/`utf8ToBytes`/`concatBytes`).
  There is **no** `multiplyBytes` in v2 — scalars are bigints.
- **`Point.multiply` rejects scalars outside `[1, L)`** — including `0` and
  wide (≥ L) values that dalek accepts. The probe therefore reduces every
  scalar mod `L` itself and maps `0` to `Point.ZERO` explicitly
  (`scalarMult` helper), mirroring dalek semantics.
- `hkdf(sha256, ikm, new Uint8Array(0), info, len)` — empty salt is passed
  explicitly; noble treats empty and `undefined` salt identically.

## Verification performed

1. **spake2 crate test vector** (crate `tests`/lib test `test_asymmetric`):
   with password `"password"`, ids `idA`/`idB`, scalar_b decimal
   `7002393159576182977806091886122272758628412261510164356026361256515836884383`
   and A message
   `416fc960df73c9cf8ed7198b0c9534e2e96a5984bfc5edc023fd24dacf371f2af9`,
   this implementation reproduces the crate's expected
   `b_msg = 42354e97b88406922b1df4bea1d7870f17aed3dba7c720b313edae315b00959309`
   and `K = 712295de7219c675ddd31942184aa26e0a957cf216bc230d165b215047b520c1`
   exactly (also matches the crate's expected password scalar). This pins
   `w`, `M`/`N` roles, point compress/decompress, and the `hash_ab` order.
2. **Synthetic-A smoke** (fixed inputs above; synthetic A scalar
   `xA` = 64 bytes `0xAB` wide-reduced, `X = xA·G + w·M` ⇒
   `a_msg = 4191c80d6708ba576f0c4cbffa9ee2464d19dc86c8cd8c50cdbe67b27e13044afd`):
   with only `a.json` present and `PROBE_POLL_MS=1500`, the probe wrote
   `ts-out.json` (then timed out on the Rust frame, as expected):
   `b_msg=42e00b28e384084f965304866863904e74721f03c9faf5228bfee97157e5011d94`,
   `K=da823ffb32dc92662afe46f4c3d5becf45542227c681b8ad17abfdc66b667ea5`,
   `th=cc64b8fe9afc66f9448e9897cc4c36c7dd1eb1446fee86c08c63898a39a868b9`,
   `b_send_key=1e7e11d0b940dc2d85b167f1b29e21dc6400f8a06838d7c6307a449d3762c004`,
   `b_recv_key=f24bc38ac3585ba7ef1b74260bfb047e892f9405e1ed1f0b97987bbacbc823f5`,
   `own_tag=74b7a2e9898e0b51ee3058a9cc4ede4b49d337b8fe266276686eaa7203ecabc1`,
   `peer_tag=c793f0d19ca4a3c907f3ce2c21793f198727a78bc5cd524be8996ee14762b3f2`.
   Additionally, an independently coded synthetic role-A frame
   (A-send `Kb[0..32]`, counter 0) was fed back as `rust-out.json`: the probe
   reported `decrypt_frame_from_a: PASS`, exit 0, and A/B keys cross-matched.

The real Rust interop comparison (Rust role-A probe with its fixed scalar)
is run by the main agent afterwards.

## Spec ambiguities / notes found

1. **HKDF salt `None` vs `b""`**: RustCrypto `Hkdf::new(None, ..)` (`pake.rs`
   EasyTransfer derivations) vs `Hkdf::new(Some(b""), ..)` (spake2 pw scalar)
   look different but are byte-identical: both make the HMAC key a
   zero-padded empty/zeros key for SHA-256. noble likewise. The probe passes
   an explicit empty salt everywhere.
2. **`Xbytes` in the `K` transcript**: task text says `Xbytes`; the crate
   hashes the raw received element bytes (`hash_ab(..., &msg2[1..], ...)`),
   not a re-compression of the decompressed point. Identical for canonical
   encodings (what both dalek and noble accept here); the probe follows the
   crate (raw bytes).
3. **Scalar 0 / ≥ L**: dalek accepts both; noble v2 `multiply` rejects both.
   Handled by reducing mod `L` and special-casing 0 → identity (fixed test
   scalars are non-zero, so this is robustness, not behaviour change).
4. **Point decoding strictness**: noble `fromBytes` vs dalek `decompress`
   may differ on exotic non-canonical/torsion inputs. All SPAKE2 elements
   here (`M`, `N`, `X`, `Y`) are prime-order points, so this does not affect
   the probe; a production browser receiver should still treat decode
   failure as a hard error (the probe does).
5. **`frame_from_a` plaintext**: assumed to be the same 1000-byte `i % 251`
   pattern as `frame_self` (per task); the probe enforces length 1000 and
   the exact pattern, with the first mismatch reported in the FAIL string.
6. **Poll budget semantics**: `PROBE_POLL_MS` (added) applies per stage, not
   total. Default 120 000 ms per stage.
