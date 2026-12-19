//! Runtime telemetry: only g3-telemetry's fixed-shape events reach the log
//! (`request_complete`, `service_event`, `runtime_panic`). No dependency
//! events, span fields, environment-selected verbosity or panic payloads.
//! Codes are literals, never formatted from an error, input or account.
//!
//! With `G3_OTLP_ENDPOINT` set, each request is also a trace: the page's
//! server call, the request, and SurrealDB's spans for its queries (the
//! patched SDK sends the trace on; see patches/). Name a query in traces with
//! `.traced("note.list")` before awaiting it.
pub use g3_telemetry::{
    Outcome, Traced, client_spans_router, event, fault_detail, request_complete,
};

/// Installs the logger and the panic hook, naming this service in traces, and
/// has SurrealDB continue each request's trace.
pub fn init() {
    g3_telemetry::Logger::new()
        .service(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
        .init();
    surrealdb::set_trace_context(g3_telemetry::traceparent);
}
