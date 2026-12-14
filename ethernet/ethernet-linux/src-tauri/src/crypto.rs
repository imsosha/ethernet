#[cfg(any(not(target_os = "windows"), test))]
use base64::Engine;
use serde_json::Value;

// --- Pure-Rust SHA-256, HMAC-SHA256 & RFC 8439 ChaCha20 for cross-platform secret protection ---

#[cfg(any(not(target_os = "windows"), test))]
mod aead {
    use super::Engine;

    const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut block_key = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha256(key);
        block_key[..32].copy_from_slice(&hashed);
    } else {
        block_key[..key.len()].copy_from_slice(key);
    }

    let mut o_pad = [0x5cu8; 64];
    let mut i_pad = [0x36u8; 64];
    for i in 0..64 {
        o_pad[i] ^= block_key[i];
        i_pad[i] ^= block_key[i];
    }

    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&i_pad);
    inner.extend_from_slice(data);
    let inner_hash = sha256(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    outer.extend_from_slice(&o_pad);
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

#[inline]
fn quarter_round(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    state[a] = state[a].wrapping_add(state[b]);
    state[d] = (state[d] ^ state[a]).rotate_left(16);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_left(12);
    state[a] = state[a].wrapping_add(state[b]);
    state[d] = (state[d] ^ state[a]).rotate_left(8);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_left(7);
}

pub fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut state = [0u32; 16];
    state[0] = 0x61707865;
    state[1] = 0x3320646e;
    state[2] = 0x79622d32;
    state[3] = 0x6b206574;
    for i in 0..8 {
        state[4 + i] = u32::from_le_bytes([key[i * 4], key[i * 4 + 1], key[i * 4 + 2], key[i * 4 + 3]]);
    }
    state[12] = counter;
    for i in 0..3 {
        state[13 + i] = u32::from_le_bytes([
            nonce[i * 4],
            nonce[i * 4 + 1],
            nonce[i * 4 + 2],
            nonce[i * 4 + 3],
        ]);
    }
    let initial = state;
    for _ in 0..10 {
        quarter_round(&mut state, 0, 4, 8, 12);
        quarter_round(&mut state, 1, 5, 9, 13);
        quarter_round(&mut state, 2, 6, 10, 14);
        quarter_round(&mut state, 3, 7, 11, 15);
        quarter_round(&mut state, 0, 5, 10, 15);
        quarter_round(&mut state, 1, 6, 11, 12);
        quarter_round(&mut state, 2, 7, 8, 13);
        quarter_round(&mut state, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        let word = state[i].wrapping_add(initial[i]);
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn chacha20_xor(key: &[u8; 32], nonce: &[u8; 12], counter: u32, input: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; input.len()];
    let mut blk_counter = counter;
    for (idx, chunk) in input.chunks(64).enumerate() {
        let stream = chacha20_block(key, blk_counter, nonce);
        for i in 0..chunk.len() {
            out[idx * 64 + i] = chunk[i] ^ stream[i];
        }
        blk_counter = blk_counter.wrapping_add(1);
    }
    out
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

pub fn seal_with_key(master_key: &[u8; 32], nonce: &[u8; 12], plaintext: &[u8]) -> String {
    let enc_key = hmac_sha256(master_key, b"eth-proxy-enc-v1");
    let mac_key = hmac_sha256(master_key, b"eth-proxy-mac-v1");
    let ct = chacha20_xor(&enc_key, nonce, 1, plaintext);

    let mut mac_input = Vec::with_capacity(12 + ct.len() + 6);
    mac_input.extend_from_slice(b"eth-v1");
    mac_input.extend_from_slice(nonce);
    mac_input.extend_from_slice(&ct);
    let tag = hmac_sha256(&mac_key, &mac_input);

    let b64 = base64::engine::general_purpose::STANDARD;
    format!(
        "enc:eth-v1:{}:{}:{}",
        b64.encode(nonce),
        b64.encode(tag),
        b64.encode(&ct)
    )
}

pub fn open_with_key(master_key: &[u8; 32], token: &str) -> Result<Vec<u8>, String> {
    let rest = token
        .strip_prefix("enc:eth-v1:")
        .ok_or_else(|| "Unsupported secret format".to_string())?;
    let parts: Vec<&str> = rest.split(':').collect();
    if parts.len() != 3 {
        return Err("Malformed encrypted secret".to_string());
    }
    let b64 = base64::engine::general_purpose::STANDARD;
    let nonce_vec = b64.decode(parts[0]).map_err(|e| e.to_string())?;
    let tag_vec = b64.decode(parts[1]).map_err(|e| e.to_string())?;
    let ct = b64.decode(parts[2]).map_err(|e| e.to_string())?;
    if nonce_vec.len() != 12 || tag_vec.len() != 32 {
        return Err("Invalid nonce or tag length".to_string());
    }
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&nonce_vec);

    let enc_key = hmac_sha256(master_key, b"eth-proxy-enc-v1");
    let mac_key = hmac_sha256(master_key, b"eth-proxy-mac-v1");
    let mut mac_input = Vec::with_capacity(12 + ct.len() + 6);
    mac_input.extend_from_slice(b"eth-v1");
    mac_input.extend_from_slice(&nonce);
    mac_input.extend_from_slice(&ct);
    let expected_tag = hmac_sha256(&mac_key, &mac_input);

    if !ct_eq(&expected_tag, &tag_vec) {
        return Err("Encrypted secret integrity check failed".to_string());
    }
    Ok(chacha20_xor(&enc_key, &nonce, 1, &ct))
}
}

#[cfg(target_os = "windows")]
mod platform {
    use base64::Engine;
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    const DPAPI_ENTROPY_V2: &[u8] = b"org.ethernet.desktop.dpapi.v2";

    pub fn encrypt_secret(plain: &str) -> Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let bytes = plain.as_bytes();
        let mut in_blob = DataBlob {
            cb_data: bytes.len() as u32,
            pb_data: bytes.as_ptr() as *mut u8,
        };
        let entropy_blob = DataBlob {
            cb_data: DPAPI_ENTROPY_V2.len() as u32,
            pb_data: DPAPI_ENTROPY_V2.as_ptr() as *mut u8,
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &mut in_blob,
                null(),
                &entropy_blob,
                null_mut(),
                null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err("DPAPI CryptProtectData failed".to_string());
        }
        let protected = unsafe {
            let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
            let out = slice.to_vec();
            LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
            out
        };
        Ok(format!(
            "enc:dpapi:v2:{}",
            base64::engine::general_purpose::STANDARD.encode(protected)
        ))
    }

    pub fn decrypt_secret(encoded: &str) -> Result<String, String> {
        let (b64_str, use_v2_entropy) = if let Some(rest) = encoded.strip_prefix("enc:dpapi:v2:") {
            (rest, true)
        } else if let Some(rest) = encoded.strip_prefix("enc:dpapi:v1:") {
            (rest, false)
        } else {
            return Ok(encoded.to_string());
        };
        let mut raw = base64::engine::general_purpose::STANDARD
            .decode(b64_str)
            .map_err(|e| e.to_string())?;
        let in_blob = DataBlob {
            cb_data: raw.len() as u32,
            pb_data: raw.as_mut_ptr(),
        };
        let entropy_blob = DataBlob {
            cb_data: DPAPI_ENTROPY_V2.len() as u32,
            pb_data: DPAPI_ENTROPY_V2.as_ptr() as *mut u8,
        };
        let entropy_ptr = if use_v2_entropy { &entropy_blob as *const DataBlob } else { null() };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                null_mut(),
                entropy_ptr,
                null_mut(),
                null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pb_data.is_null() {
            return Err("DPAPI CryptUnprotectData failed".to_string());
        }
        let plain = unsafe {
            let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
            let out = String::from_utf8(slice.to_vec()).map_err(|e| e.to_string());
            LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
            out
        }?;
        Ok(plain)
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::aead::{open_with_key, seal_with_key};
    #[cfg(any(not(target_os = "windows"), test))]
use base64::Engine;
    use std::fs::{self, OpenOptions};
    use std::io::{Read, Write};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, OnceLock};

    static MASTER_KEY_CACHE: OnceLock<Mutex<Option<[u8; 32]>>> = OnceLock::new();

    fn random_bytes(buf: &mut [u8]) -> Result<(), String> {
        let mut f = fs::File::open("/dev/urandom").map_err(|e| e.to_string())?;
        f.read_exact(buf).map_err(|e| e.to_string())
    }

    fn keyfile_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|h| PathBuf::from(h).join(".local").join("share"))
            })?;
        Some(base.join("org.ethernet.desktop").join(".master.key"))
    }

    fn try_secret_tool_lookup() -> Option<[u8; 32]> {
        let out = Command::new("secret-tool")
            .args(["lookup", "service", "org.ethernet.desktop", "account", "proxy-master-key"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let b64 = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
        if bytes.len() == 32 {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Some(key);
        }
        None
    }

    fn try_secret_tool_store(key: &[u8; 32]) -> bool {
        let b64 = base64::engine::general_purpose::STANDARD.encode(key);
        let Ok(mut child) = Command::new("secret-tool")
            .args([
                "store",
                "--label=Ethernet Proxy Key",
                "service",
                "org.ethernet.desktop",
                "account",
                "proxy-master-key",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(b64.as_bytes());
        }
        child.wait().map_or(false, |s| s.success())
    }

    fn get_or_init_master_key() -> Result<[u8; 32], String> {
        let lock = MASTER_KEY_CACHE.get_or_init(|| Mutex::new(None));
        let mut guard = lock.lock().map_err(|e| e.to_string())?;
        if let Some(k) = *guard {
            return Ok(k);
        }

        if let Some(k) = try_secret_tool_lookup() {
            *guard = Some(k);
            return Ok(k);
        }

        if let Some(path) = keyfile_path() {
            if path.exists() {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(raw.trim()) {
                        if bytes.len() == 32 {
                            let mut k = [0u8; 32];
                            k.copy_from_slice(&bytes);
                            if try_secret_tool_store(&k) {
                                let _ = fs::remove_file(&path);
                            }
                            *guard = Some(k);
                            return Ok(k);
                        }
                    }
                }
            }
        }

        let mut k = [0u8; 32];
        random_bytes(&mut k)?;
        if !try_secret_tool_store(&k) {
            if let Some(path) = keyfile_path() {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                    let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
                }
                let b64 = base64::engine::general_purpose::STANDARD.encode(k);
                if let Ok(mut f) = OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&path) {
                    let _ = f.write_all(b64.as_bytes());
                }
            }
        }

        *guard = Some(k);
        Ok(k)
    }

    pub fn encrypt_secret(plain: &str) -> Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let key = get_or_init_master_key()?;
        let mut nonce = [0u8; 12];
        random_bytes(&mut nonce)?;
        Ok(seal_with_key(&key, &nonce, plain.as_bytes()))
    }

    pub fn decrypt_secret(encoded: &str) -> Result<String, String> {
        if !encoded.starts_with("enc:eth-v1:") {
            return Ok(encoded.to_string());
        }
        let key = get_or_init_master_key()?;
        let plain = open_with_key(&key, encoded)?;
        String::from_utf8(plain).map_err(|e| e.to_string())
    }
}

pub fn encrypt_secret(plain: &str) -> Result<String, String> {
    if plain.is_empty() || plain.starts_with("enc:") {
        return Ok(plain.to_string());
    }
    platform::encrypt_secret(plain)
}

pub fn decrypt_secret(encoded: &str) -> Result<String, String> {
    if encoded.is_empty() || !encoded.starts_with("enc:") {
        return Ok(encoded.to_string());
    }
    platform::decrypt_secret(encoded)
}

pub fn transform_settings_secrets(val: &mut Value, encrypt: bool) {
    let Some(proxies) = val
        .get_mut("proxySettings")
        .and_then(|ps| ps.get_mut("proxies"))
        .and_then(|arr| arr.as_array_mut())
    else {
        return;
    };

    for proxy in proxies {
        let Some(auth) = proxy.get_mut("auth").and_then(|a| a.as_object_mut()) else {
            continue;
        };
        if let Some(pass) = auth.get("password").and_then(|v| v.as_str()).map(str::to_string) {
            if pass.is_empty() {
                continue;
            }
            let updated = if encrypt {
                encrypt_secret(&pass).ok()
            } else {
                decrypt_secret(&pass).ok()
            };
            if let Some(next_pass) = updated {
                auth.insert("password".to_string(), Value::String(next_pass));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::aead::{chacha20_block, open_with_key, seal_with_key};
    use super::*;

    #[test]
    fn rfc8439_chacha20_block_vector() {
        let key: [u8; 32] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07,
            0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
            0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17,
            0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
        ];
        let nonce: [u8; 12] = [0x00, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x4a, 0x00, 0x00, 0x00, 0x00];
        let block = chacha20_block(&key, 1, &nonce);
        assert_eq!(
            &block[0..8],
            &[0x10, 0xf1, 0xe7, 0xe4, 0xd1, 0x3b, 0x59, 0x15]
        );
    }

    #[test]
    fn linux_aead_roundtrip_and_tamper_detection() {
        let key = [0x42u8; 32];
        let nonce = [0x24u8; 12];
        let sealed = seal_with_key(&key, &nonce, b"s3cr3t-proxy-pass");
        assert!(sealed.starts_with("enc:eth-v1:"));
        assert_eq!(open_with_key(&key, &sealed).unwrap(), b"s3cr3t-proxy-pass");

        let mut tampered = sealed.clone();
        let last = if tampered.ends_with('A') { 'B' } else { 'A' };
        tampered.pop();
        tampered.push(last);
        assert!(open_with_key(&key, &tampered).is_err());
    }

    #[test]
    fn settings_secret_roundtrip_on_current_os() {
        let mut settings = serde_json::json!({
            "proxySettings": {
                "enabled": true,
                "proxies": [{
                    "id": "p1",
                    "server": "127.0.0.1",
                    "port": 1080,
                    "auth": { "username": "alice", "password": "hunter2-password" }
                }]
            }
        });
        transform_settings_secrets(&mut settings, true);
        let stored = settings["proxySettings"]["proxies"][0]["auth"]["password"].as_str().unwrap();
        assert!(stored.starts_with("enc:"), "expected encrypted value, got {}", stored);
        #[cfg(target_os = "windows")]
        assert!(stored.starts_with("enc:dpapi:v2:"), "expected v2 entropy DPAPI prefix, got {}", stored);
        assert_ne!(stored, "hunter2-password");

        transform_settings_secrets(&mut settings, false);
        let restored = settings["proxySettings"]["proxies"][0]["auth"]["password"].as_str().unwrap();
        assert_eq!(restored, "hunter2-password");
    }
}
