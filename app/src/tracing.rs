//! Inert tracing stub for warp-cn-lite (drops 15 opentelemetry* crates).
use tracing::subscriber;

#[derive(Default)]
pub struct Initialization;

impl Initialization {
    pub fn log_initialization_warning(&mut self) {}
    pub(crate) fn shutdown(&mut self) {}
}

#[derive(Default)]
pub struct NoopTraceContext;

pub struct NoopContextGuard;

impl NoopTraceContext {
    pub fn attach(self) -> NoopContextGuard {
        NoopContextGuard
    }
}

pub fn init() -> anyhow::Result<Initialization> {
    let _ = subscriber::set_global_default(subscriber::NoSubscriber::new());
    Ok(Initialization)
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn create_child_process_handoff(
    _scope_file: &std::path::Path,
) -> Option<tempfile::TempPath> {
    None
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn init_child_process(
    _scope_file: &std::path::Path,
) -> anyhow::Result<(Initialization, NoopTraceContext)> {
    let _ = subscriber::set_global_default(subscriber::NoSubscriber::new());
    Ok((Initialization, NoopTraceContext))
}

#[cfg(not(target_family = "wasm"))]
pub fn start_auth_refresh(
    _client: std::sync::Arc<crate::server::server_api::managed_secrets::AppManagedSecretsClient>,
    _ctx: &mut warpui::AppContext,
) {
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn assign_run_credentials(
    _runtime_env: &mut std::collections::HashMap<String, String>,
    _client: std::sync::Arc<crate::server::server_api::managed_secrets::AppManagedSecretsClient>,
    _ctx: &mut warpui::AppContext,
) {
}
