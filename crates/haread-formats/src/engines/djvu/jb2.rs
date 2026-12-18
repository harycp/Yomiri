//! DjVu JB2 soft-pattern-matching bilevel bitmap decoder (DjVu Spec Appendix 2).
//!
//! Includes two spec-compliance fixes:
//! - `Jb2Bitmap::ensure_border` copies from `(y + 1) * stride + border` (preserving guard row 0).
//! - Record type 5 (`MATCHED_REFINE_LIBRARY_ONLY`) ALWAYS decodes its cross-coded refinement
//!   bitmap in both dictionary and page image streams.

use haread_models::{HareadError, HareadResult};

use super::zp::ZpDecoder;

const START_OF_DATA: i32 = 0;
const NEW_MARK: i32 = 1;
const NEW_MARK_LIBRARY_ONLY: i32 = 2;
const NEW_MARK_IMAGE_ONLY: i32 = 3;
const MATCHED_REFINE: i32 = 4;
const MATCHED_REFINE_LIBRARY_ONLY: i32 = 5;
const MATCHED_REFINE_IMAGE_ONLY: i32 = 6;
const MATCHED_COPY: i32 = 7;
const NON_MARK_DATA: i32 = 8;
const REQUIRED_DICT_OR_RESET: i32 = 9;
const PRESERVED_COMMENT: i32 = 10;
const END_OF_DATA: i32 = 11;

const BIGPOSITIVE: i32 = 262_142;
const BIGNEGATIVE: i32 = -262_143;

const ROOT_COMMENT_BYTE: usize = 0;
const ROOT_COMMENT_LENGTH: usize = 1;
const ROOT_RECORD_TYPE: usize = 2;
const ROOT_MATCH_INDEX: usize = 3;
const ROOT_ABS_LOC_X: usize = 4;
const ROOT_ABS_LOC_Y: usize = 5;
const ROOT_ABS_SIZE_X: usize = 6;
const ROOT_ABS_SIZE_Y: usize = 7;
const ROOT_IMAGE_SIZE: usize = 8;
const ROOT_INHERITED_COUNT: usize = 9;
const ROOT_REL_LOC_X_CURRENT: usize = 10;
const ROOT_REL_LOC_X_LAST: usize = 11;
const ROOT_REL_LOC_Y_CURRENT: usize = 12;
const ROOT_REL_LOC_Y_LAST: usize = 13;
const ROOT_REL_SIZE_X: usize = 14;
const ROOT_REL_SIZE_Y: usize = 15;
const NUM_ROOTS: usize = 16;

#[derive(Debug, Clone)]
pub struct Jb2Bitmap {
    pub rows: usize,
    pub columns: usize,
    pub border: usize,
    pub stride: usize,
    pub data: Vec<u8>,
}

impl Jb2Bitmap {
    pub fn new(rows: usize, columns: usize, border: usize) -> Self {
        let stride = columns + border;
        let len = (rows + 2).saturating_mul(stride).saturating_add(border);
        Self {
            rows,
            columns,
            border,
            stride,
            data: vec![0u8; len],
        }
    }

    #[inline]
    pub fn row_offset(&self, row: isize) -> usize {
        let clamped = if row < 0 {
            0usize
        } else if row as usize >= self.rows {
            self.rows + 1
        } else {
            (row as usize) + 1
        };
        clamped * self.stride + self.border
    }

    pub fn ensure_border(&mut self, minimum: usize) {
        if self.border >= minimum {
            return;
        }
        let border = minimum;
        let stride = self.columns + border;
        let mut data = vec![0u8; (self.rows + 2) * stride + border];
        for y in 0..self.rows {
            // Row `y` resides at `(y + 1) * self.stride + self.border` (row 0 is the bottom guard row).
            let src = (y + 1) * self.stride + self.border;
            let dst = (y + 1) * stride + border;
            data[dst..dst + self.columns].copy_from_slice(&self.data[src..src + self.columns]);
        }
        self.border = border;
        self.stride = stride;
        self.data = data;
    }

    #[inline]
    pub fn pixel(&self, row: usize, col: usize) -> u8 {
        self.data[self.row_offset(row as isize) + col]
    }
}

#[derive(Debug, Clone)]
pub struct Jb2Shape {
    pub bitmap: Option<Jb2Bitmap>,
    pub parent: i32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Jb2LibRect {
    pub top: i32,
    pub left: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone)]
pub struct Jb2DictData {
    pub shapes: Vec<Jb2Shape>,
    pub boxes: Vec<Jb2LibRect>,
}

#[derive(Debug, Clone, Copy)]
pub struct Jb2Blit {
    pub left: i32,
    pub bottom: i32,
    pub shape_index: usize,
}

#[derive(Debug, Clone)]
pub struct Jb2ImageData {
    pub shapes: Vec<Jb2Shape>,
    pub width: usize,
    pub height: usize,
    pub blits: Vec<Jb2Blit>,
}

#[derive(Debug, Clone)]
pub struct Jb2Mask {
    pub width: usize,
    pub height: usize,
    /// Top-down 0/1 mask (`width * height`).
    pub bits: Vec<u8>,
}

fn rect_of(bm: &Jb2Bitmap) -> Jb2LibRect {
    let w = bm.columns as i32;
    let h = bm.rows as i32;
    let mut rect = Jb2LibRect {
        top: -1,
        left: 0,
        right: -1,
        bottom: 0,
    };
    for right in (0..w).rev() {
        if (0..h).any(|y| bm.pixel(y as usize, right as usize) != 0) {
            rect.right = right;
            break;
        }
    }
    for top in (0..h).rev() {
        if (0..w).any(|x| bm.pixel(top as usize, x as usize) != 0) {
            rect.top = top;
            break;
        }
    }
    for left in 0..=rect.right {
        if (0..h).any(|y| bm.pixel(y as usize, left as usize) != 0) {
            rect.left = left;
            break;
        }
    }
    for bottom in 0..=rect.top {
        if (0..w).any(|x| bm.pixel(bottom as usize, x as usize) != 0) {
            rect.bottom = bottom;
            break;
        }
    }
    rect
}

struct Jb2Decoder<'a> {
    zp: ZpDecoder<'a>,
    refs: Vec<usize>,
    bitcells: Vec<u8>,
    bitdist: [u8; 1024],
    cbitdist: [u8; 2048],
    offset_type_dist: [u8; 1],
    refinement_flag: [u8; 1],
    shapes: Vec<Jb2Shape>,
    boxes: Vec<Jb2LibRect>,
    lib2shape: Vec<usize>,
    libinfo: Vec<Jb2LibRect>,
    inherited_shapes: usize,
    image_columns: usize,
    image_rows: usize,
    last_bottom: i32,
    last_left: i32,
    last_right: i32,
    last_row_bottom: i32,
    last_row_left: i32,
    short_list: [i32; 3],
    short_list_pos: usize,
    got_start_record: bool,
    blits: Vec<Jb2Blit>,
    reproduce_old_bug: bool,
}

impl<'a> Jb2Decoder<'a> {
    fn new(
        data: &'a [u8],
        inherited: Option<&Jb2DictData>,
        reproduce_old_bug: bool,
    ) -> HareadResult<Self> {
        let zp = ZpDecoder::new(data)?;
        let (shapes, boxes, inherited_shapes) = if let Some(d) = inherited {
            (d.shapes.clone(), d.boxes.clone(), d.shapes.len())
        } else {
            (Vec::new(), Vec::new(), 0)
        };
        Ok(Self {
            zp,
            refs: vec![0usize; NUM_ROOTS],
            bitcells: vec![0u8; 1], // index 0 unused sentinel
            bitdist: [0; 1024],
            cbitdist: [0; 2048],
            offset_type_dist: [0; 1],
            refinement_flag: [0; 1],
            shapes,
            boxes,
            lib2shape: Vec::new(),
            libinfo: Vec::new(),
            inherited_shapes,
            image_columns: 0,
            image_rows: 0,
            last_bottom: 0,
            last_left: 0,
            last_right: 0,
            last_row_bottom: 0,
            last_row_left: 0,
            short_list: [0; 3],
            short_list_pos: 0,
            got_start_record: false,
            blits: Vec::new(),
            reproduce_old_bug,
        })
    }

    fn alloc_cell(&mut self) -> usize {
        let cell = self.bitcells.len();
        self.bitcells.push(0);
        self.refs.push(0);
        self.refs.push(0);
        cell
    }

    #[inline]
    fn left_slot(cell: usize) -> usize {
        NUM_ROOTS + 2 * (cell - 1)
    }

    #[inline]
    fn right_slot(cell: usize) -> usize {
        NUM_ROOTS + 2 * (cell - 1) + 1
    }

    fn reset_num_coder(&mut self) {
        self.refs.clear();
        self.refs.resize(NUM_ROOTS, 0);
        self.bitcells.clear();
        self.bitcells.push(0);
    }

    fn code_num(&mut self, mut low: i32, mut high: i32, root_slot: usize) -> HareadResult<i32> {
        let mut negative = false;
        let mut cutoff: i64 = 0;
        let mut range: i64 = 0xFFFF_FFFF;
        let mut phase = 1u8;
        let mut slot = root_slot;

        while range != 1 {
            let mut cell = self.refs[slot];
            if cell == 0 {
                cell = self.alloc_cell();
                self.refs[slot] = cell;
            }
            let decision = if i64::from(low) >= cutoff {
                true
            } else if i64::from(high) >= cutoff {
                self.zp.decode(&mut self.bitcells, cell)? != 0
            } else {
                false
            };
            slot = if decision {
                Self::right_slot(cell)
            } else {
                Self::left_slot(cell)
            };
            match phase {
                1 => {
                    negative = !decision;
                    if negative {
                        let tmp = -low - 1;
                        low = -high - 1;
                        high = tmp;
                    }
                    phase = 2;
                    cutoff = 1;
                }
                2 => {
                    if !decision {
                        phase = 3;
                        range = (cutoff + 1) / 2;
                        if range == 1 {
                            cutoff = 0;
                        } else {
                            cutoff -= range / 2;
                        }
                    } else {
                        cutoff = cutoff + cutoff + 1;
                    }
                }
                _ => {
                    range /= 2;
                    if range != 1 {
                        if !decision {
                            cutoff -= range / 2;
                        } else {
                            cutoff += range / 2;
                        }
                    } else if !decision {
                        cutoff -= 1;
                    }
                }
            }
        }
        let val = if negative { -cutoff - 1 } else { cutoff };
        Ok(val as i32)
    }

    fn init_library(&mut self) {
        let n = self.inherited_shapes;
        self.lib2shape = (0..n).collect();
        self.libinfo = (0..n)
            .map(|i| {
                self.boxes.get(i).copied().unwrap_or(Jb2LibRect {
                    top: -1,
                    left: 0,
                    right: -1,
                    bottom: 0,
                })
            })
            .collect();
    }

    fn add_library(&mut self, shape_no: usize) {
        self.lib2shape.push(shape_no);
        let rect = self.boxes.get(shape_no).copied().unwrap_or(Jb2LibRect {
            top: -1,
            left: 0,
            right: -1,
            bottom: 0,
        });
        self.libinfo.push(rect);
    }

    fn fill_short_list(&mut self, v: i32) {
        self.short_list = [v, v, v];
        self.short_list_pos = 0;
    }

    fn update_short_list(&mut self, v: i32) -> i32 {
        self.short_list_pos = (self.short_list_pos + 1) % 3;
        self.short_list[self.short_list_pos] = v;
        let [a, b, c] = self.short_list;
        if a >= b {
            if a > c { if b >= c { b } else { c } } else { a }
        } else if a < c {
            if b >= c { c } else { b }
        } else {
            a
        }
    }

    fn code_image_size(&mut self, is_dict: bool) -> HareadResult<()> {
        let w = self.code_num(0, BIGPOSITIVE, ROOT_IMAGE_SIZE)?;
        let h = self.code_num(0, BIGPOSITIVE, ROOT_IMAGE_SIZE)?;
        if is_dict {
            if w != 0 || h != 0 {
                return Err(HareadError::ParseError(
                    "JB2: ukuran gambar kamus tidak nol".to_string(),
                ));
            }
            self.last_left = 1;
            self.last_row_left = 0;
            self.last_row_bottom = 0;
            self.last_right = 0;
            self.fill_short_list(0);
        } else {
            if w <= 0 || h <= 0 || (w as u64).saturating_mul(h as u64) > 64_000_000 {
                return Err(HareadError::ParseError(
                    "JB2: dimensi halaman tidak valid".to_string(),
                ));
            }
            self.image_columns = w as usize;
            self.image_rows = h as usize;
            self.last_left = 1 + w;
            self.last_row_left = 0;
            self.last_row_bottom = h;
            self.last_right = 0;
            self.fill_short_list(h);
        }
        self.got_start_record = true;
        Ok(())
    }

    fn code_absolute_mark_size(&mut self, border: usize) -> HareadResult<Jb2Bitmap> {
        let xsize = self.code_num(0, BIGPOSITIVE, ROOT_ABS_SIZE_X)?;
        let ysize = self.code_num(0, BIGPOSITIVE, ROOT_ABS_SIZE_Y)?;
        if !(0..=0xFFFF).contains(&xsize) || !(0..=0xFFFF).contains(&ysize) {
            return Err(HareadError::ParseError(
                "JB2: ukuran tanda absolut tidak valid".to_string(),
            ));
        }
        Ok(Jb2Bitmap::new(ysize as usize, xsize as usize, border))
    }

    fn code_relative_mark_size(
        &mut self,
        cw: i32,
        ch: i32,
        border: usize,
    ) -> HareadResult<Jb2Bitmap> {
        let xdiff = self.code_num(BIGNEGATIVE, BIGPOSITIVE, ROOT_REL_SIZE_X)?;
        let ydiff = self.code_num(BIGNEGATIVE, BIGPOSITIVE, ROOT_REL_SIZE_Y)?;
        let xsize = cw + xdiff;
        let ysize = ch + ydiff;
        if !(0..=0xFFFF).contains(&xsize) || !(0..=0xFFFF).contains(&ysize) {
            return Err(HareadError::ParseError(
                "JB2: ukuran tanda relatif tidak valid".to_string(),
            ));
        }
        Ok(Jb2Bitmap::new(ysize as usize, xsize as usize, border))
    }

    fn code_relative_location(&mut self, rows: i32, columns: i32) -> HareadResult<(i32, i32)> {
        if !self.got_start_record {
            return Err(HareadError::ParseError(
                "JB2: record START_OF_DATA tidak ditemukan".to_string(),
            ));
        }
        let new_row = self.zp.decode(&mut self.offset_type_dist, 0)? != 0;
        let (left, bottom) = if new_row {
            let x_diff = self.code_num(BIGNEGATIVE, BIGPOSITIVE, ROOT_REL_LOC_X_LAST)?;
            let y_diff = self.code_num(BIGNEGATIVE, BIGPOSITIVE, ROOT_REL_LOC_Y_LAST)?;
            let left = self.last_row_left + x_diff;
            let top = self.last_row_bottom + y_diff;
            let right = left + columns - 1;
            let bottom = top - rows + 1;
            self.last_left = left;
            self.last_row_left = left;
            self.last_right = right;
            self.last_bottom = bottom;
            self.last_row_bottom = bottom;
            self.fill_short_list(bottom);
            (left, bottom)
        } else {
            let x_diff = self.code_num(BIGNEGATIVE, BIGPOSITIVE, ROOT_REL_LOC_X_CURRENT)?;
            let y_diff = self.code_num(BIGNEGATIVE, BIGPOSITIVE, ROOT_REL_LOC_Y_CURRENT)?;
            let left = self.last_right + x_diff;
            let bottom = self.last_bottom + y_diff;
            let right = left + columns - 1;
            self.last_left = left;
            self.last_right = right;
            self.last_bottom = self.update_short_list(bottom);
            (left, bottom)
        };
        Ok((left - 1, bottom - 1))
    }

    fn code_absolute_location(&mut self, rows: i32) -> HareadResult<(i32, i32)> {
        if !self.got_start_record {
            return Err(HareadError::ParseError(
                "JB2: record START_OF_DATA tidak ditemukan".to_string(),
            ));
        }
        let left = self.code_num(1, self.image_columns as i32, ROOT_ABS_LOC_X)?;
        let top = self.code_num(1, self.image_rows as i32, ROOT_ABS_LOC_Y)?;
        Ok((left - 1, top - rows))
    }

    fn code_bitmap_directly(&mut self, bm: &mut Jb2Bitmap) -> HareadResult<()> {
        bm.ensure_border(3);
        let dw = bm.columns;
        let mut dy = bm.rows as isize - 1;
        let mut up2 = bm.row_offset(dy + 2);
        let mut up1 = bm.row_offset(dy + 1);
        let mut up0 = bm.row_offset(dy);

        while dy >= 0 {
            let mut ctx = Self::get_direct_ctx(&bm.data, up2, up1, up0, 0);
            for dx in 0..dw {
                let n = self.zp.decode(&mut self.bitdist, ctx)?;
                bm.data[up0 + dx] = n;
                ctx = Self::shift_direct_ctx(ctx, usize::from(n), &bm.data, up2, up1, dx + 1);
            }
            dy -= 1;
            up2 = up1;
            up1 = up0;
            up0 = bm.row_offset(dy);
        }
        Ok(())
    }

    #[inline]
    fn get_direct_ctx(data: &[u8], up2: usize, up1: usize, up0: usize, col: usize) -> usize {
        (usize::from(data[up2 + col - 1]) << 9)
            | (usize::from(data[up2 + col]) << 8)
            | (usize::from(data[up2 + col + 1]) << 7)
            | (usize::from(data[up1 + col - 2]) << 6)
            | (usize::from(data[up1 + col - 1]) << 5)
            | (usize::from(data[up1 + col]) << 4)
            | (usize::from(data[up1 + col + 1]) << 3)
            | (usize::from(data[up1 + col + 2]) << 2)
            | (usize::from(data[up0 + col - 2]) << 1)
            | usize::from(data[up0 + col - 1])
    }

    #[inline]
    fn shift_direct_ctx(
        ctx: usize,
        next: usize,
        data: &[u8],
        up2: usize,
        up1: usize,
        col: usize,
    ) -> usize {
        ((ctx << 1) & 0x37A)
            | (usize::from(data[up1 + col + 2]) << 2)
            | (usize::from(data[up2 + col + 1]) << 7)
            | next
    }

    fn code_bitmap_by_cross_coding(
        &mut self,
        bm: &mut Jb2Bitmap,
        cbm: &mut Jb2Bitmap,
        lib_no: usize,
    ) -> HareadResult<()> {
        let cw = cbm.columns as isize;
        let dw = bm.columns as isize;
        let dh = bm.rows as isize;
        let l = self.libinfo[lib_no];
        let xd =
            (dw / 2) - dw + 1 - (isize::from((l.right - l.left + 1) as i16) / 2 - l.right as isize);
        let yd =
            (dh / 2) - dh + 1 - (isize::from((l.top - l.bottom + 1) as i16) / 2 - l.top as isize);

        bm.ensure_border(2);
        let need_left = (2 - xd).max(0) as usize;
        let need_right = (2 + dw + xd - cw).max(0) as usize;
        cbm.ensure_border(need_left.max(need_right).max(2));

        let mut dy = dh - 1;
        let mut cy = dy + yd;
        let mut up1 = bm.row_offset(dy + 1);
        let mut up0 = bm.row_offset(dy);
        let mut xup1 = (cbm.row_offset(cy + 1) as isize + xd) as usize;
        let mut xup0 = (cbm.row_offset(cy) as isize + xd) as usize;
        let mut xdn1 = (cbm.row_offset(cy - 1) as isize + xd) as usize;

        while dy >= 0 {
            let mut ctx = Self::get_cross_ctx(&bm.data, &cbm.data, up1, up0, xup1, xup0, xdn1, 0);
            for dx in 0..bm.columns {
                let n = self.zp.decode(&mut self.cbitdist, ctx)?;
                bm.data[up0 + dx] = n;
                ctx = Self::shift_cross_ctx(
                    ctx,
                    usize::from(n),
                    &bm.data,
                    &cbm.data,
                    up1,
                    xup1,
                    xup0,
                    xdn1,
                    dx + 1,
                );
            }
            dy -= 1;
            cy -= 1;
            up1 = up0;
            up0 = bm.row_offset(dy);
            xup1 = xup0;
            xup0 = xdn1;
            xdn1 = (cbm.row_offset(cy - 1) as isize + xd) as usize;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn get_cross_ctx(
        data: &[u8],
        cdata: &[u8],
        up1: usize,
        up0: usize,
        xup1: usize,
        xup0: usize,
        xdn1: usize,
        col: usize,
    ) -> usize {
        (usize::from(data[up1 + col - 1]) << 10)
            | (usize::from(data[up1 + col]) << 9)
            | (usize::from(data[up1 + col + 1]) << 8)
            | (usize::from(data[up0 + col - 1]) << 7)
            | (usize::from(cdata[xup1 + col]) << 6)
            | (usize::from(cdata[xup0 + col - 1]) << 5)
            | (usize::from(cdata[xup0 + col]) << 4)
            | (usize::from(cdata[xup0 + col + 1]) << 3)
            | (usize::from(cdata[xdn1 + col - 1]) << 2)
            | (usize::from(cdata[xdn1 + col]) << 1)
            | usize::from(cdata[xdn1 + col + 1])
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn shift_cross_ctx(
        ctx: usize,
        n: usize,
        data: &[u8],
        cdata: &[u8],
        up1: usize,
        xup1: usize,
        xup0: usize,
        xdn1: usize,
        col: usize,
    ) -> usize {
        ((ctx << 1) & 0x636)
            | (usize::from(data[up1 + col + 1]) << 8)
            | (usize::from(cdata[xup1 + col]) << 6)
            | (usize::from(cdata[xup0 + col + 1]) << 3)
            | usize::from(cdata[xdn1 + col + 1])
            | (n << 7)
    }

    fn add_shape(&mut self, shape: Jb2Shape) -> usize {
        let idx = self.shapes.len();
        let rect = shape.bitmap.as_ref().map(rect_of).unwrap_or(Jb2LibRect {
            top: -1,
            left: 0,
            right: -1,
            bottom: 0,
        });
        self.shapes.push(shape);
        self.boxes.push(rect);
        idx
    }

    fn decode_stream(&mut self, is_dict: bool) -> HareadResult<()> {
        loop {
            let rectype = self.code_num(START_OF_DATA, END_OF_DATA, ROOT_RECORD_TYPE)?;
            let mut new_shape: Option<Jb2Shape> = None;
            let mut blit_pos: Option<(i32, i32)> = None;
            let mut copy_shape_idx: Option<usize> = None;

            match rectype {
                START_OF_DATA => {
                    self.code_image_size(is_dict)?;
                    let _ = self.zp.decode(&mut self.refinement_flag, 0)?;
                    self.init_library();
                }
                NEW_MARK => {
                    let mut bm = self.code_absolute_mark_size(4)?;
                    self.code_bitmap_directly(&mut bm)?;
                    blit_pos =
                        Some(self.code_relative_location(bm.rows as i32, bm.columns as i32)?);
                    new_shape = Some(Jb2Shape {
                        bitmap: Some(bm),
                        parent: -1,
                    });
                }
                NEW_MARK_LIBRARY_ONLY => {
                    let mut bm = self.code_absolute_mark_size(4)?;
                    self.code_bitmap_directly(&mut bm)?;
                    new_shape = Some(Jb2Shape {
                        bitmap: Some(bm),
                        parent: -1,
                    });
                }
                NEW_MARK_IMAGE_ONLY => {
                    let mut bm = self.code_absolute_mark_size(3)?;
                    self.code_bitmap_directly(&mut bm)?;
                    blit_pos =
                        Some(self.code_relative_location(bm.rows as i32, bm.columns as i32)?);
                    new_shape = Some(Jb2Shape {
                        bitmap: Some(bm),
                        parent: -1,
                    });
                }
                MATCHED_REFINE | MATCHED_REFINE_LIBRARY_ONLY | MATCHED_REFINE_IMAGE_ONLY => {
                    if self.lib2shape.is_empty() {
                        return Err(HareadError::ParseError(
                            "JB2: kamus bentuk kosong saat refine".to_string(),
                        ));
                    }
                    let match_idx =
                        self.code_num(0, self.lib2shape.len() as i32 - 1, ROOT_MATCH_INDEX)?
                            as usize;
                    let parent_idx = self.lib2shape[match_idx];
                    let l = self.libinfo[match_idx];
                    let mut cbm = self
                        .shapes
                        .get(parent_idx)
                        .and_then(|s| s.bitmap.clone())
                        .ok_or_else(|| {
                            HareadError::ParseError(
                                "JB2: bentuk induk tidak memiliki bitmap".to_string(),
                            )
                        })?;
                    let mut bm = self.code_relative_mark_size(
                        l.right - l.left + 1,
                        l.top - l.bottom + 1,
                        4,
                    )?;
                    // Spec §11.3: record type 5 ALWAYS carries cross-coded refinement bitmap.
                    self.code_bitmap_by_cross_coding(&mut bm, &mut cbm, match_idx)?;
                    if let Some(s) = self.shapes.get_mut(parent_idx) {
                        s.bitmap = Some(cbm);
                    }
                    if rectype != MATCHED_REFINE_LIBRARY_ONLY {
                        blit_pos =
                            Some(self.code_relative_location(bm.rows as i32, bm.columns as i32)?);
                    }
                    new_shape = Some(Jb2Shape {
                        bitmap: Some(bm),
                        parent: parent_idx as i32,
                    });
                }
                MATCHED_COPY => {
                    if self.lib2shape.is_empty() {
                        return Err(HareadError::ParseError(
                            "JB2: kamus bentuk kosong saat copy".to_string(),
                        ));
                    }
                    let match_idx =
                        self.code_num(0, self.lib2shape.len() as i32 - 1, ROOT_MATCH_INDEX)?
                            as usize;
                    let shape_idx = self.lib2shape[match_idx];
                    let bm = self
                        .shapes
                        .get(shape_idx)
                        .and_then(|s| s.bitmap.as_ref())
                        .ok_or_else(|| {
                            HareadError::ParseError(
                                "JB2: bentuk salinan tidak memiliki bitmap".to_string(),
                            )
                        })?;
                    let (bm_rows, bm_cols) = (bm.rows as i32, bm.columns as i32);
                    let l = self.libinfo[match_idx];
                    let (raw_left, raw_bottom) = if self.reproduce_old_bug {
                        self.code_relative_location(bm_rows, bm_cols)?
                    } else {
                        self.code_relative_location(l.top - l.bottom + 1, l.right - l.left + 1)?
                    };
                    blit_pos = Some((raw_left - l.left, raw_bottom - l.bottom));
                    copy_shape_idx = Some(shape_idx);
                }
                NON_MARK_DATA => {
                    let mut bm = self.code_absolute_mark_size(3)?;
                    self.code_bitmap_directly(&mut bm)?;
                    blit_pos = Some(self.code_absolute_location(bm.rows as i32)?);
                    new_shape = Some(Jb2Shape {
                        bitmap: Some(bm),
                        parent: -2,
                    });
                }
                PRESERVED_COMMENT => {
                    let size = self.code_num(0, BIGPOSITIVE, ROOT_COMMENT_LENGTH)?;
                    for _ in 0..size.max(0) {
                        let _ = self.code_num(0, 255, ROOT_COMMENT_BYTE)?;
                    }
                }
                REQUIRED_DICT_OR_RESET => {
                    if !self.got_start_record {
                        let expected =
                            self.code_num(0, BIGPOSITIVE, ROOT_INHERITED_COUNT)? as usize;
                        if expected > 0 && expected != self.inherited_shapes {
                            return Err(HareadError::ParseError(
                                "JB2: jumlah kamus warisan tidak cocok".to_string(),
                            ));
                        }
                    } else {
                        self.reset_num_coder();
                    }
                }
                END_OF_DATA => break,
                _ => {
                    return Err(HareadError::ParseError(format!(
                        "JB2: tipe record tidak dikenal: {rectype}"
                    )));
                }
            }

            let added_idx = new_shape.map(|s| self.add_shape(s));
            if let Some(shape_no) = added_idx
                && matches!(
                    rectype,
                    NEW_MARK | NEW_MARK_LIBRARY_ONLY | MATCHED_REFINE | MATCHED_REFINE_LIBRARY_ONLY
                )
            {
                self.add_library(shape_no);
            }
            if let Some((left, bottom)) = blit_pos {
                if let Some(shape_no) = added_idx {
                    self.blits.push(Jb2Blit {
                        left,
                        bottom,
                        shape_index: shape_no,
                    });
                } else if let Some(shape_no) = copy_shape_idx {
                    self.blits.push(Jb2Blit {
                        left,
                        bottom,
                        shape_index: shape_no,
                    });
                }
            }
        }
        if !self.got_start_record {
            return Err(HareadError::ParseError(
                "JB2: aliran data tanpa START_OF_DATA".to_string(),
            ));
        }
        Ok(())
    }
}

pub fn decode_jb2_dict(data: &[u8]) -> HareadResult<Jb2DictData> {
    let mut dec = Jb2Decoder::new(data, None, false)?;
    dec.decode_stream(true)?;
    Ok(Jb2DictData {
        shapes: dec.shapes,
        boxes: dec.boxes,
    })
}

pub fn decode_jb2_image(
    data: &[u8],
    inherited: Option<&Jb2DictData>,
    reproduce_old_bug: bool,
) -> HareadResult<Jb2ImageData> {
    let mut dec = Jb2Decoder::new(data, inherited, reproduce_old_bug)?;
    dec.decode_stream(false)?;
    Ok(Jb2ImageData {
        shapes: dec.shapes,
        width: dec.image_columns,
        height: dec.image_rows,
        blits: dec.blits,
    })
}

pub fn jb2_to_mask(image: &Jb2ImageData) -> Jb2Mask {
    let w = image.width;
    let h = image.height;
    let mut bits = vec![0u8; w * h];
    for blit in &image.blits {
        let Some(bm) = image
            .shapes
            .get(blit.shape_index)
            .and_then(|s| s.bitmap.as_ref())
        else {
            continue;
        };
        for y in 0..bm.rows {
            let image_row = blit.bottom + y as i32;
            let row = h as i32 - 1 - image_row;
            if row < 0 || row >= h as i32 {
                continue;
            }
            let dst = row as usize * w;
            let src = bm.row_offset(y as isize);
            for x in 0..bm.columns {
                if bm.data[src + x] != 0 {
                    let col = blit.left + x as i32;
                    if col >= 0 && col < w as i32 {
                        bits[dst + col as usize] = 1;
                    }
                }
            }
        }
    }
    Jb2Mask {
        width: w,
        height: h,
        bits,
    }
}
