# Changelog

All notable changes to Beacon are documented here. The project follows semantic
versioning once it leaves the 0.1 line.

## [Unreleased]

## [0.1.0] - 2026-12-01

### Added

- Cargo workspace with standard-library-only crates: core, json, radio, mac,
  route, sim, studio and the Beacon launcher.
- Deterministic RNG, bounded data structures, and strict JSON parsing.
- Radio propagation, obstacles, link quality, interference and topology cuts.
- Bounded MAC queues, backoff, retries and duplicate suppression.
- AODV-style discovery, forwarding, repair and route tables.
- Deterministic simulation, traffic, metrics, traces and scenario files.
- Loopback HTTP/SSE Studio with embedded map UI.
- Tests, fuzz harness, benchmark harness and documentation.
