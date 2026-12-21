//! Pure-Rust RIPEMD-128 implementation used solely for MDict v2.0 `encrypt & 2`
//! key-block-info obfuscation decoding (zero external C or extra crypto crates).

#[allow(clippy::many_single_char_names)]
#[must_use]
pub fn ripemd128(input: &[u8]) -> [u8; 16] {
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut h: [u32; 4] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];

    const RL: [usize; 64] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 7, 4, 13, 1, 10, 6, 15, 3, 12, 0, 9,
        5, 2, 14, 11, 8, 3, 10, 14, 4, 9, 15, 8, 1, 2, 7, 0, 6, 13, 11, 5, 12, 1, 9, 11, 10, 0, 8,
        12, 4, 13, 3, 7, 15, 14, 5, 6, 2,
    ];
    const RR: [usize; 64] = [
        5, 14, 7, 0, 9, 2, 11, 4, 13, 6, 15, 8, 1, 10, 3, 12, 6, 11, 3, 7, 0, 13, 5, 10, 14, 15, 8,
        12, 4, 9, 1, 2, 15, 5, 1, 3, 7, 14, 6, 9, 11, 8, 12, 2, 10, 0, 4, 13, 8, 6, 4, 1, 3, 11,
        15, 0, 5, 12, 2, 13, 9, 7, 10, 14,
    ];
    const SL: [u32; 64] = [
        11, 14, 15, 12, 5, 8, 7, 9, 11, 13, 14, 15, 6, 7, 9, 8, 7, 6, 8, 13, 11, 9, 7, 15, 7, 12,
        15, 9, 11, 7, 13, 12, 11, 13, 6, 7, 14, 9, 13, 15, 14, 8, 13, 6, 5, 12, 7, 5, 11, 12, 14,
        15, 14, 15, 9, 8, 9, 14, 5, 6, 8, 6, 5, 12,
    ];
    const SR: [u32; 64] = [
        8, 9, 9, 11, 13, 15, 15, 5, 7, 7, 8, 11, 14, 14, 12, 6, 9, 13, 15, 7, 12, 8, 9, 11, 7, 7,
        12, 7, 6, 15, 13, 11, 9, 7, 15, 11, 8, 6, 6, 14, 12, 13, 5, 14, 13, 13, 7, 5, 15, 5, 8, 11,
        14, 14, 6, 14, 6, 9, 12, 9, 12, 5, 15, 8,
    ];

    for chunk in msg.as_chunks::<64>().0 {
        let mut x = [0u32; 16];
        for (i, w) in x.iter_mut().enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *w = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }

        let (mut al, mut bl, mut cl, mut dl) = (h[0], h[1], h[2], h[3]);
        let (mut ar, mut br, mut cr, mut dr) = (h[0], h[1], h[2], h[3]);

        for j in 0..64 {
            let (fl, kl) = match j {
                0..=15 => (bl ^ cl ^ dl, 0x0000_0000u32),
                16..=31 => ((bl & cl) | (!bl & dl), 0x5A82_7999),
                32..=47 => ((bl | !cl) ^ dl, 0x6ED9_EBA1),
                _ => ((bl & dl) | (cl & !dl), 0x8F1B_BCDC),
            };
            let t = al
                .wrapping_add(fl)
                .wrapping_add(x[RL[j]])
                .wrapping_add(kl)
                .rotate_left(SL[j]);
            al = dl;
            dl = cl;
            cl = bl;
            bl = t;

            let (fr, kr) = match j {
                0..=15 => ((br & dr) | (cr & !dr), 0x50A2_8BE6u32),
                16..=31 => ((br | !cr) ^ dr, 0x5C4D_D124),
                32..=47 => ((br & cr) | (!br & dr), 0x6D70_3EF3),
                _ => (br ^ cr ^ dr, 0x0000_0000),
            };
            let tr = ar
                .wrapping_add(fr)
                .wrapping_add(x[RR[j]])
                .wrapping_add(kr)
                .rotate_left(SR[j]);
            ar = dr;
            dr = cr;
            cr = br;
            br = tr;
        }

        let t = h[1].wrapping_add(cl).wrapping_add(dr);
        h[1] = h[2].wrapping_add(dl).wrapping_add(ar);
        h[2] = h[3].wrapping_add(al).wrapping_add(br);
        h[3] = h[0].wrapping_add(bl).wrapping_add(cr);
        h[0] = t;
    }

    let mut out = [0u8; 16];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_standard_ripemd128_test_vectors() {
        assert_eq!(
            hex::encode(ripemd128(b"")),
            "cdf26213a150dc3ecb610f18f6b38b46"
        );
        assert_eq!(
            hex::encode(ripemd128(b"abc")),
            "c14a12199c66e4ba84636b0f69144c77"
        );
        assert_eq!(
            hex::encode(ripemd128(b"abcdefghijklmnopqrstuvwxyz")),
            "fd2aa607f71dc8f510714922b371834e"
        );
    }
}
