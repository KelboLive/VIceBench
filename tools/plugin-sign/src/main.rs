//! Signs the companion-plugin release assets (`.asi`) with the ed25519 signing
//! key, producing the `<asset>.sig` files the app verifies at install time
//! (`src-tauri/src/plugin_install.rs`).
//!
//! Usage: `plugin-sign <input.asi> <output.sig>`
//!
//! The private key is read from the `PLUGIN_SIGNING_KEY` environment variable
//! (64 lowercase-hex characters = 32 raw bytes) and is never written to disk or
//! logged — CI passes it as a masked step env var from the repository secret.
//! The signature is written to the output path as 128 lowercase-hex characters
//! plus a trailing newline; the app hex-decodes and verifies it against the
//! public key baked into `plugin_install.rs`.
//!
//! Exit codes: `0` signed; `2` any error (missing/invalid key, missing input,
//! I/O failure, bad usage) — matching the other `tools/` scripts.

use std::env;
use std::fs;
use std::process::ExitCode;

use ed25519_dalek::{Signer, SigningKey};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("plugin-sign: {message}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() != 2 {
        return Err(format!(
            "usage: plugin-sign <input.asi> <output.sig> (got {} argument{})",
            args.len(),
            if args.len() == 1 { "" } else { "s" }
        ));
    }
    let (input, output) = (&args[0], &args[1]);

    // The key comes from the environment only, so it never lands in argv (which
    // is visible in process listings) or on disk.
    let key_hex = env::var("PLUGIN_SIGNING_KEY")
        .map_err(|_| "PLUGIN_SIGNING_KEY is not set — the signing-key secret is missing")?;
    let key_bytes = decode_hex(key_hex.trim()).ok_or("PLUGIN_SIGNING_KEY is not valid hex")?;
    let key_bytes: [u8; 32] = key_bytes
        .try_into()
        .map_err(|_| "PLUGIN_SIGNING_KEY must be exactly 32 bytes (64 hex characters)")?;
    let signing_key = SigningKey::from_bytes(&key_bytes);

    let bytes = fs::read(input).map_err(|e| format!("couldn't read {input}: {e}"))?;
    let signature = signing_key.sign(&bytes);
    let sig_hex = encode_hex(&signature.to_bytes());
    fs::write(output, format!("{sig_hex}\n"))
        .map_err(|e| format!("couldn't write {output}: {e}"))?;

    println!("signed {input} -> {output}");
    Ok(())
}

/// Lowercase hex of `bytes`. Hand-rolled (no `hex` crate) to keep this
/// security-critical crate's direct dependencies to just `ed25519-dalek`.
fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from_digit(u32::from(b >> 4), 16).expect("nibble < 16"));
        out.push(char::from_digit(u32::from(b & 0x0f), 16).expect("nibble < 16"));
    }
    out
}

/// Decodes a hex string (either case) into bytes; `None` on odd length or a
/// non-hex character. Mirrors `plugin_install.rs`'s decoder so the two agree on
/// what counts as malformed.
fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    let chars: Vec<char> = hex.chars().collect();
    if chars.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(chars.len() / 2);
    for pair in chars.chunks(2) {
        let hi = pair[0].to_digit(16)?;
        let lo = pair[1].to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use ed25519_dalek::{Signature, Verifier};

    #[test]
    fn hex_roundtrips_and_rejects_malformed_input() {
        assert_eq!(encode_hex(&[0x00, 0x0f, 0xff]), "000fff");
        assert_eq!(decode_hex("000fff"), Some(vec![0x00, 0x0f, 0xff]));
        assert_eq!(
            decode_hex("000FFF"),
            Some(vec![0x00, 0x0f, 0xff]),
            "either case"
        );
        assert_eq!(decode_hex("00f"), None, "odd length");
        assert_eq!(decode_hex("zz"), None, "non-hex");
        // encode -> decode is the identity for arbitrary bytes.
        let bytes: Vec<u8> = (0u8..=255).collect();
        assert_eq!(decode_hex(&encode_hex(&bytes)), Some(bytes));
    }

    /// The signature this crate produces must verify against the matching
    /// public key and fail on any tampering — the exact property the app relies
    /// on. Uses a deterministic test key (never the production secret).
    #[test]
    fn produced_signature_verifies_and_detects_tampering() {
        // A fixed, deterministic 32-byte stand-in for the secret key.
        let seed: [u8; 32] = {
            let mut out = [0u8; 32];
            let mut i = 0;
            while i < 32 {
                out[i] = (i as u8).wrapping_mul(31).wrapping_add(17);
                i += 1;
            }
            out
        };
        let signing_key = SigningKey::from_bytes(&seed);
        let verifying_key = signing_key.verifying_key();

        let bytes = b"plugin bytes to sign";
        let sig = signing_key.sign(bytes);
        let sig_hex = encode_hex(&sig.to_bytes());
        assert_eq!(
            sig_hex.len(),
            128,
            "a signature is 64 bytes = 128 hex chars"
        );

        // Round-trip through the hex the app would read, then verify.
        let sig_bytes: [u8; 64] = decode_hex(&sig_hex).unwrap().try_into().unwrap();
        verifying_key
            .verify(bytes, &Signature::from_bytes(&sig_bytes))
            .expect("the produced signature must verify");

        // Tampered bytes fail.
        assert!(verifying_key
            .verify(b"plugin bytes to sigN", &Signature::from_bytes(&sig_bytes))
            .is_err());

        // Tampered signature fails.
        let mut bad = sig_bytes;
        bad[0] ^= 0x01;
        assert!(verifying_key
            .verify(bytes, &Signature::from_bytes(&bad))
            .is_err());
    }
}
