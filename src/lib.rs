#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::all, clippy::pedantic)]

use sha3::{Digest, Sha3_256};
use panoptic_abi::{scrub_bytes, EntropySource, PanopticError, Seed32};

/// Contrat matériel strict : le CPU doit fournir un compteur de cycles.
pub trait HardwareClock {
    fn read_cycles(&self) -> u64;
}

/// Le piège à entropie (Harvester). LA STRUCTURE QUI MANQUAIT.
pub struct EntropyHarvester<C: HardwareClock> {
    clock: C,
    sponge: Sha3_256,
}

impl<C: HardwareClock> EntropyHarvester<C> {
    pub fn new(clock: C) -> Self {
        Self {
            clock,
            sponge: Sha3_256::new(),
        }
    }

    /// Pertube le piepeline CPU pour capturer le bruit thermique.
    #[inline(never)]
    fn induce_jitter(&self) -> u8 {
        let start = self.clock.read_cycles();

        let mut black_hole = 0u64;
        for i in 0..64 {
            black_hole = black_hole.wrapping_add(i ^ start);
        }

        let end = self.clock.read_cycles();
        u8::from(((end.wrapping_sub(start) ^ black_hole) & 1) != 0)
    }

    /// Distillation brute via Keccak (SHA-3).
    pub fn forge_seed(&mut self) -> [u8; 32] {
        let mut raw_noise = [0u8; 128];

        for byte in &mut raw_noise {
            let mut b = 0u8;
            for _ in 0..8 {
                b = (b << 1) | self.induce_jitter();
            }
            *byte = b;
        }

        self.sponge.update(raw_noise);
        let result = self.sponge.finalize_reset();

        let mut seed = [0u8; 32];
        seed.copy_from_slice(&result);

        // LE RETOUR QUI MANQUAIT 
        seed
    }
}

impl<C: HardwareClock> EntropySource for EntropyHarvester<C> {
    fn fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), PanopticError> {
        for chunk in dest.chunks_mut(32) {
            let mut block = self.forge_seed();
            chunk.copy_from_slice(&block[..chunk.len()]);
            scrub_bytes(&mut block);
        }
        Ok(())
    }

    fn next_seed(&mut self) -> Result<Seed32, PanopticError> {
        Ok(Seed32(self.forge_seed()))
    }
}

#[cfg(test)]
mod tests {
    use core::cell::Cell;

    use super::{EntropyHarvester, EntropySource, HardwareClock};

    struct MockClock(Cell<u64>);

    impl HardwareClock for MockClock {
        fn read_cycles(&self) -> u64 {
            let cur = self.0.get();
            self.0.set(cur.wrapping_add(13));
            cur
        }
    }

    #[test]
    fn abi_entropy_source_fills_and_seeds() {
        let mut harvester = EntropyHarvester::new(MockClock(Cell::new(1)));
        let mut buf = [0u8; 48];
        harvester.fill_bytes(&mut buf).expect("fill_bytes ok");
        assert_ne!(buf, [0u8; 48]);

        let seed = harvester.next_seed().expect("next_seed ok");
        assert_ne!(seed.0, [0u8; 32]);
    }
}
