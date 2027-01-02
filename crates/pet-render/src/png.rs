use std::fmt;

use crate::raster::RgbaBuffer;

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
pub const MAX_PNG_DIMENSION: u32 = 512;
pub const MAX_PNG_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_INFLATE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PngHeader {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub color_type: u8,
    pub interlace: u8,
}

impl PngHeader {
    pub fn rgba_bytes(self) -> Option<usize> {
        let pixels = (self.width as usize).checked_mul(self.height as usize)?;
        pixels.checked_mul(4)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PngError {
    NotPng,
    Truncated,
    InvalidChunkCrc([u8; 4]),
    MissingIhdr,
    InvalidDimensions(u32, u32),
    DimensionsTooLarge(u32, u32),
    FileTooLarge(usize),
    UnsupportedBitDepth(u8),
    UnsupportedColorType(u8),
    UnsupportedInterlace(u8),
    MissingPalette,
    InvalidPalette,
    InvalidZlib(&'static str),
    DecompressOverflow,
    InvalidFilter(u8),
    LengthMismatch,
}

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPng => write!(f, "file is not a PNG image"),
            Self::Truncated => write!(f, "PNG data is truncated"),
            Self::InvalidChunkCrc(tag) => {
                write!(f, "corrupted PNG chunk {}", String::from_utf8_lossy(tag))
            }
            Self::MissingIhdr => write!(f, "missing IHDR header"),
            Self::InvalidDimensions(w, h) => write!(f, "invalid dimensions {w}x{h}"),
            Self::DimensionsTooLarge(w, h) => write!(
                f,
                "image {w}x{h} exceeds maximum {MAX_PNG_DIMENSION}x{MAX_PNG_DIMENSION}px"
            ),
            Self::FileTooLarge(size) => write!(
                f,
                "PNG file ({size} bytes) exceeds maximum {MAX_PNG_FILE_BYTES} bytes"
            ),
            Self::UnsupportedBitDepth(d) => write!(f, "bit depth {d} is not supported"),
            Self::UnsupportedColorType(c) => write!(f, "color type {c} is not supported"),
            Self::UnsupportedInterlace(m) => {
                write!(f, "interlaced PNG (mode {m}) is not supported")
            }
            Self::MissingPalette => write!(f, "indexed PNG is missing PLTE palette"),
            Self::InvalidPalette => write!(f, "invalid PLTE/tRNS chunk"),
            Self::InvalidZlib(msg) => write!(f, "invalid compressed image data: {msg}"),
            Self::DecompressOverflow => write!(f, "decompressed image exceeds safety limit"),
            Self::InvalidFilter(kind) => write!(f, "unknown PNG filter type {kind}"),
            Self::LengthMismatch => write!(f, "decoded scanline size does not match IHDR"),
        }
    }
}

fn crc32(tag: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in tag.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in data {
        s1 = (s1 + u32::from(b)) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

fn be_u32(slice: &[u8]) -> Result<u32, PngError> {
    let arr: [u8; 4] = slice.try_into().map_err(|_| PngError::Truncated)?;
    Ok(u32::from_be_bytes(arr))
}

fn validate_header(header: PngHeader) -> Result<PngHeader, PngError> {
    if header.width == 0 || header.height == 0 {
        return Err(PngError::InvalidDimensions(header.width, header.height));
    }
    if header.width > MAX_PNG_DIMENSION || header.height > MAX_PNG_DIMENSION {
        return Err(PngError::DimensionsTooLarge(header.width, header.height));
    }
    if header.interlace != 0 {
        return Err(PngError::UnsupportedInterlace(header.interlace));
    }
    let valid = matches!(
        (header.color_type, header.bit_depth),
        (0, 1 | 2 | 4 | 8) | (2, 8) | (3, 1 | 2 | 4 | 8) | (4, 8) | (6, 8)
    );
    if !valid {
        return match header.color_type {
            0 | 2 | 3 | 4 | 6 => Err(PngError::UnsupportedBitDepth(header.bit_depth)),
            other => Err(PngError::UnsupportedColorType(other)),
        };
    }
    Ok(header)
}

pub fn inspect_png_header(bytes: &[u8]) -> Result<PngHeader, PngError> {
    if bytes.len() < 33 || bytes[..8] != PNG_SIGNATURE {
        return Err(PngError::NotPng);
    }
    let len = be_u32(&bytes[8..12])? as usize;
    let tag: [u8; 4] = bytes[12..16].try_into().map_err(|_| PngError::Truncated)?;
    if &tag != b"IHDR" || len != 13 {
        return Err(PngError::MissingIhdr);
    }
    let data = bytes.get(16..29).ok_or(PngError::Truncated)?;
    let expected_crc = be_u32(bytes.get(29..33).ok_or(PngError::Truncated)?)?;
    if crc32(&tag, data) != expected_crc {
        return Err(PngError::InvalidChunkCrc(tag));
    }
    if data[10] != 0 || data[11] != 0 {
        return Err(PngError::InvalidZlib(
            "unsupported PNG compression/filter method",
        ));
    }
    validate_header(PngHeader {
        width: be_u32(&data[0..4])?,
        height: be_u32(&data[4..8])?,
        bit_depth: data[8],
        color_type: data[9],
        interlace: data[12],
    })
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u32,
    bit_count: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn ensure(&mut self, bits: u8) -> Result<(), PngError> {
        while self.bit_count < bits {
            let Some(&b) = self.data.get(self.byte_pos) else {
                return Err(PngError::InvalidZlib("unexpected end of deflate stream"));
            };
            self.byte_pos += 1;
            self.bit_buf |= u32::from(b) << self.bit_count;
            self.bit_count += 8;
        }
        Ok(())
    }

    fn read_bits(&mut self, bits: u8) -> Result<u32, PngError> {
        if bits == 0 {
            return Ok(0);
        }
        self.ensure(bits)?;
        let val = self.bit_buf & ((1u32 << bits) - 1);
        self.bit_buf >>= bits;
        self.bit_count -= bits;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_count % 8;
        self.bit_buf >>= drop;
        self.bit_count -= drop;
    }

    fn read_u16_le_aligned(&mut self) -> Result<u16, PngError> {
        self.align_byte();
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }

    fn read_bytes_aligned(
        &mut self,
        count: usize,
        out: &mut Vec<u8>,
        limit: usize,
    ) -> Result<(), PngError> {
        self.align_byte();
        if out.len().saturating_add(count) > limit {
            return Err(PngError::DecompressOverflow);
        }
        let mut remaining = count;
        while remaining > 0 && self.bit_count >= 8 {
            out.push((self.bit_buf & 0xff) as u8);
            self.bit_buf >>= 8;
            self.bit_count -= 8;
            remaining -= 1;
        }
        let end = self
            .byte_pos
            .checked_add(remaining)
            .filter(|&e| e <= self.data.len())
            .ok_or(PngError::InvalidZlib("stored block truncated"))?;
        out.extend_from_slice(&self.data[self.byte_pos..end]);
        self.byte_pos = end;
        Ok(())
    }
}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn from_lengths(lengths: &[u8]) -> Result<Self, PngError> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len as usize >= counts.len() {
                return Err(PngError::InvalidZlib("invalid huffman bit length"));
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..16 {
            offsets[bits] = total;
            total = total
                .checked_add(counts[bits])
                .ok_or(PngError::InvalidZlib("huffman table overflow"))?;
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[len as usize] as usize;
                symbols[idx] = sym as u16;
                offsets[len as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, PngError> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for bits in 1..16 {
            code |= reader.read_bits(1)? as i32;
            let count = i32::from(self.counts[bits]);
            if code - count < first {
                return self
                    .symbols
                    .get(index + (code - first) as usize)
                    .copied()
                    .ok_or(PngError::InvalidZlib("huffman symbol out of range"));
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(PngError::InvalidZlib("invalid huffman code"))
    }
}

fn fixed_tables() -> (Huffman, Huffman) {
    let mut lit = [0u8; 288];
    lit[0..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..288].fill(8);
    let dist = [5u8; 32];
    (
        Huffman::from_lengths(&lit).unwrap(),
        Huffman::from_lengths(&dist).unwrap(),
    )
}

fn dynamic_tables(reader: &mut BitReader<'_>) -> Result<(Huffman, Huffman), PngError> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(PngError::InvalidZlib("invalid dynamic header counts"));
    }
    let mut cl_lengths = [0u8; 19];
    for i in 0..hclen {
        cl_lengths[ORDER[i]] = reader.read_bits(3)? as u8;
    }
    let cl_tree = Huffman::from_lengths(&cl_lengths)?;
    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_tree.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let repeat = reader.read_bits(2)? as usize + 3;
                let prev = *lengths
                    .last()
                    .ok_or(PngError::InvalidZlib("repeat without prior length"))?;
                if lengths.len() + repeat > total {
                    return Err(PngError::InvalidZlib("repeat overflows lengths"));
                }
                lengths.resize(lengths.len() + repeat, prev);
            }
            17 => {
                let repeat = reader.read_bits(3)? as usize + 3;
                if lengths.len() + repeat > total {
                    return Err(PngError::InvalidZlib("zero repeat overflows lengths"));
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            18 => {
                let repeat = reader.read_bits(7)? as usize + 11;
                if lengths.len() + repeat > total {
                    return Err(PngError::InvalidZlib("long zero repeat overflows lengths"));
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            _ => return Err(PngError::InvalidZlib("invalid code-length symbol")),
        }
    }
    Ok((
        Huffman::from_lengths(&lengths[..hlit])?,
        Huffman::from_lengths(&lengths[hlit..])?,
    ))
}

fn inflate_zlib(data: &[u8], expected_len: usize) -> Result<Vec<u8>, PngError> {
    if data.len() < 6 {
        return Err(PngError::InvalidZlib("zlib stream too short"));
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0f) != 8 || (cmf >> 4) > 7 {
        return Err(PngError::InvalidZlib("unsupported zlib compression"));
    }
    if ((u16::from(cmf) << 8) | u16::from(flg)) % 31 != 0 {
        return Err(PngError::InvalidZlib("invalid zlib header checksum"));
    }
    if (flg & 0x20) != 0 {
        return Err(PngError::InvalidZlib(
            "preset zlib dictionary not supported",
        ));
    }

    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    let limit = expected_len.min(MAX_INFLATE_BYTES);
    let mut out = Vec::with_capacity(limit.min(65_536));
    let mut reader = BitReader::new(&data[2..data.len() - 4]);
    let mut fixed = None;

    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                let len = reader.read_u16_le_aligned()?;
                let nlen = reader.read_u16_le_aligned()?;
                if len != !nlen {
                    return Err(PngError::InvalidZlib("corrupt stored block length"));
                }
                reader.read_bytes_aligned(len as usize, &mut out, limit)?;
            }
            1 | 2 => {
                let dyn_tables;
                let (lit_tree, dist_tree) = if btype == 1 {
                    let (l, d) = fixed.get_or_insert_with(fixed_tables);
                    (&*l, &*d)
                } else {
                    dyn_tables = dynamic_tables(&mut reader)?;
                    (&dyn_tables.0, &dyn_tables.1)
                };
                loop {
                    let sym = lit_tree.decode(&mut reader)?;
                    if sym < 256 {
                        if out.len() >= limit {
                            return Err(PngError::DecompressOverflow);
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let idx = (sym - 257) as usize;
                        if idx >= LEN_BASE.len() {
                            return Err(PngError::InvalidZlib("invalid length symbol"));
                        }
                        let length =
                            LEN_BASE[idx] as usize + reader.read_bits(LEN_EXTRA[idx])? as usize;
                        let dist_sym = dist_tree.decode(&mut reader)? as usize;
                        if dist_sym >= DIST_BASE.len() {
                            return Err(PngError::InvalidZlib("invalid distance symbol"));
                        }
                        let dist = DIST_BASE[dist_sym] as usize
                            + reader.read_bits(DIST_EXTRA[dist_sym])? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err(PngError::InvalidZlib("back-reference out of bounds"));
                        }
                        if out.len().saturating_add(length) > limit {
                            return Err(PngError::DecompressOverflow);
                        }
                        for _ in 0..length {
                            let byte = out[out.len() - dist];
                            out.push(byte);
                        }
                    }
                }
            }
            _ => return Err(PngError::InvalidZlib("invalid deflate block type")),
        }
        if bfinal != 0 {
            break;
        }
    }

    let expected_adler = be_u32(&data[data.len() - 4..])?;
    if adler32(&out) != expected_adler {
        return Err(PngError::InvalidZlib("adler32 checksum mismatch"));
    }
    Ok(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (i32::from(a), i32::from(b), i32::from(c));
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn unfilter(raw: &[u8], height: usize, row_bytes: usize, bpp: usize) -> Result<Vec<u8>, PngError> {
    let stride = row_bytes + 1;
    if raw.len() != height.saturating_mul(stride) {
        return Err(PngError::LengthMismatch);
    }
    let mut out = vec![0u8; height * row_bytes];
    for y in 0..height {
        let src = &raw[y * stride..(y + 1) * stride];
        let filter = src[0];
        let row = &src[1..];
        let dst_start = y * row_bytes;
        for x in 0..row_bytes {
            let a = if x >= bpp {
                out[dst_start + x - bpp]
            } else {
                0
            };
            let b = if y > 0 {
                out[dst_start - row_bytes + x]
            } else {
                0
            };
            let c = if x >= bpp && y > 0 {
                out[dst_start - row_bytes + x - bpp]
            } else {
                0
            };
            let val = match filter {
                0 => row[x],
                1 => row[x].wrapping_add(a),
                2 => row[x].wrapping_add(b),
                3 => row[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => row[x].wrapping_add(paeth(a, b, c)),
                other => return Err(PngError::InvalidFilter(other)),
            };
            out[dst_start + x] = val;
        }
    }
    Ok(out)
}

fn unpack_subbyte(row: &[u8], x: usize, bit_depth: u8) -> u8 {
    match bit_depth {
        1 => (row[x / 8] >> (7 - (x % 8))) & 1,
        2 => (row[x / 4] >> (6 - 2 * (x % 4))) & 3,
        4 => (row[x / 2] >> (4 - 4 * (x % 2))) & 15,
        _ => row[x],
    }
}

pub fn decode_png(bytes: &[u8]) -> Result<RgbaBuffer, PngError> {
    if bytes.len() > MAX_PNG_FILE_BYTES {
        return Err(PngError::FileTooLarge(bytes.len()));
    }
    let header = inspect_png_header(bytes)?;
    let mut pos = 8usize;
    let mut palette: Option<Vec<[u8; 3]>> = None;
    let mut trns: Option<Vec<u8>> = None;
    let mut idat = Vec::new();
    let mut seen_iend = false;

    while pos < bytes.len() {
        if pos + 12 > bytes.len() {
            return Err(PngError::Truncated);
        }
        let len = be_u32(&bytes[pos..pos + 4])? as usize;
        let tag: [u8; 4] = bytes[pos + 4..pos + 8]
            .try_into()
            .map_err(|_| PngError::Truncated)?;
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .filter(|&e| e + 4 <= bytes.len())
            .ok_or(PngError::Truncated)?;
        let chunk_data = &bytes[data_start..data_end];
        let expected_crc = be_u32(&bytes[data_end..data_end + 4])?;
        if crc32(&tag, chunk_data) != expected_crc {
            return Err(PngError::InvalidChunkCrc(tag));
        }
        pos = data_end + 4;
        match &tag {
            b"IHDR" => {}
            b"PLTE" => {
                if chunk_data.is_empty()
                    || !chunk_data.len().is_multiple_of(3)
                    || chunk_data.len() > 256 * 3
                {
                    return Err(PngError::InvalidPalette);
                }
                palette = Some(chunk_data.as_chunks::<3>().0.to_vec());
            }
            b"tRNS" => {
                trns = Some(chunk_data.to_vec());
            }
            b"IDAT" => {
                if idat.len().saturating_add(chunk_data.len()) > MAX_INFLATE_BYTES {
                    return Err(PngError::DecompressOverflow);
                }
                idat.extend_from_slice(chunk_data);
            }
            b"IEND" => {
                seen_iend = true;
                break;
            }
            _ => {}
        }
    }
    if !seen_iend || idat.is_empty() {
        return Err(PngError::Truncated);
    }

    let (channels, bits_per_pixel) = match header.color_type {
        0 => (1usize, usize::from(header.bit_depth)),
        2 => (3, 24),
        3 => (1, usize::from(header.bit_depth)),
        4 => (2, 16),
        6 => (4, 32),
        other => return Err(PngError::UnsupportedColorType(other)),
    };
    let width = header.width as usize;
    let height = header.height as usize;
    let row_bytes = (width * bits_per_pixel).div_ceil(8);
    let bpp = (bits_per_pixel / 8).max(1);
    let expected_raw = height
        .checked_mul(row_bytes + 1)
        .ok_or(PngError::DecompressOverflow)?;
    let raw = inflate_zlib(&idat, expected_raw)?;
    let pixels = unfilter(&raw, height, row_bytes, bpp)?;

    let mut rgba = vec![0u8; width * height * 4];
    match header.color_type {
        6 => {
            rgba.copy_from_slice(&pixels);
        }
        2 => {
            let key = trns
                .as_deref()
                .and_then(|t| (t.len() >= 6).then_some([t[1], t[3], t[5]]));
            for (src, dst) in pixels
                .chunks_exact(channels)
                .zip(rgba.as_chunks_mut::<4>().0)
            {
                let rgb = [src[0], src[1], src[2]];
                let a = if key == Some(rgb) { 0 } else { 255 };
                *dst = [rgb[0], rgb[1], rgb[2], a];
            }
        }
        4 => {
            for (src, dst) in pixels
                .as_chunks::<2>()
                .0
                .iter()
                .zip(rgba.as_chunks_mut::<4>().0)
            {
                *dst = [src[0], src[0], src[0], src[1]];
            }
        }
        0 => {
            let max_v = ((1u16 << header.bit_depth) - 1) as u8;
            let key = trns.as_deref().and_then(|t| (t.len() >= 2).then_some(t[1]));
            for y in 0..height {
                let row = &pixels[y * row_bytes..(y + 1) * row_bytes];
                for x in 0..width {
                    let sample = unpack_subbyte(row, x, header.bit_depth);
                    let gray = (u16::from(sample) * 255 / u16::from(max_v)) as u8;
                    let a = if key == Some(sample) { 0 } else { 255 };
                    let dst = (y * width + x) * 4;
                    rgba[dst..dst + 4].copy_from_slice(&[gray, gray, gray, a]);
                }
            }
        }
        3 => {
            let pal = palette.as_deref().ok_or(PngError::MissingPalette)?;
            let alphas = trns.as_deref().unwrap_or(&[]);
            for y in 0..height {
                let row = &pixels[y * row_bytes..(y + 1) * row_bytes];
                for x in 0..width {
                    let idx = unpack_subbyte(row, x, header.bit_depth) as usize;
                    let rgb = *pal.get(idx).ok_or(PngError::InvalidPalette)?;
                    let a = alphas.get(idx).copied().unwrap_or(255);
                    let dst = (y * width + x) * 4;
                    rgba[dst..dst + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
                }
            }
        }
        other => return Err(PngError::UnsupportedColorType(other)),
    }

    Ok(RgbaBuffer {
        width: header.width,
        height: header.height,
        data: rgba,
    })
}

/// Minimal standards-compliant uncompressed PNG encoder (used for tests & pack fixtures).
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    assert_eq!(rgba.len(), (width * height * 4) as usize);
    let mut out = Vec::new();
    out.extend_from_slice(&PNG_SIGNATURE);

    let push_chunk = |out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(tag, data).to_be_bytes());
    };

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut out, b"IHDR", &ihdr);

    let row_len = width as usize * 4;
    let mut raw = Vec::with_capacity(height as usize * (row_len + 1));
    for y in 0..height as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * row_len..(y + 1) * row_len]);
    }
    let mut zlib = Vec::new();
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let end = (offset + 65_535).min(raw.len());
        let len = (end - offset) as u16;
        let final_bit = u8::from(end == raw.len());
        zlib.push(final_bit);
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..end]);
        offset = end;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    push_chunk(&mut out, b"IDAT", &zlib);
    push_chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestPng<'a> {
        width: u32,
        height: u32,
        bit_depth: u8,
        color_type: u8,
        interlace: u8,
        plte: Option<&'a [u8]>,
        trns: Option<&'a [u8]>,
        raw_scanlines: &'a [u8],
    }

    fn encode_custom_png(spec: TestPng<'_>) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&PNG_SIGNATURE);
        let push = |out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(tag);
            out.extend_from_slice(data);
            out.extend_from_slice(&crc32(tag, data).to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&spec.width.to_be_bytes());
        ihdr.extend_from_slice(&spec.height.to_be_bytes());
        ihdr.extend_from_slice(&[spec.bit_depth, spec.color_type, 0, 0, spec.interlace]);
        push(&mut out, b"IHDR", &ihdr);
        if let Some(p) = spec.plte {
            push(&mut out, b"PLTE", p);
        }
        if let Some(t) = spec.trns {
            push(&mut out, b"tRNS", t);
        }
        let mut zlib = vec![0x78, 0x01];
        let len = spec.raw_scanlines.len() as u16;
        zlib.push(1);
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(spec.raw_scanlines);
        zlib.extend_from_slice(&adler32(spec.raw_scanlines).to_be_bytes());
        push(&mut out, b"IDAT", &zlib);
        push(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn roundtrip_rgba_and_4bit_indexed_with_trns() {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 10, 20, 30, 0,
        ];
        let encoded = encode_rgba_png(2, 2, &pixels);
        let decoded = decode_png(&encoded).unwrap();
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert_eq!(decoded.data, pixels);

        // 4-bit indexed PNG with 2-color PLTE and tRNS transparency on index 0.
        let plte = [10, 20, 30, 240, 120, 60];
        let trns = [0u8, 255u8];
        let raw = [0u8, 0x01, 0u8, 0x10];
        let indexed = encode_custom_png(TestPng {
            width: 2,
            height: 2,
            bit_depth: 4,
            color_type: 3,
            interlace: 0,
            plte: Some(&plte),
            trns: Some(&trns),
            raw_scanlines: &raw,
        });
        let decoded = decode_png(&indexed).unwrap();
        assert_eq!(
            decoded.data,
            vec![10, 20, 30, 0, 240, 120, 60, 255, 240, 120, 60, 255, 10, 20, 30, 0,]
        );
    }

    #[test]
    fn decodes_real_zlib_compressed_paeth_png() {
        // Real 1x1 red RGBA PNG compressed with standard zlib fixed-Huffman DEFLATE.
        const ONE_BY_ONE_RED: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
            0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let decoded = decode_png(ONE_BY_ONE_RED).expect("zlib fixed-Huffman PNG");
        assert_eq!(decoded.width, 1);
        assert_eq!(decoded.height, 1);
        assert_eq!(decoded.data, vec![255, 0, 0, 255]);
    }

    #[test]
    fn rejects_16bit_interlaced_and_corrupt_crc() {
        let bit16 = encode_custom_png(TestPng {
            width: 2,
            height: 2,
            bit_depth: 16,
            color_type: 6,
            interlace: 0,
            plte: None,
            trns: None,
            raw_scanlines: &[0; 34],
        });
        assert_eq!(
            inspect_png_header(&bit16),
            Err(PngError::UnsupportedBitDepth(16))
        );
        let adam7 = encode_custom_png(TestPng {
            width: 2,
            height: 2,
            bit_depth: 8,
            color_type: 6,
            interlace: 1,
            plte: None,
            trns: None,
            raw_scanlines: &[0; 18],
        });
        assert_eq!(
            inspect_png_header(&adam7),
            Err(PngError::UnsupportedInterlace(1))
        );
        let mut bad = encode_rgba_png(2, 2, &[0; 16]);
        bad[30] ^= 0xff;
        assert!(matches!(
            inspect_png_header(&bad),
            Err(PngError::InvalidChunkCrc(_))
        ));
    }

    #[test]
    fn adversarial_truncation_mutations_and_oversized_inputs_never_panic() {
        let valid = encode_rgba_png(4, 4, &[180u8; 4 * 4 * 4]);
        for cut in 0..valid.len() {
            assert!(decode_png(&valid[..cut]).is_err());
        }

        // Oversized raw file rejected before parsing.
        let huge = vec![0u8; MAX_PNG_FILE_BYTES + 1];
        assert_eq!(decode_png(&huge), Err(PngError::FileTooLarge(huge.len())));

        // Decompression overflow: 1x1 expects 5 raw bytes, feed a stored block of 64 bytes.
        let oversize = encode_custom_png(TestPng {
            width: 1,
            height: 1,
            bit_depth: 8,
            color_type: 6,
            interlace: 0,
            plte: None,
            trns: None,
            raw_scanlines: &[0u8; 64],
        });
        assert_eq!(decode_png(&oversize), Err(PngError::DecompressOverflow));

        // Deterministic fuzz-style mutation loop (200 cases) must never panic.
        let mut seed = 0x5EED_CAFE_1234_5678u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 32) as usize
        };
        for _ in 0..200 {
            let mut mutated = valid.clone();
            for _ in 0..3 {
                let idx = next() % mutated.len();
                mutated[idx] ^= (next() & 0xff) as u8;
            }
            let _ = decode_png(&mutated);
        }
    }
}
