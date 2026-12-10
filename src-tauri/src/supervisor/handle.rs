//! The command channel between the Tauri commands and the supervisor loop.

use tokio::sync::{mpsc, oneshot};

#[derive(Debug)]
pub enum SupervisorCommand {
    AttachProcess(String, oneshot::Sender<Result<(), String>>),
    LaunchAndAttach(String, Option<String>, oneshot::Sender<Result<(), String>>),
    RestartSignalingServer,
    RestartExternalConnection(oneshot::Sender<Result<String, String>>),
}

/// What the Tauri commands use to talk to the supervisor loop.
#[derive(Clone)]
pub struct SupervisorHandle {
    tx: mpsc::Sender<SupervisorCommand>,
}

impl SupervisorHandle {
    pub fn new(tx: mpsc::Sender<SupervisorCommand>) -> Self {
        Self { tx }
    }

    /// Sends a command and waits for its reply. Channel failures read
    /// `앱 내부 오류: {e}`, as the commands always reported them.
    async fn ask<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<T, String>>) -> SupervisorCommand,
    ) -> Result<T, String> {
        let (resp_tx, resp_rx) = oneshot::channel();
        self.tx
            .send(make(resp_tx))
            .await
            .map_err(|e| format!("앱 내부 오류: {}", e))?;

        match resp_rx.await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(e)) => Err(e),
            Err(e) => Err(format!("앱 내부 오류: {}", e)),
        }
    }

    pub async fn attach(&self, proc_name: String) -> Result<(), String> {
        self.ask(|r| SupervisorCommand::AttachProcess(proc_name, r))
            .await
    }

    pub async fn launch_and_attach(
        &self,
        path: String,
        args: Option<String>,
    ) -> Result<(), String> {
        self.ask(|r| SupervisorCommand::LaunchAndAttach(path, args, r))
            .await
    }

    /// Fire and forget: the result of the restart reaches the user as a toast.
    pub async fn restart_local_server(&self) -> Result<(), String> {
        self.tx
            .send(SupervisorCommand::RestartSignalingServer)
            .await
            .map_err(|e| format!("재시작 실패: {}", e))
    }

    pub async fn restart_external(&self) -> Result<String, String> {
        self.ask(SupervisorCommand::RestartExternalConnection).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn closed_channel_reads_internal_error() {
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        let handle = SupervisorHandle::new(tx);
        assert_eq!(
            handle.attach("x".into()).await,
            Err("앱 내부 오류: channel closed".to_string())
        );
        assert_eq!(
            handle.restart_external().await,
            Err("앱 내부 오류: channel closed".to_string())
        );
        assert_eq!(
            handle.restart_local_server().await,
            Err("재시작 실패: channel closed".to_string())
        );
    }

    #[tokio::test]
    async fn dropped_reply_reads_internal_error() {
        let (tx, mut rx) = mpsc::channel(1);
        let handle = SupervisorHandle::new(tx);
        let ask = tokio::spawn(async move { handle.attach("x".into()).await });
        drop(rx.recv().await); // the command, with its reply sender, is dropped
        assert_eq!(
            ask.await.unwrap(),
            Err("앱 내부 오류: channel closed".to_string())
        );
    }
}
