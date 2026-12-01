//! Deterministic simulation engine, scenarios, traffic, metrics and traces.

#![deny(missing_docs)]

pub mod engine;
pub mod metrics;
pub mod scenario;
pub mod snapshot;
pub mod trace;
pub mod traffic;

pub use engine::{max_nodes, Sim, SimError, SimSummary, StepReport};
pub use metrics::{
    DropCause, MacTotals, MetricSample, Metrics, NodeGauge, NodeHealth, RouteTotals,
};
pub use scenario::{
    builtin_scenario, builtin_scenarios, demo_scenario, EventAction, FlowSpec, NodeSpec, Scenario,
    ScenarioError, ScenarioEvent,
};
pub use snapshot::{
    FlowSnapshot, LinkSnapshot, MetricsSnapshot, NodeSnapshot, RecentPacket, ScenarioInfo,
    Snapshot, TransmissionSnapshot,
};
pub use trace::{TraceEntry, TraceKind, TraceLog};
pub use traffic::{payload_for, TrafficGenerator, TrafficPacket};
