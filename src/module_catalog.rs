//! Signed card of a module: one line with its version, SHA-256 and texts, and the signature of that line.
use crate::module_api::{pair, valid_id, Card};
use crate::module_download::{asset_url, hash_bytes, valid_version};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
type Handle = *mut c_void;

const PUBLIC_KEY: &[u8; 72] = include_bytes!("module-catalog-public.bin");
pub const MAX_BYTES: u64 = 1024;

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(algorithm: *mut Handle, id: *const u16, implementation: *const u16, flags: u32) -> i32;
    fn BCryptImportKeyPair(algorithm: Handle, import_key: Handle, blob_type: *const u16, key: *mut Handle, input: *const u8, input_size: u32, flags: u32) -> i32;
    fn BCryptVerifySignature(key: Handle, padding: *const c_void, hash: *const u8, hash_len: u32, signature: *const u8, signature_len: u32, flags: u32) -> i32;
    fn BCryptDestroyKey(key: Handle) -> i32;
    fn BCryptCloseAlgorithmProvider(algorithm: Handle, flags: u32) -> i32;
}
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
fn hex(s: &str, n: usize) -> Option<Vec<u8>> {
    if s.len() != n * 2 || !s.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    (0..n).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()).collect()
}
fn verify(line: &[u8], signature: &[u8], public: &[u8; 72]) -> Result<(), String> {
    let hash = hex(&hash_bytes(line)?, 32).ok_or("Hash encoding")?;
    let (mut algorithm, mut key) = (null_mut(), null_mut());
    // SAFETY: valid output and a null-terminated algorithm name, alive during the call.
    if unsafe { BCryptOpenAlgorithmProvider(&mut algorithm, wide("ECDSA_P256").as_ptr(), null(), 0) } < 0 { return Err("Cannot open ECDSA".into()); }
    // SAFETY: open provider, valid output, and the public key with its exact size.
    let imported = unsafe { BCryptImportKeyPair(algorithm, null_mut(), wide("ECCPUBLICBLOB").as_ptr(), &mut key, public.as_ptr(), public.len() as u32, 0) } >= 0;
    // SAFETY: imported key and both buffers with their exact sizes; the key is destroyed once, after its only use.
    let valid = imported && unsafe {
        let result = BCryptVerifySignature(key, null(), hash.as_ptr(), hash.len() as u32, signature.as_ptr(), signature.len() as u32, 0);
        BCryptDestroyKey(key);
        result >= 0
    };
    // SAFETY: closes once the provider opened above; its key no longer exists.
    unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
    if valid { Ok(()) } else { Err("Invalid signature".into()) }
}

/// A verified card. `bytes` is the original text, which is kept next to the installed module.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub card: Card, pub hash: String, pub bytes: Vec<u8> }
impl Entry {
    pub fn url(&self) -> String { asset_url(&self.card.id, &self.card.version) }
}
pub fn parse(id: &str, bytes: &[u8]) -> Result<Entry, String> { parse_with(id, bytes, PUBLIC_KEY) }
fn parse_with(id: &str, bytes: &[u8], public: &[u8; 72]) -> Result<Entry, String> {
    if bytes.len() as u64 > MAX_BYTES || !valid_id(id) { return Err("Invalid card".into()); }
    let text = std::str::from_utf8(bytes).map_err(|_| "Invalid card encoding")?;
    let mut lines = text.lines();
    let line = lines.next().ok_or("Missing card")?;
    let signature = lines.next().and_then(|s| hex(s, 64)).ok_or("Missing signature")?;
    if lines.next().is_some() { return Err("Unexpected lines in the card".into()); }
    verify(line.as_bytes(), &signature, public)?;
    let mut fields = line.splitn(5, ' ');
    let mut next = || fields.next().ok_or("Incomplete card");
    if next()? != "TASKMON-CATALOG/2" { return Err("Unknown card format".into()); }
    let (card_id, version, hash, texts) = (next()?, next()?, next()?, next()?);
    // The signature also covers the identifier: a card cannot be used for another module.
    if card_id != id || !valid_version(version) || hex(hash, 32).is_none() { return Err("Invalid card".into()); }
    let texts: Vec<_> = texts.split('|').collect();
    let [name_en, name_es, about_en, about_es] = texts[..] else { return Err("Invalid card texts".into()) };
    let card = Card { id: id.into(), version: version.into(), name: pair(&format!("{name_en}|{name_es}"), 20), about: pair(&format!("{about_en}|{about_es}"), 120) };
    Ok(Entry { card, hash: hash.to_lowercase(), bytes: bytes.to_vec() })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    // Cards signed with a key made only for these tests (tools/test-cards.py).
    pub const KEY: &[u8; 72] = include_bytes!("../tests/cards/public.bin");
    pub const CLOCK: &[u8] = include_bytes!("../tests/cards/clock.txt");
    pub const CLOCK_NEXT: &[u8] = include_bytes!("../tests/cards/clock-next.txt");
    pub fn parse_test(id: &str, bytes: &[u8]) -> Result<Entry, String> { parse_with(id, bytes, KEY) }

    #[test] fn authentic_and_tampered() {
        let entry = parse_test("clock", CLOCK).unwrap();
        assert_eq!((entry.card.version.as_str(), entry.card.name[1].as_str()), ("1.0.0", "Reloj"));
        assert!(entry.url().ends_with("/clock-v1.0.0/taskmon-module-clock-v1.0.0-windows-x64.exe"));
        assert!(parse_test("disk", CLOCK).is_err(), "a card is only valid for its own module");
        assert!(parse("clock", CLOCK).is_err(), "the program does not accept the key of the tests");
        for at in [3, 25, 40, 110] { let mut bad = CLOCK.to_vec(); bad[at] ^= 1; assert!(parse_test("clock", &bad).is_err()); }
        assert!(parse_test("clock", &[CLOCK, b"more\n"].concat()).is_err());
    }
    #[test] fn published_cards_are_valid_with_the_key_of_the_program() {
        let disk = parse("disk", include_bytes!("../modules-src/catalog/v2/disk.txt")).unwrap();
        assert_eq!(disk.card.name[1], "Disco");
        assert!(parse("network", include_bytes!("../modules-src/catalog/v2/network.txt")).is_ok());
        assert!(parse("icons", include_bytes!("../modules-src/catalog/v2/icons.txt")).is_ok());
    }
    #[test] fn cards_of_0_7_are_not_valid_but_the_key_is_the_same() {
        let old = include_bytes!("../modules-src/catalog/disk.txt");
        assert_eq!(parse("disk", old).unwrap_err(), "Unknown card format");
        let mut bad = old.to_vec(); bad[15] ^= 1;
        assert_eq!(parse("disk", &bad).unwrap_err(), "Invalid signature");
    }
}
