use super::*;
use ring::{
    aead::*,
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
pub type Key = [u8; 32];
pub const CHUNK: u64 = 1024 * 1024;
pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    SystemRandom::new().fill(&mut b).expect("system RNG");
    b
}
fn aes(k: &Key) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, k).unwrap())
}
pub fn seal(k: &Key, data: &[u8]) -> Vec<u8> {
    let iv = random::<12>();
    let mut v = Vec::with_capacity(data.len() + 28);
    v.extend_from_slice(&iv);
    v.extend_from_slice(data);
    let tag = aes(k)
        .seal_in_place_separate_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut v[12..])
        .unwrap();
    v.extend_from_slice(tag.as_ref());
    v
}
pub fn open(k: &Key, data: &[u8]) -> Result<Vec<u8>> {
    ensure!(data.len() >= 28, "Truncated encrypted record");
    let mut v = data[12..].to_vec();
    let out = aes(k)
        .open_in_place(
            Nonce::try_assume_unique_for_key(&data[..12]).unwrap(),
            Aad::empty(),
            &mut v,
        )
        .map_err(|_| anyhow!("Incorrect key or damaged data"))?;
    let len = out.len();
    v.truncate(len);
    Ok(v)
}
pub fn recover(b: &[u8], password: &str) -> Result<(usize, Key)> {
    ensure!(
        b.len() > 28 && b.starts_with(b"TDKB") && matches!(b[4], 1 | 2),
        "Invalid key backup"
    );
    let pos = if b[4] == 2 { 6 } else { 5 };
    let scope = if pos == 6 { b[5] as usize } else { 0 };
    ensure!(scope <= 1, "Unknown key scope");
    let rounds = u32::from_be_bytes(b[pos..pos + 4].try_into()?);
    ensure!((10000..=10000000).contains(&rounds), "Invalid KDF");
    let skip = u16::from_be_bytes(b[pos + 20..pos + 22].try_into()?) as usize;
    ensure!(
        skip <= 512 && b.len() == pos + 22 + skip + 60,
        "Malformed key backup"
    );
    let mut k = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        rounds.try_into()?,
        &b[pos + 4..pos + 20],
        password.as_bytes(),
        &mut k,
    );
    Ok((scope, open(&k, &b[pos + 22 + skip..])?[..].try_into()?))
}
fn params(salt: &[u8], i: u32, last: bool) -> (Nonce, Aad<Vec<u8>>) {
    let ix = i.to_be_bytes();
    let n = Nonce::try_assume_unique_for_key(&[salt, &ix].concat()).unwrap();
    (
        n,
        Aad::from([&[0, 0, 0, 1][..], &ix, &[last as u8]].concat()),
    )
}
pub fn frame(k: &Key, h: &[u8], i: u32, last: bool, b: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        h.len() == 13 && h.starts_with(b"TDE1\x01") && b.len() >= 20,
        "Invalid encrypted frame"
    );
    let marker = u32::from_be_bytes(b[..4].try_into()?);
    ensure!(
        (marker >> 31 != 0) == last && (marker & 0x7fffffff) as usize == b.len() - 4,
        "Invalid frame length or final flag"
    );
    let (iv, aad) = params(&h[5..], i, last);
    let mut v = b[4..].to_vec();
    let plain = aes(k)
        .open_in_place(iv, aad, &mut v)
        .map_err(|_| anyhow!("File integrity check failed"))?;
    Ok(plain.to_vec())
}
pub fn encrypt_stream(
    k: &Key,
    input: &mut impl Read,
    size: u64,
    out: &mut impl Write,
) -> Result<()> {
    let salt = random::<8>();
    out.write_all(b"TDE1\x01")?;
    out.write_all(&salt)?;
    let mut buf = Vec::with_capacity(CHUNK as usize + 16);
    let mut left = size;
    let mut index = 0;
    loop {
        let n = left.min(CHUNK);
        buf.resize(n as usize, 0);
        input.read_exact(&mut buf)?;
        left -= n;
        let (iv, aad) = params(&salt, index, left == 0);
        aes(k).seal_in_place_append_tag(iv, aad, &mut buf).unwrap();
        let marker = buf.len() as u32 | if left == 0 { 1 << 31 } else { 0 };
        out.write_all(&marker.to_be_bytes())?;
        out.write_all(&buf)?;
        if left == 0 {
            break;
        }
        index += 1;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_records_are_compatible_with_previous_releases() {
        let k = [71; 32];
        let iv = [18; 12];
        let mut data = b"file index".to_vec();
        aes(&k)
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut data)
            .unwrap();
        let old = [iv.as_slice(), &data].concat();
        let new = seal(&k, b"file index");
        for record in [old, new] {
            assert_eq!(open(&k, &record).unwrap(), b"file index");
            assert_eq!(record.len(), 28 + b"file index".len());
        }
    }
    #[test]
    fn frames() {
        let k = random();
        for n in [0, 1, 1048576, 1048577] {
            let data = vec![77; n];
            let mut enc = vec![];
            encrypt_stream(&k, &mut data.as_slice(), n as u64, &mut enc).unwrap();
            let (h, frames) = enc.split_at(13);
            let mut decoded = vec![];
            for (i, b) in frames.chunks(CHUNK as usize + 20).enumerate() {
                decoded.extend(frame(&k, h, i as u32, (i + 1) * CHUNK as usize >= n, b).unwrap())
            }
            assert_eq!(decoded.len(), n);
            assert!(data == decoded);
            *enc.last_mut().unwrap() ^= 1;
            assert!(frame(&k, &enc[..13], 0, true, &enc[13..]).is_err())
        }
    }
    #[test]
    fn wrapped() {
        for version in [1, 2] {
            let mut b = b"TDKB".to_vec();
            b.push(version);
            if version == 2 {
                b.push(1)
            }
            let salt = [9u8; 16];
            b.extend(600000u32.to_be_bytes());
            b.extend(salt);
            b.extend([0, 0]);
            let mut k = [0; 32];
            pbkdf2::derive(
                pbkdf2::PBKDF2_HMAC_SHA256,
                600000.try_into().unwrap(),
                &salt,
                b"example",
                &mut k,
            );
            b.extend(seal(&k, &[4; 32]));
            assert_eq!(
                recover(&b, "example").unwrap(),
                ((version - 1) as usize, [4; 32])
            );
            assert!(recover(&b, "wrong").is_err());
        }
    }
}
