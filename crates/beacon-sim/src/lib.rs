//! Deterministic simulation engine, scenarios, traffic, metrics and traces.

#![deny(missing_docs)]

pub mod scenario;

pub use scenario::{
    builtin_scenario, builtin_scenarios, demo_scenario, EventAction, FlowSpec, NodeSpec,
    Scenario, ScenarioError, ScenarioEvent,
};
