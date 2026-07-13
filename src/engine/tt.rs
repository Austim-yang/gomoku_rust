use crate::core::traits::Move;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum NodeType {
    Exact = 0,
    LowerBound = 1,
    UpperBound = 2,
}

impl NodeType {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => NodeType::Exact,
            1 => NodeType::LowerBound,
            2 => NodeType::UpperBound,
            _ => NodeType::Exact,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TTEntry<M: Move> {
    pub key: u64,
    pub move_obj: M,
    pub score: i32,
    pub depth: u8,
    pub node_type: NodeType,
    pub age: u8,
}

#[repr(C, align(64))]
struct Bucket {
    keys: [AtomicU64; 4],
    data: [AtomicU64; 4],
}

impl Bucket {
    fn new() -> Self {
        Self {
            keys: [
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
            ],
            data: [
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
            ],
        }
    }
}

pub struct TranspositionTable<M: Move> {
    buckets: Vec<Bucket>,
    mask: usize,
    _phantom: std::marker::PhantomData<M>,
}

impl<M: Move> TranspositionTable<M> {
    pub fn new(size_mb: usize) -> Self {
        let bucket_size = std::mem::size_of::<Bucket>();
        let num_buckets = (size_mb * 1024 * 1024) / bucket_size;

        let mut size = 1;
        while size <= num_buckets {
            size *= 2;
        }

        let mut buckets = Vec::with_capacity(size);
        for _ in 0..size {
            buckets.push(Bucket::new());
        }

        Self {
            buckets,
            mask: size - 1,
            _phantom: std::marker::PhantomData,
        }
    }

    pub fn clear(&self) {
        for bucket in self.buckets.iter() {
            for i in 0..4 {
                bucket.keys[i].store(0, Ordering::Relaxed);
                bucket.data[i].store(0, Ordering::Relaxed);
            }
        }
    }

    pub fn store(&self, key: u64, depth: u8, score: i32, node_type: NodeType, m: M, age: u8) {
        let idx = (key as usize) >> 2;
        let bucket_idx = idx & self.mask;

        let bucket = unsafe { self.buckets.get_unchecked(bucket_idx) };

        let mut best_replace_idx = 0;
        let mut min_score = i32::MAX;
        let mut found = false;

        for i in 0..4 {
            let entry_key = bucket.keys[i].load(Ordering::Relaxed);

            if entry_key == key {
                let old_data = bucket.data[i].load(Ordering::Relaxed);
                let old_depth = ((old_data >> 48) & 0xFF) as u8;

                if depth >= old_depth || age != ((old_data >> 56) & 0x3F) as u8 {
                    let data = Self::pack(score, m, depth, age, node_type);
                    bucket.data[i].store(data, Ordering::Relaxed);
                }
                found = true;
                break;
            }

            if !found {
                let entry_data = bucket.data[i].load(Ordering::Relaxed);
                let entry_age = ((entry_data >> 56) & 0x3F) as u8;
                let entry_depth = ((entry_data >> 48) & 0xFF) as u8;

                let replace_score = if entry_key == 0 {
                    -10000
                } else if entry_age != age {
                    -1000 + (entry_depth as i32)
                } else {
                    entry_depth as i32
                };

                if replace_score < min_score {
                    min_score = replace_score;
                    best_replace_idx = i;
                }
            }
        }

        if !found {
            let data = Self::pack(score, m, depth, age, node_type);
            bucket.data[best_replace_idx].store(data, Ordering::Relaxed);
            bucket.keys[best_replace_idx].store(key, Ordering::Relaxed);
        }
    }

    #[inline(always)]
    pub fn prefetch(&self, key: u64) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use core::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};

            let idx = (key as usize) >> 2;
            let bucket_idx = idx & self.mask;

            let ptr = self.buckets.as_ptr().add(bucket_idx) as *const i8;

            _mm_prefetch::<_MM_HINT_T0>(ptr);
        }

        // 非 x86_64 平台不做任何操作，会被编译器优化掉
        #[cfg(not(target_arch = "x86_64"))]
        {
            let _ = key;
        }
    }

    pub fn probe(&self, key: u64) -> Option<TTEntry<M>> {
        let idx = (key as usize) >> 2;
        let bucket_idx = idx & self.mask;
        let bucket = unsafe { self.buckets.get_unchecked(bucket_idx) };

        #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
        unsafe {
            let keys_ptr = bucket.keys.as_ptr() as *const __m256i;
            let keys_vec = _mm256_load_si256(keys_ptr);

            let target_vec = _mm256_set1_epi64x(key as i64);

            let cmp = _mm256_cmpeq_epi64(keys_vec, target_vec);

            let mask = _mm256_movemask_pd(_mm256_castsi256_pd(cmp));

            if mask != 0 {
                let idx = mask.trailing_zeros() as usize;

                let data = bucket.data.get_unchecked(idx).load(Ordering::Relaxed);

                if bucket.keys.get_unchecked(idx).load(Ordering::Relaxed) == key {
                    return Some(Self::unpack(key, data));
                }
            }
            return None;
        }

        #[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
        {
            for i in 0..4 {
                if bucket.keys[i].load(Ordering::Relaxed) == key {
                    let data = bucket.data[i].load(Ordering::Relaxed);
                    // Double check key integrity
                    if bucket.keys[i].load(Ordering::Relaxed) == key {
                        return Some(Self::unpack(key, data));
                    }
                }
            }
            None
        }
    }

    pub fn hashfull(&self) -> u16 {
        let sample = 1000.min(self.buckets.len());
        let mut count = 0;
        for i in 0..sample {
            let bucket = unsafe { self.buckets.get_unchecked(i) };
            for k in 0..4 {
                if bucket.keys[k].load(Ordering::Relaxed) != 0 {
                    count += 1;
                }
            }
        }
        (count * 1000 / (sample * 4)) as u16
    }

    #[inline(always)]
    fn pack(score: i32, m: M, depth: u8, age: u8, node_type: NodeType) -> u64 {
        let s = (score as u32) as u64;
        let mv = m.as_u16() as u64;
        let d = depth as u64;
        let a = (age & 0x3F) as u64;
        let t = node_type as u64;

        s | (mv << 32) | (d << 48) | (a << 56) | (t << 62)
    }

    #[inline(always)]
    fn unpack(key: u64, data: u64) -> TTEntry<M> {
        let score = (data & 0xFFFF_FFFF) as i32;
        let mv_u16 = ((data >> 32) & 0xFFFF) as u16;
        let depth = ((data >> 48) & 0xFF) as u8;
        let age = ((data >> 56) & 0x3F) as u8;
        let type_u8 = ((data >> 62) & 0x03) as u8;

        TTEntry {
            key,
            move_obj: M::from_u16(mv_u16),
            score,
            depth,
            node_type: NodeType::from_u8(type_u8),
            age,
        }
    }
}
