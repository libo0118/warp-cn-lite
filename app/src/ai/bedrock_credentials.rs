//! Inert Bedrock OIDC refresh loop stub for warp-cn-lite.
use std::time::Duration;

use warpui::ModelSpawner;

use super::agent_sdk::driver::AgentDriver;
use super::aws_credentials::BedrockOidcCredentialsConfig;
use crate::server::team_scope::RequestTeamScope;

#[allow(dead_code)]
pub(crate) const BEDROCK_CREDENTIALS_REFRESH_INTERVAL: Duration = Duration::from_secs(50 * 60);

pub(crate) async fn refresh_loop(
    _config: BedrockOidcCredentialsConfig,
    _request_scope: Option<RequestTeamScope>,
    _foreground: &ModelSpawner<AgentDriver>,
) {
    futures::future::pending::<()>().await;
}
