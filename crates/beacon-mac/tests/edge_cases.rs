//! Edge and property tests for MAC state transitions.

use beacon_core::rng::Rng;
use beacon_core::PacketClass;
use beacon_mac::{
    BackoffConfig, DuplicateCache, MacConfig, MacQueue, MacScheduler, QueueConfig, TxOutcome,
};

#[test]
fn control_frames_are_initially_staggered_but_data_is_not() {
    let ids: Vec<u32> = (0..8).collect();
    let mut scheduler = MacScheduler::new(MacConfig::default(), &ids, 12345).unwrap();
    for &id in &ids {
        scheduler
            .submit(id, None, PacketClass::Control, vec![0], 0)
            .unwrap();
    }
    let first = scheduler.begin_slot(0);
    assert!(
        first.len() < ids.len(),
        "control deferral should stagger at least one node"
    );
    let mut data_scheduler = MacScheduler::new(MacConfig::default(), &ids, 12345).unwrap();
    for &id in &ids {
        data_scheduler
            .submit(id, Some((id + 1) % 8), PacketClass::Data, vec![0], 0)
            .unwrap();
    }
    assert_eq!(data_scheduler.begin_slot(0).len(), ids.len());
}

#[test]
fn disabled_node_loses_in_flight_frame() {
    let mut scheduler = MacScheduler::new(MacConfig::default(), &[0, 1], 7).unwrap();
    scheduler
        .submit(0, Some(1), PacketClass::Data, vec![0], 0)
        .unwrap();
    assert_eq!(scheduler.begin_slot(0).len(), 1);
    assert!(scheduler.is_in_flight(0));
    assert!(scheduler.set_enabled(0, false));
    assert!(!scheduler.is_in_flight(0));
    assert!(scheduler.begin_slot(1).is_empty());
    assert!(scheduler.stats(0).unwrap().disabled_drops >= 1);
    assert!(scheduler.set_enabled(0, true));
    assert!(scheduler.begin_slot(2).is_empty());
}

#[test]
fn aggregate_counters_equal_the_sum_of_nodes() {
    let ids: Vec<u32> = (0..12).collect();
    let mut scheduler = MacScheduler::new(MacConfig::default(), &ids, 91).unwrap();
    let mut rng = Rng::new(91);
    for tick in 0..300u64 {
        for &id in &ids {
            let _ = scheduler.submit(
                id,
                Some((id + 1) % 12),
                PacketClass::Data,
                vec![0; 8],
                tick,
            );
        }
        let tx = scheduler.begin_slot(tick);
        let outcomes: Vec<TxOutcome> = tx
            .iter()
            .map(|candidate| {
                if rng.chance(0.6) {
                    TxOutcome::unicast(candidate.src, candidate.dst().unwrap())
                } else {
                    TxOutcome::failed(candidate.src)
                }
            })
            .collect();
        scheduler.complete_slot(tick, &outcomes);
    }
    let aggregate = scheduler.aggregate_stats();
    let mut attempts = 0;
    let mut successes = 0;
    let mut failed = 0;
    let mut max_depth = 0;
    for &id in &ids {
        let stats = scheduler.stats(id).unwrap();
        attempts += stats.attempts;
        successes += stats.successes;
        failed += stats.failed_attempts;
        max_depth = max_depth.max(stats.max_queue_depth);
    }
    assert_eq!(aggregate.attempts, attempts);
    assert_eq!(aggregate.successes, successes);
    assert_eq!(aggregate.failed_attempts, failed);
    assert_eq!(aggregate.max_queue_depth, max_depth);
    assert_eq!(aggregate.attempts, aggregate.successes + aggregate.failed_attempts);
}

#[test]
fn duplicate_cache_handles_ten_thousand_entries_within_capacity() {
    let mut cache = DuplicateCache::new(64, 100_000);
    let mut rng = Rng::new(101);
    for tick in 0..10_000u64 {
        let src = rng.below(16) as u32;
        let id = rng.below(10_000);
        let _ = cache.check_and_insert(src, id, tick);
        assert!(cache.len() <= 64);
    }
    assert!(cache.evictions() > 0);
    assert_eq!(cache.inserts() + cache.hits(), 10_000);
}

#[test]
fn queue_priority_holds_with_large_queues() {
    let mut queue = MacQueue::new(QueueConfig::default()).unwrap();
    for id in 0..48u64 {
        queue
            .enqueue(beacon_mac::Frame::new(
                id,
                0,
                Some(1),
                PacketClass::Data,
                0,
                100,
                vec![0; 8],
            ).unwrap())
            .unwrap();
    }
    for id in 48..64u64 {
        queue
            .enqueue(beacon_mac::Frame::new(
                id,
                0,
                None,
                PacketClass::Control,
                0,
                100,
                vec![0; 8],
            ).unwrap())
            .unwrap();
    }
    let mut seen_control = 0;
    let mut last_class = PacketClass::Control;
    while let Some(frame) = queue.take_next(0) {
        seen_control += usize::from(frame.class == PacketClass::Control);
        last_class = frame.class;
    }
    assert_eq!(seen_control, 16);
    assert_eq!(last_class, PacketClass::Data);
    assert!(queue.is_empty());
}

#[test]
fn backoff_config_is_defended_against_zero_values() {
    let config = BackoffConfig {
        cw_min: 0,
        cw_max: 0,
    };
    let mut backoff = beacon_mac::Backoff::new(config);
    assert_eq!(backoff.window(), 1);
    let mut rng = Rng::new(0);
    backoff.on_failure(config, &mut rng);
    assert_eq!(backoff.remaining(), 1);
    for _ in 0..10 {
        backoff.tick();
    }
    assert!(backoff.ready());
}
