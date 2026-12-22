const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_BITS: usize = 15;
const CODE_LEN_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const LEN_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

pub(crate) struct DecodedPng {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) rgba: Vec<u8>,
}

impl DecodedPng {
    pub(crate) fn pixel(&self, x: usize, y: usize) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = (y * self.width + x) * 4;
        self.rgba.get(idx..idx + 4)?.try_into().ok()
    }
}

pub(crate) fn decode_png(bytes: &[u8]) -> Result<DecodedPng, &'static str> {
    if bytes.len() < 8 || &bytes[..8] != PNG_SIGNATURE {
        return Err("signature");
    }
    let mut pos = 8usize;
    let mut width = 0usize;
    let mut height = 0usize;
    let mut color_type = 0u8;
    let mut seen_ihdr = false;
    let mut seen_iend = false;
    let mut idat = Vec::new();
    while pos < bytes.len() {
        if seen_iend || pos + 12 > bytes.len() {
            return Err("chunk bounds");
        }
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().map_err(|_| "len")?) as usize;
        let kind: [u8; 4] = bytes[pos + 4..pos + 8].try_into().map_err(|_| "kind")?;
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len).ok_or("len overflow")?;
        let crc_end = data_end.checked_add(4).ok_or("crc overflow")?;
        if crc_end > bytes.len() {
            return Err("truncated chunk");
        }
        let expected_crc =
            u32::from_be_bytes(bytes[data_end..crc_end].try_into().map_err(|_| "crc")?);
        if crc32(&bytes[pos + 4..data_end]) != expected_crc {
            return Err("crc mismatch");
        }
        let data = &bytes[data_start..data_end];
        if !seen_ihdr {
            if kind != *b"IHDR" || data.len() != 13 {
                return Err("missing ihdr");
            }
            width = u32::from_be_bytes(data[0..4].try_into().map_err(|_| "w")?) as usize;
            height = u32::from_be_bytes(data[4..8].try_into().map_err(|_| "h")?) as usize;
            let bit_depth = data[8];
            color_type = data[9];
            let compression = data[10];
            let filter = data[11];
            let interlace = data[12];
            if width == 0
                || height == 0
                || bit_depth != 8
                || !matches!(color_type, 2 | 6)
                || compression != 0
                || filter != 0
                || interlace != 0
            {
                return Err("unsupported ihdr");
            }
            seen_ihdr = true;
        } else {
            if matches!(&kind, b"tIME" | b"pHYs" | b"tEXt" | b"iTXt" | b"zTXt") {
                return Err("unexpected metadata chunk");
            }
            if kind == *b"IDAT" {
                idat.extend_from_slice(data);
            } else if kind == *b"IEND" {
                if !data.is_empty() {
                    return Err("non-empty iend");
                }
                seen_iend = true;
            }
        }
        pos = crc_end;
    }
    if !seen_ihdr || !seen_iend || idat.is_empty() {
        return Err("incomplete png");
    }
    let bpp = if color_type == 6 { 4 } else { 3 };
    let stride = width.checked_mul(bpp).ok_or("stride overflow")?;
    let expected_raw = height
        .checked_mul(stride.checked_add(1).ok_or("row overflow")?)
        .ok_or("raw overflow")?;
    let raw = inflate_zlib(&idat, expected_raw)?;
    if raw.len() != expected_raw {
        return Err("raw length mismatch");
    }
    let mut prev = vec![0u8; stride];
    let mut curr = vec![0u8; stride];
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        let row_start = y * (stride + 1);
        let filter = raw[row_start];
        let src = &raw[row_start + 1..row_start + 1 + stride];
        unfilter_row(filter, src, &prev, &mut curr, bpp)?;
        if bpp == 4 {
            rgba.extend_from_slice(&curr);
        } else {
            for px in curr.chunks_exact(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    Ok(DecodedPng {
        width,
        height,
        rgba,
    })
}

fn unfilter_row(
    filter: u8,
    src: &[u8],
    prev: &[u8],
    out: &mut [u8],
    bpp: usize,
) -> Result<(), &'static str> {
    match filter {
        0 => out.copy_from_slice(src),
        1 => {
            for i in 0..src.len() {
                let left = if i >= bpp { out[i - bpp] } else { 0 };
                out[i] = src[i].wrapping_add(left);
            }
        }
        2 => {
            for i in 0..src.len() {
                out[i] = src[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..src.len() {
                let left = if i >= bpp { u16::from(out[i - bpp]) } else { 0 };
                let up = u16::from(prev[i]);
                out[i] = src[i].wrapping_add(((left + up) / 2) as u8);
            }
        }
        4 => {
            for i in 0..src.len() {
                let a = if i >= bpp { out[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                out[i] = src[i].wrapping_add(paeth(a, b, c));
            }
        }
        _ => return Err("unknown filter"),
    }
    Ok(())
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = i32::from(a);
    let b = i32::from(b);
    let c = i32::from(c);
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

use kestrel_base::hash::crc32;

fn adler32(bytes: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &byte in bytes {
        s1 = (s1 + u32::from(byte)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    (s2 << 16) | s1
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    bits: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            bits: 0,
        }
    }

    fn read_bits(&mut self, count: u32) -> Result<u32, &'static str> {
        if count == 0 {
            return Ok(0);
        }
        while self.bits < count {
            let byte = *self.data.get(self.pos).ok_or("unexpected eof")?;
            self.pos += 1;
            self.buf |= u64::from(byte) << self.bits;
            self.bits += 8;
        }
        let mask = (1u64 << count) - 1;
        let val = (self.buf & mask) as u32;
        self.buf >>= count;
        self.bits -= count;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let rem = self.bits % 8;
        self.buf >>= rem;
        self.bits -= rem;
    }

    fn read_aligned_byte(&mut self) -> Result<u8, &'static str> {
        if self.bits >= 8 {
            let val = (self.buf & 0xFF) as u8;
            self.buf >>= 8;
            self.bits -= 8;
            return Ok(val);
        }
        let byte = *self.data.get(self.pos).ok_or("unexpected eof")?;
        self.pos += 1;
        Ok(byte)
    }

    fn read_aligned_u16_le(&mut self) -> Result<u16, &'static str> {
        let lo = self.read_aligned_byte()?;
        let hi = self.read_aligned_byte()?;
        Ok(u16::from_le_bytes([lo, hi]))
    }

    fn read_aligned_u32_be(&mut self) -> Result<u32, &'static str> {
        let b0 = self.read_aligned_byte()?;
        let b1 = self.read_aligned_byte()?;
        let b2 = self.read_aligned_byte()?;
        let b3 = self.read_aligned_byte()?;
        Ok(u32::from_be_bytes([b0, b1, b2, b3]))
    }
}

struct Huffman {
    counts: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl Huffman {
    fn from_lengths(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u16; MAX_BITS + 1];
        for &len in lengths {
            let len = usize::from(len);
            if len > MAX_BITS {
                return Err("code length too long");
            }
            if len > 0 {
                counts[len] += 1;
            }
        }
        let mut left = 1i32;
        for &count in &counts[1..=MAX_BITS] {
            left = (left << 1) - i32::from(count);
            if left < 0 {
                return Err("oversubscribed huffman");
            }
        }
        let mut offsets = [0usize; MAX_BITS + 1];
        let mut total = 0usize;
        for len in 1..=MAX_BITS {
            offsets[len] = total;
            total += usize::from(counts[len]);
        }
        let mut symbols = vec![0u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            let len = usize::from(len);
            if len > 0 {
                symbols[offsets[len]] = sym as u16;
                offsets[len] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, &'static str> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for len in 1..=MAX_BITS {
            code |= reader.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let offset = index + (code - first) as usize;
                return self.symbols.get(offset).copied().ok_or("huffman oob");
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid huffman code")
    }
}

fn fixed_trees() -> Result<(Huffman, Huffman), &'static str> {
    let mut lit = [0u8; 288];
    lit[..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..288].fill(8);
    let dist = [5u8; 32];
    Ok((Huffman::from_lengths(&lit)?, Huffman::from_lengths(&dist)?))
}

fn dynamic_trees(reader: &mut BitReader<'_>) -> Result<(Huffman, Huffman), &'static str> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("invalid dynamic counts");
    }
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[CODE_LEN_ORDER[i]] = reader.read_bits(3)? as u8;
    }
    let cl_tree = Huffman::from_lengths(&cl_lens)?;
    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_tree.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths.last().ok_or("repeat without prev")?;
                let repeat = reader.read_bits(2)? as usize + 3;
                if lengths.len() + repeat > total {
                    return Err("repeat overflow");
                }
                lengths.resize(lengths.len() + repeat, prev);
            }
            17 => {
                let repeat = reader.read_bits(3)? as usize + 3;
                if lengths.len() + repeat > total {
                    return Err("repeat overflow");
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            18 => {
                let repeat = reader.read_bits(7)? as usize + 11;
                if lengths.len() + repeat > total {
                    return Err("repeat overflow");
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            _ => return Err("invalid code length symbol"),
        }
    }
    let lit = Huffman::from_lengths(&lengths[..hlit])?;
    let dist = Huffman::from_lengths(&lengths[hlit..total])?;
    Ok((lit, dist))
}

fn inflate_zlib(data: &[u8], expected_len: usize) -> Result<Vec<u8>, &'static str> {
    if data.len() < 6 {
        return Err("short zlib");
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0F) != 8 || (cmf >> 4) > 7 {
        return Err("invalid zlib cmf");
    }
    if ((u16::from(cmf) << 8) | u16::from(flg)) % 31 != 0 {
        return Err("invalid zlib check");
    }
    if (flg & 0x20) != 0 {
        return Err("preset dict unsupported");
    }
    let mut reader = BitReader::new(&data[2..]);
    let mut out = Vec::with_capacity(expected_len);
    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_byte();
                let len = reader.read_aligned_u16_le()?;
                let nlen = reader.read_aligned_u16_le()?;
                if len != !nlen {
                    return Err("stored nlen mismatch");
                }
                let count = usize::from(len);
                if out.len() + count > expected_len {
                    return Err("output overflow");
                }
                for _ in 0..count {
                    out.push(reader.read_aligned_byte()?);
                }
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    fixed_trees()?
                } else {
                    dynamic_trees(&mut reader)?
                };
                loop {
                    let sym = lit_tree.decode(&mut reader)?;
                    match sym {
                        0..=255 => {
                            if out.len() >= expected_len {
                                return Err("output overflow");
                            }
                            out.push(sym as u8);
                        }
                        256 => break,
                        257..=285 => {
                            let idx = (sym - 257) as usize;
                            let length = LEN_BASE[idx] + reader.read_bits(LEN_EXTRA[idx])? as usize;
                            let dsym = dist_tree.decode(&mut reader)? as usize;
                            if dsym >= 30 {
                                return Err("invalid dist symbol");
                            }
                            let dist =
                                DIST_BASE[dsym] + reader.read_bits(DIST_EXTRA[dsym])? as usize;
                            if dist == 0 || dist > out.len() || out.len() + length > expected_len {
                                return Err("invalid backreference");
                            }
                            for _ in 0..length {
                                let byte = out[out.len() - dist];
                                out.push(byte);
                            }
                        }
                        _ => return Err("invalid literal symbol"),
                    }
                }
            }
            _ => return Err("invalid block type"),
        }
        if bfinal == 1 {
            break;
        }
    }
    reader.align_byte();
    let expected_adler = reader.read_aligned_u32_be()?;
    if adler32(&out) != expected_adler {
        return Err("adler mismatch");
    }
    Ok(out)
}
