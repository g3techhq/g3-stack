//! Runtime telemetry: only g3-telemetry's fixed-shape events reach the log
//! (`request_complete`, `service_event`, `runtime_panic`). No dependency
//! events, span fields, environment-selected verbosity or panic payloads.
//! Codes are literals, never formatted from an error, input or account.
pub use g3_telemetry::{Outcome, event, init, request_complete};
