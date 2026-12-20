use crate::{Error, Result};

pub struct Rng([u64; 4]);

impl Rng {
    pub fn from_seed(mut seed: u64) -> Self {
        Self(std::array::from_fn(|_| {
            seed = seed.wrapping_add(0x9e3779b97f4a7c15);
            let mut x = seed;
            x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
            x ^ (x >> 31)
        }))
    }
    pub fn from_entropy() -> Result<Self> {
        loop {
            let mut bytes = [[0; 8]; 4];
            kestrel_sys::random::fill(bytes.as_flattened_mut()).map_err(Error::Sys)?;
            if bytes != [[0; 8]; 4] {
                return Ok(Self(bytes.map(u64::from_le_bytes)));
            }
        }
    }
    pub fn next_u64(&mut self) -> u64 {
        let [a, b, c, d] = &mut self.0;
        let result = b.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = *b << 17;
        *c ^= *a;
        *d ^= *b;
        *b ^= *c;
        *a ^= *d;
        *c ^= t;
        *d = d.rotate_left(45);
        result
    }
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
    pub fn fill(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(8) {
            for (dest, byte) in chunk.iter_mut().zip(self.next_u64().to_le_bytes()) {
                *dest = byte;
            }
        }
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        loop {
            let product = u128::from(self.next_u64()) * u128::from(n);
            let low = product as u64;
            if low >= n || low >= n.wrapping_neg() % n {
                return (product >> 64) as u64;
            }
        }
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        items.get(self.below(items.len() as u64) as usize)
    }
    pub fn chance(&mut self, num: u32, den: u32) -> bool {
        den != 0 && self.below(den.into()) < num.into()
    }
}
#[cfg(test)]
mod tests;
