//! DjVu IW44 wavelet image decoder (`BG44` / `FG44` / `TH44`, DjVu Spec Appendix 1).
//!
//! Includes the luminance polarity fix for grayscale IW44 (`(128 + y).clamp(0, 255)`),
//! matching YCbCr neutral chroma (`Cb=0, Cr=0 -> Y + 128`) rather than inverted ink density.

use std::sync::OnceLock;

use yomiri_models::{YomiriError, YomiriResult};

use super::zp::ZpDecoder;

const BAND_BUCKETS: [(usize, usize); 10] = [
    (0, 1),
    (1, 1),
    (2, 1),
    (3, 1),
    (4, 4),
    (8, 4),
    (12, 4),
    (16, 16),
    (32, 16),
    (48, 16),
];

const QUANT_LO_INIT: [i32; 16] = [
    0x004000, 0x008000, 0x008000, 0x010000, 0x010000, 0x010000, 0x010000, 0x010000, 0x010000,
    0x010000, 0x010000, 0x010000, 0x020000, 0x020000, 0x020000, 0x020000,
];
const QUANT_HI_INIT: [i32; 10] = [
    0, 0x020000, 0x020000, 0x040000, 0x040000, 0x040000, 0x080000, 0x040000, 0x040000, 0x080000,
];

const ZERO: u8 = 1;
const ACTIVE: u8 = 2;
const NEW: u8 = 4;
const UNK: u8 = 8;

const IW_SHIFT: i32 = 6;
const IW_ROUND: i32 = 1 << (IW_SHIFT - 1);

fn zigzag_table() -> &'static [usize; 1024] {
    static TABLE: OnceLock<[usize; 1024]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0usize; 1024];
        for (i, slot) in t.iter_mut().enumerate() {
            let b0 = i & 1;
            let b1 = (i >> 1) & 1;
            let b2 = (i >> 2) & 1;
            let b3 = (i >> 3) & 1;
            let b4 = (i >> 4) & 1;
            let b5 = (i >> 5) & 1;
            let b6 = (i >> 6) & 1;
            let b7 = (i >> 7) & 1;
            let b8 = (i >> 8) & 1;
            let b9 = (i >> 9) & 1;
            let col = b0 * 16 + b2 * 8 + b4 * 4 + b6 * 2 + b8;
            let row = b1 * 16 + b3 * 8 + b5 * 4 + b7 * 2 + b9;
            *slot = row * 32 + col;
        }
        t
    })
}

fn filter_bv(p: &mut [i16], w: usize, h: usize, rowsize: usize, scale: usize) {
    let s = (scale * rowsize) as isize;
    let s3 = s * 3;
    let w_i = w as isize;
    let scale_i = scale as isize;
    let h_lim = ((h.saturating_sub(1)) / scale + 1) as isize;
    let mut y: isize = 0;
    let mut base: isize = 0;

    while y - 3 < h_lim {
        // 1-Lifting
        {
            let mut q = base;
            let e = q + w_i;
            if y >= 3 && y + 3 < h_lim {
                while q < e {
                    let a = i32::from(p[(q - s) as usize]) + i32::from(p[(q + s) as usize]);
                    let b = i32::from(p[(q - s3) as usize]) + i32::from(p[(q + s3) as usize]);
                    let v = i32::from(p[q as usize]) - (((a << 3) + a - b + 16) >> 5);
                    p[q as usize] = v as i16;
                    q += scale_i;
                }
            } else if y < h_lim {
                let mut q1 = if y + 1 < h_lim { q + s } else { -1 };
                let mut q3 = if y + 3 < h_lim { q + s3 } else { -1 };
                if y >= 3 {
                    while q < e {
                        let a = i32::from(p[(q - s) as usize])
                            + if q1 >= 0 {
                                i32::from(p[q1 as usize])
                            } else {
                                0
                            };
                        let b = i32::from(p[(q - s3) as usize])
                            + if q3 >= 0 {
                                i32::from(p[q3 as usize])
                            } else {
                                0
                            };
                        let v = i32::from(p[q as usize]) - (((a << 3) + a - b + 16) >> 5);
                        p[q as usize] = v as i16;
                        q += scale_i;
                        if q1 >= 0 {
                            q1 += scale_i;
                        }
                        if q3 >= 0 {
                            q3 += scale_i;
                        }
                    }
                } else if y >= 1 {
                    while q < e {
                        let a = i32::from(p[(q - s) as usize])
                            + if q1 >= 0 {
                                i32::from(p[q1 as usize])
                            } else {
                                0
                            };
                        let b = if q3 >= 0 {
                            i32::from(p[q3 as usize])
                        } else {
                            0
                        };
                        let v = i32::from(p[q as usize]) - (((a << 3) + a - b + 16) >> 5);
                        p[q as usize] = v as i16;
                        q += scale_i;
                        if q1 >= 0 {
                            q1 += scale_i;
                        }
                        if q3 >= 0 {
                            q3 += scale_i;
                        }
                    }
                } else {
                    while q < e {
                        let a = if q1 >= 0 {
                            i32::from(p[q1 as usize])
                        } else {
                            0
                        };
                        let b = if q3 >= 0 {
                            i32::from(p[q3 as usize])
                        } else {
                            0
                        };
                        let v = i32::from(p[q as usize]) - (((a << 3) + a - b + 16) >> 5);
                        p[q as usize] = v as i16;
                        q += scale_i;
                        if q1 >= 0 {
                            q1 += scale_i;
                        }
                        if q3 >= 0 {
                            q3 += scale_i;
                        }
                    }
                }
            }
        }
        // 2-Interpolation
        {
            let mut q = base - s3;
            let e = q + w_i;
            if y >= 6 && y < h_lim {
                while q < e {
                    let a = i32::from(p[(q - s) as usize]) + i32::from(p[(q + s) as usize]);
                    let b = i32::from(p[(q - s3) as usize]) + i32::from(p[(q + s3) as usize]);
                    let v = i32::from(p[q as usize]) + (((a << 3) + a - b + 8) >> 4);
                    p[q as usize] = v as i16;
                    q += scale_i;
                }
            } else if y >= 3 {
                let mut q1 = if y - 2 < h_lim { q + s } else { q - s };
                while q < e {
                    let a = i32::from(p[(q - s) as usize]) + i32::from(p[q1 as usize]);
                    let v = i32::from(p[q as usize]) + ((a + 1) >> 1);
                    p[q as usize] = v as i16;
                    q += scale_i;
                    q1 += scale_i;
                }
            }
        }
        y += 2;
        base += s + s;
    }
}

fn filter_bh(p: &mut [i16], w: usize, h: usize, rowsize: usize, scale: usize) {
    let s = scale as isize;
    let s3 = s * 3;
    let rsize = (rowsize * scale) as isize;
    let w_i = w as isize;
    let h_i = h as isize;
    let mut y: isize = 0;
    let mut row_start: isize = 0;

    while y < h_i {
        let mut q = row_start;
        let e = row_start + w_i;
        let (mut a0, mut a1, mut a2, mut a3): (i32, i32, i32, i32) = (0, 0, 0, 0);
        let (mut b1, mut b2, mut b3): (i32, i32, i32) = (0, 0, 0);

        if q < e {
            if q + s < e {
                a2 = i32::from(p[(q + s) as usize]);
            }
            if q + s3 < e {
                a3 = i32::from(p[(q + s3) as usize]);
            }
            b3 = i32::from(p[q as usize]) - ((((a1 + a2) << 3) + (a1 + a2) - a0 - a3 + 16) >> 5);
            b2 = b3;
            p[q as usize] = b3 as i16;
            q += s + s;
        }
        if q < e {
            a0 = a1;
            a1 = a2;
            a2 = a3;
            if q + s3 < e {
                a3 = i32::from(p[(q + s3) as usize]);
            }
            b3 = i32::from(p[q as usize]) - ((((a1 + a2) << 3) + (a1 + a2) - a0 - a3 + 16) >> 5);
            p[q as usize] = b3 as i16;
            q += s + s;
        }
        if q < e {
            b1 = b2;
            b2 = b3;
            a0 = a1;
            a1 = a2;
            a2 = a3;
            if q + s3 < e {
                a3 = i32::from(p[(q + s3) as usize]);
            }
            b3 = i32::from(p[q as usize]) - ((((a1 + a2) << 3) + (a1 + a2) - a0 - a3 + 16) >> 5);
            p[q as usize] = b3 as i16;
            let prev_idx = (q - s3) as usize;
            p[prev_idx] = (i32::from(p[prev_idx]) + ((b1 + b2 + 1) >> 1)) as i16;
            q += s + s;
        }
        while q + s3 < e {
            a0 = a1;
            a1 = a2;
            a2 = a3;
            a3 = i32::from(p[(q + s3) as usize]);
            let b0 = b1;
            b1 = b2;
            b2 = b3;
            b3 = i32::from(p[q as usize]) - ((((a1 + a2) << 3) + (a1 + a2) - a0 - a3 + 16) >> 5);
            p[q as usize] = b3 as i16;
            let prev_idx = (q - s3) as usize;
            let pv = i32::from(p[prev_idx]) + ((((b1 + b2) << 3) + (b1 + b2) - b0 - b3 + 8) >> 4);
            p[prev_idx] = pv as i16;
            q += s + s;
        }
        while q < e {
            a0 = a1;
            a1 = a2;
            a2 = a3;
            a3 = 0;
            let b0 = b1;
            b1 = b2;
            b2 = b3;
            b3 = i32::from(p[q as usize]) - ((((a1 + a2) << 3) + (a1 + a2) - a0 - a3 + 16) >> 5);
            p[q as usize] = b3 as i16;
            let prev_idx = (q - s3) as usize;
            let pv = i32::from(p[prev_idx]) + ((((b1 + b2) << 3) + (b1 + b2) - b0 - b3 + 8) >> 4);
            p[prev_idx] = pv as i16;
            q += s + s;
        }
        while q - s3 < e {
            b1 = b2;
            b2 = b3;
            if q - s3 >= row_start {
                let prev_idx = (q - s3) as usize;
                p[prev_idx] = (i32::from(p[prev_idx]) + ((b1 + b2 + 1) >> 1)) as i16;
            }
            q += s + s;
        }
        y += s;
        row_start += rsize;
    }
}

fn backward(p: &mut [i16], w: usize, h: usize, rowsize: usize, begin: usize, end: usize) {
    let mut scale = begin >> 1;
    while scale >= end {
        filter_bv(p, w, h, rowsize, scale);
        filter_bh(p, w, h, rowsize, scale);
        scale >>= 1;
    }
}

struct Iw44Map {
    iw: usize,
    ih: usize,
    bw: usize,
    bh: usize,
    nb: usize,
    coeffs: Vec<i16>,
    present: Vec<u8>,
}

impl Iw44Map {
    fn new(w: usize, h: usize) -> Self {
        let bw = (w + 31) & !31;
        let bh = (h + 31) & !31;
        let nb = (bw / 32) * (bh / 32);
        Self {
            iw: w,
            ih: h,
            bw,
            bh,
            nb,
            coeffs: vec![0i16; nb * 1024],
            present: vec![0u8; nb * 64],
        }
    }

    #[inline]
    fn has_bucket(&self, blockno: usize, buckno: usize) -> bool {
        self.present[blockno * 64 + buckno] != 0
    }

    #[inline]
    fn bucket_slice(&self, blockno: usize, buckno: usize) -> &[i16] {
        let off = blockno * 1024 + buckno * 16;
        &self.coeffs[off..off + 16]
    }

    #[inline]
    fn ensure_bucket_mut(&mut self, blockno: usize, buckno: usize) -> &mut [i16] {
        self.present[blockno * 64 + buckno] = 1;
        let off = blockno * 1024 + buckno * 16;
        &mut self.coeffs[off..off + 16]
    }
}

struct Iw44Codec {
    map: Iw44Map,
    curband: usize,
    curbit: i32,
    quant_lo: [i32; 16],
    quant_hi: [i32; 10],
    coeffstate: [u8; 256],
    bucketstate: [u8; 16],
    ctx_start: [u8; 32],
    ctx_bucket: [u8; 80],
    ctx_mant: [u8; 1],
    ctx_root: [u8; 1],
}

impl Iw44Codec {
    fn new(map: Iw44Map) -> Self {
        Self {
            map,
            curband: 0,
            curbit: 1,
            quant_lo: QUANT_LO_INIT,
            quant_hi: QUANT_HI_INIT,
            coeffstate: [0; 256],
            bucketstate: [0; 16],
            ctx_start: [0; 32],
            ctx_bucket: [0; 80],
            ctx_mant: [0; 1],
            ctx_root: [0; 1],
        }
    }

    fn is_null_slice(&mut self) -> bool {
        if self.curband == 0 {
            let mut is_null = true;
            for i in 0..16 {
                let threshold = self.quant_lo[i];
                self.coeffstate[i] = ZERO;
                if threshold > 0 && threshold < 0x8000 {
                    self.coeffstate[i] = UNK;
                    is_null = false;
                }
            }
            return is_null;
        }
        let threshold = self.quant_hi[self.curband];
        !(threshold > 0 && threshold < 0x8000)
    }

    fn decode_prepare(&mut self, fbucket: usize, nbucket: usize, blockno: usize) -> u8 {
        let mut bbstate = 0u8;
        if fbucket != 0 {
            for buckno in 0..nbucket {
                let cstate_off = buckno * 16;
                let mut bstatetmp = 0u8;
                if !self.map.has_bucket(blockno, fbucket + buckno) {
                    bstatetmp = UNK;
                } else {
                    let pcoeff = self.map.bucket_slice(blockno, fbucket + buckno);
                    for i in 0..16 {
                        let cs = if pcoeff[i] != 0 { ACTIVE } else { UNK };
                        self.coeffstate[cstate_off + i] = cs;
                        bstatetmp |= cs;
                    }
                }
                self.bucketstate[buckno] = bstatetmp;
                bbstate |= bstatetmp;
            }
        } else {
            if !self.map.has_bucket(blockno, 0) {
                bbstate = UNK;
            } else {
                let pcoeff = self.map.bucket_slice(blockno, 0);
                for i in 0..16 {
                    let mut cs = self.coeffstate[i];
                    if cs != ZERO {
                        cs = if pcoeff[i] != 0 { ACTIVE } else { UNK };
                    }
                    self.coeffstate[i] = cs;
                    bbstate |= cs;
                }
            }
            self.bucketstate[0] = bbstate;
        }
        bbstate
    }

    fn decode_buckets(
        &mut self,
        zp: &mut ZpDecoder<'_>,
        band: usize,
        blockno: usize,
        fbucket: usize,
        nbucket: usize,
    ) -> YomiriResult<()> {
        let mut bbstate = self.decode_prepare(fbucket, nbucket, blockno);
        if nbucket < 16
            || (bbstate & ACTIVE) != 0
            || ((bbstate & UNK) != 0 && zp.decode(&mut self.ctx_root, 0)? != 0)
        {
            bbstate |= NEW;
        }

        if (bbstate & NEW) != 0 {
            for buckno in 0..nbucket {
                if (self.bucketstate[buckno] & UNK) != 0 {
                    let mut ctx = 0usize;
                    if band > 0 {
                        let bucket_idx = fbucket + buckno;
                        if self.map.has_bucket(blockno, bucket_idx >> 2) {
                            let upper = self.map.bucket_slice(blockno, bucket_idx >> 2);
                            let k = (bucket_idx & 3) * 4;
                            if upper[k] != 0 {
                                ctx += 1;
                            }
                            if upper[k + 1] != 0 {
                                ctx += 1;
                            }
                            if upper[k + 2] != 0 {
                                ctx += 1;
                            }
                            if ctx < 3 && upper[k + 3] != 0 {
                                ctx += 1;
                            }
                        }
                    }
                    if (bbstate & ACTIVE) != 0 {
                        ctx |= 4;
                    }
                    if zp.decode(&mut self.ctx_bucket, band * 8 + ctx)? != 0 {
                        self.bucketstate[buckno] |= NEW;
                    }
                }
            }
        }

        if (bbstate & NEW) != 0 {
            let mut thres = self.quant_hi[band];
            for buckno in 0..nbucket {
                if (self.bucketstate[buckno] & NEW) == 0 {
                    continue;
                }
                let cstate_off = buckno * 16;
                let was_missing = !self.map.has_bucket(blockno, fbucket + buckno);
                if was_missing {
                    if fbucket == 0 {
                        for i in 0..16 {
                            if self.coeffstate[cstate_off + i] != ZERO {
                                self.coeffstate[cstate_off + i] = UNK;
                            }
                        }
                    } else {
                        for i in 0..16 {
                            self.coeffstate[cstate_off + i] = UNK;
                        }
                    }
                }
                let pcoeff = self.map.ensure_bucket_mut(blockno, fbucket + buckno);
                let mut gotcha = 0usize;
                for i in 0..16 {
                    if (self.coeffstate[cstate_off + i] & UNK) != 0 {
                        gotcha += 1;
                    }
                }
                for (i, slot) in pcoeff.iter_mut().enumerate() {
                    if (self.coeffstate[cstate_off + i] & UNK) == 0 {
                        continue;
                    }
                    if band == 0 {
                        thres = self.quant_lo[i];
                    }
                    let mut ctx = gotcha.min(7);
                    if (self.bucketstate[buckno] & ACTIVE) != 0 {
                        ctx |= 8;
                    }
                    if zp.decode(&mut self.ctx_start, ctx)? != 0 {
                        self.coeffstate[cstate_off + i] |= NEW;
                        let halfthres = thres >> 1;
                        let coeff = (thres + halfthres - (halfthres >> 2)) as i16;
                        *slot = if zp.decode_iw()? != 0 { -coeff } else { coeff };
                    }
                    if (self.coeffstate[cstate_off + i] & NEW) != 0 {
                        gotcha = 0;
                    } else {
                        gotcha = gotcha.saturating_sub(1);
                    }
                }
            }
        }

        if (bbstate & ACTIVE) != 0 {
            let mut thres = self.quant_hi[band];
            for buckno in 0..nbucket {
                if (self.bucketstate[buckno] & ACTIVE) == 0 {
                    continue;
                }
                if !self.map.has_bucket(blockno, fbucket + buckno) {
                    continue;
                }
                let cstate_off = buckno * 16;
                let pcoeff = self.map.ensure_bucket_mut(blockno, fbucket + buckno);
                for (i, slot) in pcoeff.iter_mut().enumerate() {
                    if (self.coeffstate[cstate_off + i] & ACTIVE) == 0 {
                        continue;
                    }
                    let orig = i32::from(*slot);
                    let mut coeff = orig.abs();
                    if band == 0 {
                        thres = self.quant_lo[i];
                    }
                    if coeff <= 3 * thres {
                        coeff += thres >> 2;
                        if zp.decode(&mut self.ctx_mant, 0)? != 0 {
                            coeff += thres >> 1;
                        } else {
                            coeff = coeff - thres + (thres >> 1);
                        }
                    } else if zp.decode_iw()? != 0 {
                        coeff += thres >> 1;
                    } else {
                        coeff = coeff - thres + (thres >> 1);
                    }
                    *slot = (if orig > 0 { coeff } else { -coeff }) as i16;
                }
            }
        }

        Ok(())
    }

    fn code_slice(&mut self, zp: &mut ZpDecoder<'_>) -> YomiriResult<bool> {
        if self.curbit < 0 {
            return Ok(false);
        }
        if !self.is_null_slice() {
            let band = self.curband;
            let (fbucket, nbucket) = BAND_BUCKETS[band];
            let nb = self.map.nb;
            for blockno in 0..nb {
                self.decode_buckets(zp, band, blockno, fbucket, nbucket)?;
            }
        }
        Ok(self.finish_code_slice())
    }

    fn finish_code_slice(&mut self) -> bool {
        self.quant_hi[self.curband] >>= 1;
        if self.curband == 0 {
            for q in &mut self.quant_lo {
                *q >>= 1;
            }
        }
        self.curband += 1;
        if self.curband >= BAND_BUCKETS.len() {
            self.curband = 0;
            self.curbit += 1;
            if self.quant_hi[BAND_BUCKETS.len() - 1] == 0 {
                self.curbit = -1;
                return false;
            }
        }
        true
    }

    fn render_map(&self, fast: bool) -> Vec<i8> {
        let bw = self.map.bw;
        let bh = self.map.bh;
        let zigzag = zigzag_table();
        let mut data16 = vec![0i16; bw * bh];

        let mut blockno = 0usize;
        for by in (0..bh).step_by(32) {
            for bx in (0..bw).step_by(32) {
                for buckno in 0..64 {
                    if !self.map.has_bucket(blockno, buckno) {
                        continue;
                    }
                    let src = self.map.bucket_slice(blockno, buckno);
                    let base = buckno * 16;
                    for (i, &val) in src.iter().enumerate() {
                        let natural = zigzag[base + i];
                        let dst = (by + (natural >> 5)) * bw + bx + (natural & 31);
                        data16[dst] = val;
                    }
                }
                blockno += 1;
            }
        }

        if fast {
            backward(&mut data16, self.map.iw, self.map.ih, bw, 32, 2);
            for y in (0..bh).step_by(2) {
                let row = y * bw;
                for x in (0..bw).step_by(2) {
                    let v = data16[row + x];
                    data16[row + x + 1] = v;
                    if y + 1 < bh {
                        data16[row + bw + x] = v;
                        data16[row + bw + x + 1] = v;
                    }
                }
            }
        } else {
            backward(&mut data16, self.map.iw, self.map.ih, bw, 32, 1);
        }

        let iw = self.map.iw;
        let ih = self.map.ih;
        let mut out = vec![0i8; iw * ih];
        for y in 0..ih {
            let src_row = y * bw;
            let dst_row = y * iw;
            for x in 0..iw {
                let v = ((i32::from(data16[src_row + x]) + IW_ROUND) >> IW_SHIFT).clamp(-128, 127);
                out[dst_row + x] = v as i8;
            }
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct Iw44Pixmap {
    pub width: usize,
    pub height: usize,
    /// Top-down RGB triples (`width * height * 3`).
    pub rgb: Vec<u8>,
}

pub struct Iw44Decoder {
    y_codec: Option<Iw44Codec>,
    cb_codec: Option<Iw44Codec>,
    cr_codec: Option<Iw44Codec>,
    is_color: bool,
    crcb_delay: i32,
    crcb_half: bool,
    cserial: u8,
    cslice: i32,
}

impl Iw44Decoder {
    pub fn new() -> Self {
        Self {
            y_codec: None,
            cb_codec: None,
            cr_codec: None,
            is_color: false,
            crcb_delay: 0,
            crcb_half: false,
            cserial: 0,
            cslice: 0,
        }
    }

    pub fn decode_chunk(&mut self, data: &[u8]) -> YomiriResult<()> {
        if data.len() < 2 {
            return Err(YomiriError::ParseError(
                "IW44: header chunk terlalu pendek".to_string(),
            ));
        }
        let mut pos = 0usize;
        let serial = data[pos];
        pos += 1;
        let slices = i32::from(data[pos]);
        pos += 1;
        if serial != self.cserial {
            return Err(YomiriError::ParseError(
                "IW44: nomor seri chunk tidak cocok".to_string(),
            ));
        }
        let nslices = self.cslice + slices;

        if self.cserial == 0 {
            if data.len() < 8 {
                return Err(YomiriError::ParseError(
                    "IW44: header utama terpotong".to_string(),
                ));
            }
            let major = data[pos];
            pos += 1;
            let minor = data[pos];
            pos += 1;
            if (major & 0x7F) != 1 || minor > 2 {
                return Err(YomiriError::ParseError(
                    "IW44: versi codec tidak didukung".to_string(),
                ));
            }
            let w = usize::from(u16::from_be_bytes([data[pos], data[pos + 1]]));
            pos += 2;
            let h = usize::from(u16::from_be_bytes([data[pos], data[pos + 1]]));
            pos += 2;
            let mut delay = 0i32;
            let mut half = false;
            if minor >= 2 {
                if pos >= data.len() {
                    return Err(YomiriError::ParseError(
                        "IW44: byte crcb_delay tidak ditemukan".to_string(),
                    ));
                }
                let crcbdelay = data[pos];
                pos += 1;
                delay = i32::from(crcbdelay & 0x7F);
                half = (crcbdelay & 0x80) == 0;
            }
            if w == 0 || h == 0 || w.saturating_mul(h) > 64_000_000 {
                return Err(YomiriError::ParseError(
                    "IW44: dimensi gambar tidak valid".to_string(),
                ));
            }
            self.is_color = (major & 0x80) == 0;
            self.crcb_delay = if self.is_color { delay } else { -1 };
            self.crcb_half = self.is_color && half;
            self.y_codec = Some(Iw44Codec::new(Iw44Map::new(w, h)));
            if self.is_color {
                self.cb_codec = Some(Iw44Codec::new(Iw44Map::new(w, h)));
                self.cr_codec = Some(Iw44Codec::new(Iw44Map::new(w, h)));
            }
        }

        let mut zp = ZpDecoder::new(&data[pos..])?;
        let mut active = true;
        while active && self.cslice < nslices {
            let y_codec = self.y_codec.as_mut().ok_or_else(|| {
                YomiriError::ParseError("IW44: chunk pertama belum didekode".to_string())
            })?;
            active = y_codec.code_slice(&mut zp)?;
            if self.crcb_delay >= 0
                && self.crcb_delay <= self.cslice
                && let (Some(cb), Some(cr)) = (self.cb_codec.as_mut(), self.cr_codec.as_mut())
            {
                active |= cb.code_slice(&mut zp)?;
                active |= cr.code_slice(&mut zp)?;
            }
            self.cslice += 1;
        }
        self.cserial = self.cserial.wrapping_add(1);
        Ok(())
    }

    pub fn get_pixmap(&self) -> Option<Iw44Pixmap> {
        let y_codec = self.y_codec.as_ref()?;
        let w = y_codec.map.iw;
        let h = y_codec.map.ih;
        let y = y_codec.render_map(false);
        let mut rgb = vec![0u8; w * h * 3];

        if self.is_color
            && self.crcb_delay >= 0
            && let (Some(cb_c), Some(cr_c)) = (self.cb_codec.as_ref(), self.cr_codec.as_ref())
        {
            let cb = cb_c.render_map(self.crcb_half);
            let cr = cr_c.render_map(self.crcb_half);
            for sy in 0..h {
                let dst_row = (h - 1 - sy) * w;
                let src_row = sy * w;
                for x in 0..w {
                    let o = src_row + x;
                    let yv = i32::from(y[o]);
                    let b = i32::from(cb[o]);
                    let r = i32::from(cr[o]);
                    let t1 = b >> 2;
                    let t2 = r + (r >> 1);
                    let t3 = yv + 128 - t1;
                    let tr = (yv + 128 + t2).clamp(0, 255) as u8;
                    let tg = (t3 - (t2 >> 1)).clamp(0, 255) as u8;
                    let tb = (t3 + (b << 1)).clamp(0, 255) as u8;
                    let d = (dst_row + x) * 3;
                    rgb[d] = tr;
                    rgb[d + 1] = tg;
                    rgb[d + 2] = tb;
                }
            }
        } else {
            for sy in 0..h {
                let dst_row = (h - 1 - sy) * w;
                let src_row = sy * w;
                for x in 0..w {
                    let v = grayscale_luma_to_rgb(y[src_row + x]);
                    let d = (dst_row + x) * 3;
                    rgb[d] = v;
                    rgb[d + 1] = v;
                    rgb[d + 2] = v;
                }
            }
        }

        Some(Iw44Pixmap {
            width: w,
            height: h,
            rgb,
        })
    }
}

impl Default for Iw44Decoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Converts signed IW44 luma (`-128` = black, `+127` = white) to sRGB luminance `0..=255`.
#[inline]
pub fn grayscale_luma_to_rgb(y: i8) -> u8 {
    (i32::from(y) + 128).clamp(0, 255) as u8
}

pub fn decode_iw44(data: &[u8]) -> YomiriResult<Option<Iw44Pixmap>> {
    let mut dec = Iw44Decoder::new();
    dec.decode_chunk(data)?;
    Ok(dec.get_pixmap())
}
