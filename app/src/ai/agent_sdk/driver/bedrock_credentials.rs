//! Inert driver Bedrock OIDC refresh loop stub for warp-cn-lite.
use std::time::Duration;

use warpui::ModelSpawner;

use super::AgentDriver;

#[allow(dead_code)]
pub(crate) const BEDROCK_CREDENTIALS_REFRESH_INTERVAL: Duration = Duration::from_secs(50 * 60);

pub(crate) async fn refresh_loop(
    _task_id: String,
    _role_arn: String,
    _region: String,
    _foreground: &ModelSpawner<AgentDriver>,
) {
    futures::future::pending::<()>().await;
}
