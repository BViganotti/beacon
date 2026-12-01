//! Property-style stress tests for the MAC scheduler without radio physics.

use beacon_core::rng::Rng;
use beacon_core::PacketClass;
use beacon_mac::{MacConfig, MacScheduler, TxOutcome};

#[test]
fn saturated_scheduler_stays_bounded_and_consistent() {
    let ids: Vec<u32> = (0..32).collect();
    let mut sched = MacScheduler::new(MacConfig::default(), &ids, 0x51AB_C0DE).unwrap();
    let mut rng = Rng::new(0xDEF_ACED);
    let mut offered = 0u64;
    let mut accepted = 0u64;
    for tick in 0..3000u64 {
        for &src in &ids {
            offered += 1;
            let dst = (src + 1) % 32;
            if sched
                .submit(src, Some(dst), PacketClass::Data, vec![0; 16], tick)
                .is_ok()
            {
                accepted += 1;
            }
            if tick % 25 == 0 {
                let _ = sched.submit(src, None, PacketClass::Control, vec![1; 8], tick);
            }
        }
        let tx = sched.begin_slot(tick);
        let outcomes: Vec<TxOutcome> = tx
            .iter()
            .map(|candidate| {
                if rng.chance(0.7) {
                    TxOutcome::unicast(candidate.src, candidate.dst().unwrap_or(candidate.src))
                } else {
                    TxOutcome::failed(candidate.src)
                }
            })
            .collect();
        sched.complete_slot(tick, &outcomes);
        for &id in &ids {
            assert!(sched.queue_len(id) <= 64);
            let stats = sched.stats(id).unwrap();
            assert!(stats.queue_depth <= 64);
            assert_eq!(
                stats.attempts,
                stats.successes + stats.failed_attempts,
                "attempt accounting drifted at tick {tick}"
            );
        }
        assert!(sched.total_pending() <= 32 * 64);
    }
    let total = sched.aggregate_stats();
    assert!(accepted < offered, "queues must reject under saturation");
    assert!(total.full_drops > 0);
    assert!(total.successes > 0);
    assert!(total.attempts >= total.successes);
    assert!(total.max_queue_depth <= 64);
}

#[test]
fn every_frame_drops_after_the_configured_attempts() {
    let mut config = MacConfig::default();
    config.max_retries = 3;
    let mut sched = MacScheduler::new(config, &[1, 2], 7).unwrap();
    for _ in 0..5 {
        sched
            .submit(1, Some(2), PacketClass::Data, vec![0], 0)
            .unwrap();
    }
    for tick in 0..500 {
        let tx = sched.begin_slot(tick);
        let outcomes: Vec<_> = tx.iter().map(|t| TxOutcome::failed(t.src)).collect();
        sched.complete_slot(tick, &outcomes);
    }
    let stats = sched.stats(1).unwrap();
    assert_eq!(stats.successes, 0);
    assert_eq!(stats.retry_drops, 5);
    assert_eq!(stats.attempts, 15);
    assert_eq!(sched.total_pending(), 0);
}

#[test]
fn deterministic_under_random_outcomes() {
    fn run(seed: u64) -> (u64, u64, u64, usize) {
        let ids: Vec<u32> = (0..12).collect();
        let mut sched = MacScheduler::new(MacConfig::default(), &ids, seed).unwrap();
        let mut rng = Rng::new(seed ^ 0x1234);
        for tick in 0..800u64 {
            for &src in &ids {
                let _ = sched.submit(
                    src,
                    Some((src + 3) % 12),
                    PacketClass::Data,
                    vec![0; 8],
                    tick,
                );
            }
            let tx = sched.begin_slot(tick);
            let outcomes: Vec<_> = tx
                .iter()
                .map(|t| {
                    if rng.chance(0.55) {
                        TxOutcome::broadcast(t.src, vec![1, 2])
                    } else {
                        TxOutcome::failed(t.src)
                    }
                })
                .collect();
            sched.complete_slot(tick, &outcomes);
        }
        let stats = sched.aggregate_stats();
        (
            stats.attempts,
            stats.successes,
            stats.failed_attempts,
            stats.max_queue_depth,
        )
    }
    assert_eq!(run(42), run(42));
    assert_ne!(run(42), run(43));
}
