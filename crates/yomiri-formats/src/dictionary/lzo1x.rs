//! Pure-Rust bounds-checked LZO1X-1 decompressor for legacy MDict `.mdx`/`.mdd` blocks
//! (`comp_type == 1`), enforcing strict output bounds to prevent decompression bombs.

use yomiri_models::{YomiriError, YomiriResult};

/// Decompresses an LZO1X-1 compressed stream with an explicit `max_output` byte cap.
pub fn decompress_lzo1x(
    input: &[u8],
    expected_len: usize,
    max_output: usize,
) -> YomiriResult<Vec<u8>> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let cap = expected_len.min(max_output);
    let mut out = Vec::with_capacity(cap.min(256 * 1024));
    let mut ip = 0usize;

    let read_byte = |ip: &mut usize| -> YomiriResult<u8> {
        let b = *input
            .get(*ip)
            .ok_or_else(|| YomiriError::ParseError("Stream LZO1X terpotong".to_string()))?;
        *ip += 1;
        Ok(b)
    };

    let copy_literals = |ip: &mut usize, out: &mut Vec<u8>, count: usize| -> YomiriResult<()> {
        if out.len().saturating_add(count) > max_output {
            return Err(YomiriError::ParseError(
                "Ukuran hasil dekompresi LZO1X melebihi batas aman".to_string(),
            ));
        }
        let end = ip
            .checked_add(count)
            .filter(|&e| e <= input.len())
            .ok_or_else(|| YomiriError::ParseError("Literal LZO1X keluar batas".to_string()))?;
        out.extend_from_slice(&input[*ip..end]);
        *ip = end;
        Ok(())
    };

    let copy_match = |out: &mut Vec<u8>, dist: usize, len: usize| -> YomiriResult<()> {
        if dist == 0 || dist > out.len() {
            return Err(YomiriError::ParseError(
                "Offset kecocokan LZO1X tidak valid".to_string(),
            ));
        }
        if out.len().saturating_add(len) > max_output {
            return Err(YomiriError::ParseError(
                "Ukuran hasil dekompresi LZO1X melebihi batas aman".to_string(),
            ));
        }
        for _ in 0..len {
            let b = out[out.len() - dist];
            out.push(b);
        }
        Ok(())
    };

    let mut t = usize::from(read_byte(&mut ip)?);
    let mut match_done = false;
    if t > 17 {
        let lit = t - 17;
        copy_literals(&mut ip, &mut out, lit)?;
        if lit < 4 {
            // match_next
            t = usize::from(read_byte(&mut ip)?);
            match_done = true;
        } else {
            t = usize::from(read_byte(&mut ip)?);
            if t < 16 {
                let dist = 1 + 0x0800 + (t >> 2) + (usize::from(read_byte(&mut ip)?) << 2);
                copy_match(&mut out, dist, 3)?;
                let trail = t & 3;
                if trail > 0 {
                    copy_literals(&mut ip, &mut out, trail)?;
                }
                t = usize::from(read_byte(&mut ip)?);
            }
            match_done = true;
        }
    }

    loop {
        if !match_done && t < 16 {
            let mut lit = t;
            if lit == 0 {
                while ip < input.len() && input[ip] == 0 {
                    lit = lit.saturating_add(255);
                    ip += 1;
                }
                lit = lit.saturating_add(15 + usize::from(read_byte(&mut ip)?));
            }
            copy_literals(&mut ip, &mut out, lit + 3)?;

            t = usize::from(read_byte(&mut ip)?);
            if t < 16 {
                let dist = 1 + 0x0800 + (t >> 2) + (usize::from(read_byte(&mut ip)?) << 2);
                copy_match(&mut out, dist, 3)?;
                let trail = t & 3;
                if trail > 0 {
                    copy_literals(&mut ip, &mut out, trail)?;
                }
                t = usize::from(read_byte(&mut ip)?);
            }
        }
        match_done = false;

        loop {
            let (dist, len, trail) = if t >= 64 {
                let dist = 1 + ((t >> 2) & 7) + (usize::from(read_byte(&mut ip)?) << 3);
                let len = (t >> 5) - 1 + 2;
                (dist, len, t & 3)
            } else if t >= 32 {
                let mut len = t & 31;
                if len == 0 {
                    while ip < input.len() && input[ip] == 0 {
                        len = len.saturating_add(255);
                        ip += 1;
                    }
                    len = len.saturating_add(31 + usize::from(read_byte(&mut ip)?));
                }
                let b0 = usize::from(read_byte(&mut ip)?);
                let b1 = usize::from(read_byte(&mut ip)?);
                let dist = 1 + (b0 >> 2) + (b1 << 6);
                (dist, len + 2, b0 & 3)
            } else if t >= 16 {
                let mut dist = (t & 8) << 11;
                let mut len = t & 7;
                if len == 0 {
                    while ip < input.len() && input[ip] == 0 {
                        len = len.saturating_add(255);
                        ip += 1;
                    }
                    len = len.saturating_add(7 + usize::from(read_byte(&mut ip)?));
                }
                let b0 = usize::from(read_byte(&mut ip)?);
                let b1 = usize::from(read_byte(&mut ip)?);
                dist += (b0 >> 2) + (b1 << 6);
                if dist == 0 {
                    return Ok(out);
                }
                dist += 0x4000;
                (dist, len + 2, b0 & 3)
            } else {
                let dist = 1 + (t >> 2) + (usize::from(read_byte(&mut ip)?) << 2);
                (dist, 2, t & 3)
            };

            copy_match(&mut out, dist, len)?;

            if trail == 0 {
                t = usize::from(read_byte(&mut ip)?);
                break;
            }
            copy_literals(&mut ip, &mut out, trail)?;
            t = usize::from(read_byte(&mut ip)?);
        }
    }
}
