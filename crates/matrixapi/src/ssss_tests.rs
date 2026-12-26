//! Secret storage against vectors made with Python's cryptography library
//! (HKDF, AES-CTR, HMAC and PBKDF2 there; the recovery key by the spec's steps).
use super::ssss::*;
use alloc::format;
use alloc::string::String;

const KEY: [u8; 32] = {
    let mut k = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        k[i] = i as u8;
        i += 1;
    }
    k
};

fn iv() -> [u8; 16] {
    core::array::from_fn(|i| 100 + i as u8)
}

#[test]
fn key_check_and_description() {
    let s = encrypt(&KEY, "", &[0u8; 32], iv());
    assert_eq!(s.iv, "ZGVmZ2hpamtsbW5vcHFycw");
    assert_eq!(s.ciphertext, "3SWNLmsOQLKR77+ZlRkfcyiPrD5PC0ZwViRdUEH09Vg");
    assert_eq!(s.mac, "vYgQVpdK58iz0YmEq2oJZ9VVGPAzYwKn2MYF4C4PvWI");
    let d = KeyInfo::describe(&KEY, iv());
    let k = KeyInfo::parse("abc", d.as_bytes()).unwrap();
    assert!(k.check(&KEY));
    assert!(!k.check(&[1u8; 32]));
    // Padded base64, as some apps write it, is read too.
    let padded = KeyInfo { mac: format!("{}=", k.mac), ..k.clone() };
    assert!(padded.check(&KEY));
    // No check at all: any key is taken (the spec).
    assert!(KeyInfo { iv: String::new(), mac: String::new(), ..k }.check(&[9u8; 32]));
}

#[test]
fn a_secret() {
    let secret = "yMnKy8zNzs/Q0dLT1NXW19jZ2tvc3d7f4OHi4+Tl5uc=";
    let s = encrypt(&KEY, SELF_SIGNING, secret.as_bytes(), iv());
    assert_eq!(s.ciphertext, "AIm6Ug1hkhCfh7PmZ8Pnu4I7yufH2tvrJ2vYkSDc7uE4fWEjqymUuGBaUec");
    assert_eq!(s.mac, "FUNDChaVT+8IR8cKkE41kUBKGw3XhnOafY0maXfPl9k");
    assert_eq!(decrypt(&KEY, SELF_SIGNING, &s).unwrap(), secret.as_bytes());
    assert_eq!(decrypt(&KEY, MASTER, &s), None, "another name, another key");
    let body = secret_content("abc", &KEY, SELF_SIGNING, secret, iv());
    let back = parse_secret(body.as_bytes(), "abc").unwrap();
    assert_eq!(back, s);
    assert_eq!(parse_secret(body.as_bytes(), "other"), None);
}

#[test]
fn recovery_keys() {
    let rk = recovery_key(&KEY);
    assert_eq!(rk, "EsSz ykH7 LCZx 7Cae cmKD wcmY JRXi Ybtu 8iQ3 t8Ez nRwK pUY1");
    assert_eq!(parse_recovery_key(&rk), Some(KEY));
    assert_eq!(parse_recovery_key("EsSzykH7LCZx7CaecmKDwcmYJRXiYbtu8iQ3t8EznRwKpUY1\n"), Some(KEY));
    assert_eq!(parse_recovery_key("EsSz ykH7 LCZx 7Cae cmKD wcmY JRXi Ybtu 8iQ3 t8Ez nRwK pUY2"), None);
    assert_eq!(parse_recovery_key("not a key"), None);
}

#[test]
fn passphrases() {
    let k = passphrase_key("correct horse", "MmMsAlty", 1000);
    let hex: String = k.iter().map(|b| format!("{:02x}", b)).collect();
    assert_eq!(hex, "279f2ed89e4b65c8428fb2ed9a48fa41aedd1ebabb98428f5c693e5abfa20fc0");
    let info = KeyInfo::parse("k", br#"{"algorithm":"m.secret_storage.v1.aes-hmac-sha2","passphrase":{"algorithm":"m.pbkdf2","salt":"MmMsAlty","iterations":1000}}"#).unwrap();
    assert_eq!(info.passphrase, Some(("MmMsAlty".into(), 1000, 256)));
}
