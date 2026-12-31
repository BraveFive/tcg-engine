//! 自前の乱数（SplitMix64）。環境やライブラリの版で結果が変わらないようにする（spec 4.2）。

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rng {
    state: u64,
}

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0 以上 `n` 未満の数を、偏りなく返す。`n` は 1 以上。
    pub(crate) fn below(&mut self, n: usize) -> usize {
        let n = n as u64;
        // 割り切れない端の分を捨てて引き直し、偏りをなくす
        let reject = (u64::MAX % n + 1) % n;
        loop {
            let x = self.next();
            if x <= u64::MAX - reject {
                #[allow(clippy::cast_possible_truncation)]
                return (x % n) as usize;
            }
        }
    }

    pub(crate) fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Rng;

    /// SplitMix64 の公開されている参照値。変わると、保存した対戦やリプレイが再現できなくなる。
    #[test]
    fn matches_reference_values() {
        let mut r = Rng::new(1_234_567);
        assert_eq!(r.next(), 6_457_827_717_110_365_317);
        assert_eq!(r.next(), 3_203_168_211_198_807_973);
    }

    #[test]
    fn below_covers_the_whole_range() {
        let mut r = Rng::new(1);
        let mut seen = [0; 3];
        for _ in 0..3000 {
            seen[r.below(3)] += 1;
        }
        assert!(seen.iter().all(|n| (900..1100).contains(n)), "{seen:?}");
    }

    /// 三枚の並べ方六通りが、同じくらいの割合で出る。
    #[test]
    fn shuffle_is_fair() {
        let mut r = Rng::new(1);
        let mut seen = std::collections::BTreeMap::new();
        for _ in 0..6000 {
            let mut v = [0, 1, 2];
            r.shuffle(&mut v);
            *seen.entry(v).or_insert(0) += 1;
        }
        assert_eq!(seen.len(), 6);
        assert!(seen.values().all(|n| (900..1100).contains(n)), "{seen:?}");
    }

    #[test]
    fn shuffle_keeps_items_and_changes_order() {
        let mut v: Vec<u32> = (0..50).collect();
        Rng::new(7).shuffle(&mut v);
        assert_ne!(v, (0..50).collect::<Vec<_>>());
        v.sort_unstable();
        assert_eq!(v, (0..50).collect::<Vec<_>>());
    }
}
