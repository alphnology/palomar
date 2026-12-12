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
    let base_url = config.base_url();
    let auth_mode = match config.auth_mode {
        palomar::config::AuthMode::Lenient => "lenient (any nonempty token is accepted)",
        palomar::config::AuthMode::Strict => "strict",
    };
    let persist = config.persist.clone();
    let state = AppState::new(config)?;
    if let Some(file) = &persistence {
        file.restore(&state)?;
    }
    tracing::info!(address = %bound_address, "Palomar listening");
    // A readable summary for people; the structured line above is for tooling.
    let ui = if cfg!(feature = "embed-ui") {
        format!("  Portal:     {base_url}/portal\n  Simulator:  {base_url}/simulator\n")
    } else {
        "  Portal/simulator: not embedded (build with --features embed-ui)\n".into()
    };
    let persistence_line = persist.map_or_else(
        || "in memory (reset on restart)".to_owned(),
        |path| path.display().to_string(),
    );
    eprintln!(
        "\n  Graph API:  {base_url}/v26.0\n{ui}  Auth mode:  {auth_mode}\n  State:      {persistence_line}\n"
    );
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
