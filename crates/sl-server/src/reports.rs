//! The reporting threads of CheaterReport: ingamereport.php, then the Discord webhook.
use crate::{central, shared::Shared};
use sl_config::GameConfig;
use sl_game::{Report, ReportReply};
use tokio::sync::mpsc::UnboundedSender;
use tracing::{error, info};

/// `IssueReport` for a global report, `LogReport` and `SubmitReport` for the webhook.
pub async fn send(report: Report, cfg: GameConfig, url: String, shared: std::sync::Arc<Shared>, port: u16, replies: UnboundedSender<ReportReply>) {
    let answer = |reply: Option<ReportReply>| {
        if let Some(reply) = reply {
            let _ = replies.send(reply);
        }
    };
    let ip = shared.ip.read().clone();
    if report.global() {
        let form = report.form(&shared.token.read(), port, &ip);
        let result = match form {
            Some(form) => central::post_form(&url, form).await,
            None => Err("Value cannot be null.".into()),
        };
        if let Err(e) = &result {
            error!("[HOST] Error during **SENDING** player report:\n{e}");
        }
        answer(report.answer(result.as_deref().map_err(|_| ())));
        if !cfg.report_send_using_discord_webhook {
            return;
        }
    }
    let (url, body) = report.webhook(&cfg, &format!("{ip}:{port}"));
    let sent = central::post(url, body, "application/json").await;
    if let Err(e) = &sent {
        info!("Failed to send report by webhook: {e}");
    }
    answer(report.webhook_answer(sent.is_ok()));
}
