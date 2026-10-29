//! Process wiring owns startup diagnostics and graceful listener shutdown.

use palomar::{config::Config, router, state::AppState};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "Palomar failed");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut config = Config::from_env()?;
    let persistence = config
        .persist
        .clone()
        .map(palomar::persistence::Persistence::open)
        .transpose()?;
    let address = config.address();
    let listener = TcpListener::bind(address).await.map_err(|source| {
        std::io::Error::new(source.kind(), format!("could not bind {address}: {source}"))
    })?;
    let bound_address = listener.local_addr()?;
    config.port = bound_address.port();
    let state = AppState::new(config);
    if let Some(file) = &persistence {
        file.restore(&state)?;
    }
    tracing::info!(address = %bound_address, "Palomar listening");
    let checkpoint_stop = tokio_util::sync::CancellationToken::new();
    let checkpoint_task =
        persistence.map(|file| tokio::spawn(file.run(state.clone(), checkpoint_stop.clone())));
    let shutdown_state = state.clone();
    let result = axum::serve(listener, router(state.clone()))
        .with_graceful_shutdown(async move {
            shutdown().await;
            shutdown_state.shutdown();
        })
        .await;
    state.shutdown();
    state.wait_for_shutdown().await;
    checkpoint_stop.cancel();
    if let Some(task) = checkpoint_task {
        task.await??;
    }
    result?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => tokio::select! {
                result = tokio::signal::ctrl_c() => {
                    if let Err(error) = result { tracing::error!(%error, "failed to listen for Ctrl-C"); }
                }
                _ = terminate.recv() => {}
            },
            Err(error) => {
                tracing::error!(%error, "failed to install termination handler");
            }
        }
    }
    #[cfg(not(unix))]
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::error!(%error, "failed to listen for Ctrl-C");
    }
    tracing::info!("Palomar shutting down");
}
