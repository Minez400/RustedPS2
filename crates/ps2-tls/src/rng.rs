//! Zero-allocation `#![no_std]` SHA-256 counter-mode DRBG seeded from EE hardware timers.

use crate::sha256::Sha256;

#[cfg(not(target_arch = "mips"))]
fn next_reseed_seq() -> u32 {
    use core::sync::atomic::{AtomicU32, Ordering};
    static RESEED_COUNTER: AtomicU32 = AtomicU32::new(1);
    RESEED_COUNTER.fetch_add(1, Ordering::Relaxed)
}

#[cfg(target_arch = "mips")]
fn next_reseed_seq() -> u32 {
    static RESEED_COUNTER: ps2_hal::critical::CriticalCell<u32> =
        ps2_hal::critical::CriticalCell::new(1);
    RESEED_COUNTER.with(|cur| {
        let prev = *cur;
        *cur = prev.wrapping_add(1);
        prev
    })
}

/// Deterministic / hardware-seeded CSPRNG for TLS 1.3 `ClientHello.random` and ephemeral `X25519` keys.
pub struct TlsRng {
    key: [u8; 32],
    counter: u64,
}

impl Drop for TlsRng {
    fn drop(&mut self) {
        crate::zeroize_bytes(&mut self.key);
        let mut c = self.counter.to_le_bytes();
        crate::zeroize_bytes(&mut c);
        self.counter = 0;
    }
}

impl TlsRng {
    /// Creates a deterministic RNG from an explicit 256-bit seed (ideal for RFC 8448 vector tests).
    #[inline]
    pub const fn from_seed(seed: [u8; 32]) -> Self {
        Self {
            key: seed,
            counter: 1,
        }
    }

    /// Seeds the DRBG from PlayStation 2 EE hardware timers (`T0`, `T1`, `T2`), monotonic call
    /// counters, and stack address jitter (falling back cleanly on host targets).
    pub fn from_hardware_entropy() -> Self {
        let mut h = Sha256::new();
        let seq = next_reseed_seq();
        h.update(&seq.to_le_bytes());
        let stack_probe = (&seq as *const u32 as usize) as u64;
        h.update(&stack_probe.to_le_bytes());

        #[cfg(target_arch = "mips")]
        {
            use ps2_hal::timer::{read_channel_counter16, TimerChannel};
            for round in 0u32..16 {
                let t0 = read_channel_counter16(TimerChannel::Timer0);
                let t1 = read_channel_counter16(TimerChannel::Timer1);
                let t2 = read_channel_counter16(TimerChannel::Timer2);
                h.update(&round.to_le_bytes());
                h.update(&t0.to_le_bytes());
                h.update(&t1.to_le_bytes());
                h.update(&t2.to_le_bytes());
                // Short varying spin to harvest bus / interrupt timing jitter between samples.
                let spins = (t0 & 0x1F) + 7;
                for s in 0..spins {
                    core::hint::black_box(s);
                }
            }
        }

        #[cfg(not(target_arch = "mips"))]
        {
            h.update(b"rustedps2-host-tls-rng-v1");
            for round in 0u32..4 {
                h.update(&(seq.wrapping_mul(0x9E37_79B9).wrapping_add(round)).to_le_bytes());
            }
        }

        Self::from_seed(h.finalize())
    }

    /// Mixes additional runtime entropy (e.g. RTC clock bytes or network RTT) into the DRBG state.
    pub fn mix_entropy(&mut self, extra: &[u8]) {
        let mut h = Sha256::new();
        h.update(&self.key);
        h.update(&self.counter.to_le_bytes());
        h.update(extra);
        self.key = h.finalize();
        self.counter = self.counter.wrapping_add(1);
    }

    /// Generates cryptographically derived random bytes and ratchets the internal key forward.
    pub fn fill_bytes(&mut self, out: &mut [u8]) {
        let mut pos = 0usize;
        while pos < out.len() {
            let mut h = Sha256::new();
            h.update(&self.key);
            h.update(&self.counter.to_le_bytes());
            let mut block = h.finalize();
            self.counter = self.counter.wrapping_add(1);
            let take = (out.len() - pos).min(32);
            out[pos..pos + take].copy_from_slice(&block[..take]);
            crate::zeroize_bytes(&mut block);
            pos += take;
        }
        // Forward secrecy ratchet: derive fresh key so past outputs cannot be recovered from state.
        let mut rekey = Sha256::new();
        rekey.update(b"rekey");
        rekey.update(&self.key);
        rekey.update(&self.counter.to_le_bytes());
        self.key = rekey.finalize();
    }
}
