use mm_model::Document;
use std::time::{SystemTime, UNIX_EPOCH};

const ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const ID_LEN: usize = 26;

/// 生成新主题和新画布的 ID：26 位小写字母和数字。
pub(crate) struct IdSource(u64);

impl IdSource {
    pub fn seeded(seed: u64) -> Self {
        // xorshift 的状态不能为 0。
        Self(seed | 1)
    }

    pub fn from_clock() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self::seeded(nanos ^ (u64::from(std::process::id()) << 32))
    }

    fn word(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// 生成一个文档里没用过的 ID，已删除主题的 ID 也会避开。
    pub fn next(&mut self, doc: &Document) -> String {
        loop {
            let mut id = String::with_capacity(ID_LEN);
            while id.len() < ID_LEN {
                let mut word = self.word();
                for _ in 0..12 {
                    if id.len() < ID_LEN {
                        id.push(ALPHABET[(word % 36) as usize] as char);
                        word /= 36;
                    }
                }
            }
            if !doc.knows_id(&id) {
                return id;
            }
        }
    }
}
