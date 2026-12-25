//! DjVu BZZ decompressor (Burrows-Wheeler Transform + adaptive MTF + ZP'-Coder, Appendix 4).

use yomiri_models::{YomiriError, YomiriResult};

use super::zp::ZpDecoder;

const FREQMAX: usize = 4;
const CTXIDS: usize = 3;
const MAX_BLOCK_BYTES: usize = 4096 * 1024;
const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;

fn decode_raw(zp: &mut ZpDecoder<'_>, bits: u32) -> YomiriResult<usize> {
    let m = 1usize << bits;
    let mut n = 1usize;
    while n < m {
        n = (n << 1) | usize::from(zp.decode_passthrough()?);
    }
    Ok(n - m)
}

fn decode_binary(
    zp: &mut ZpDecoder<'_>,
    ctx: &mut [u8],
    base: usize,
    bits: u32,
) -> YomiriResult<usize> {
    let m = 1usize << bits;
    let p = base - 1;
    let mut n = 1usize;
    while n < m {
        n = (n << 1) | usize::from(zp.decode(ctx, p + n)?);
    }
    Ok(n - m)
}

pub fn bzz_decode(data: &[u8]) -> YomiriResult<Vec<u8>> {
    let mut zp = ZpDecoder::new(data)?;
    let mut ctx = [0u8; 300];
    let mut output = Vec::new();

    loop {
        let size = decode_raw(&mut zp, 24)?;
        if size == 0 {
            break;
        }
        if size > MAX_BLOCK_BYTES {
            return Err(YomiriError::ParseError(
                "BZZ: ukuran blok melebihi batas maksimum".to_string(),
            ));
        }
        if output.len().saturating_add(size) > MAX_TOTAL_BYTES {
            return Err(YomiriError::ParseError(
                "BZZ: total output dekompresi melebihi batas aman".to_string(),
            ));
        }

        let mut fshift = 0u32;
        if zp.decode_passthrough()? != 0 {
            fshift += 1;
            if zp.decode_passthrough()? != 0 {
                fshift += 1;
            }
        }

        let mut buffer = vec![0u8; size];
        let mut mtf = [0u8; 256];
        for (i, slot) in mtf.iter_mut().enumerate() {
            *slot = i as u8;
        }
        let mut freq = [0u32; FREQMAX];
        let mut fadd: u32 = 4;
        let mut mtfno: usize = 3;
        let mut markerpos: Option<usize> = None;

        for (i, out_byte) in buffer.iter_mut().enumerate() {
            let ctxid = (CTXIDS - 1).min(mtfno);
            if zp.decode(&mut ctx, ctxid)? != 0 {
                mtfno = 0;
            } else if zp.decode(&mut ctx, CTXIDS + ctxid)? != 0 {
                mtfno = 1;
            } else if zp.decode(&mut ctx, 2 * CTXIDS)? != 0 {
                mtfno = 2 + decode_binary(&mut zp, &mut ctx, 2 * CTXIDS + 1, 1)?;
            } else if zp.decode(&mut ctx, 8)? != 0 {
                mtfno = 4 + decode_binary(&mut zp, &mut ctx, 9, 2)?;
            } else if zp.decode(&mut ctx, 12)? != 0 {
                mtfno = 8 + decode_binary(&mut zp, &mut ctx, 13, 3)?;
            } else if zp.decode(&mut ctx, 20)? != 0 {
                mtfno = 16 + decode_binary(&mut zp, &mut ctx, 21, 4)?;
            } else if zp.decode(&mut ctx, 36)? != 0 {
                mtfno = 32 + decode_binary(&mut zp, &mut ctx, 37, 5)?;
            } else if zp.decode(&mut ctx, 68)? != 0 {
                mtfno = 64 + decode_binary(&mut zp, &mut ctx, 69, 6)?;
            } else if zp.decode(&mut ctx, 132)? != 0 {
                mtfno = 128 + decode_binary(&mut zp, &mut ctx, 133, 7)?;
            } else {
                mtfno = 256;
                *out_byte = 0;
                markerpos = Some(i);
                continue;
            }

            let ch = mtf[mtfno];
            *out_byte = ch;

            fadd = fadd.wrapping_add(fadd >> fshift);
            if fadd > 0x1000_0000 {
                fadd >>= 24;
                for f in &mut freq {
                    *f >>= 24;
                }
            }
            let mut fc = fadd;
            if mtfno < FREQMAX {
                fc = fc.wrapping_add(freq[mtfno]);
            }
            let mut k = mtfno;
            while k >= FREQMAX {
                mtf[k] = mtf[k - 1];
                k -= 1;
            }
            while k > 0 && fc >= freq[k - 1] {
                mtf[k] = mtf[k - 1];
                freq[k] = freq[k - 1];
                k -= 1;
            }
            mtf[k] = ch;
            freq[k] = fc;
        }

        let Some(mpos) = markerpos else {
            return Err(YomiriError::ParseError(
                "BZZ: penanda akhir blok tidak ditemukan".to_string(),
            ));
        };
        if mpos < 1 || mpos >= size {
            return Err(YomiriError::ParseError(
                "BZZ: posisi penanda BWT tidak valid".to_string(),
            ));
        }

        // Inverse Burrows-Wheeler Transform
        let mut posn = vec![0u32; size];
        let mut count = [0u32; 256];
        for i in 0..mpos {
            let c = usize::from(buffer[i]);
            posn[i] = ((c as u32) << 24) | (count[c] & 0x00FF_FFFF);
            count[c] += 1;
        }
        for i in (mpos + 1)..size {
            let c = usize::from(buffer[i]);
            posn[i] = ((c as u32) << 24) | (count[c] & 0x00FF_FFFF);
            count[c] += 1;
        }

        let mut last = 1u32;
        for cnt in &mut count {
            let tmp = *cnt;
            *cnt = last;
            last += tmp;
        }

        let mut idx = 0usize;
        let mut out_pos = size - 1;
        while out_pos > 0 {
            if idx >= size {
                return Err(YomiriError::ParseError(
                    "BZZ: indeks BWT melampaui batas blok".to_string(),
                ));
            }
            let n = posn[idx];
            let c = (n >> 24) as usize;
            out_pos -= 1;
            buffer[out_pos] = c as u8;
            idx = (count[c] + (n & 0x00FF_FFFF)) as usize;
        }
        if idx != mpos {
            return Err(YomiriError::ParseError(
                "BZZ: verifikasi invers BWT gagal".to_string(),
            ));
        }

        output.extend_from_slice(&buffer[..size - 1]);
    }

    Ok(output)
}
