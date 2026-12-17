//! Explicit local callback transport perturbations, bounded to a finite batch.
//! Choices are serialized in capture acceptance order, independent of task polling.
use crate::{
    engine::EngineError,
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Request, State},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    seed: u32,
    #[serde(default)]
    drop_bps: u16,
    #[serde(default)]
    duplicate_bps: u16,
    #[serde(default)]
    max_delay_ms: u32,
    #[serde(default = "batch_size")]
    captures: u16,
}
fn batch_size() -> u16 {
    100
}
impl Config {
    fn validate(&self) -> Result<(), EngineError> {
        if self.drop_bps > 10_000
            || self.duplicate_bps > 10_000
            || self.max_delay_ms > 60_000
            || !(1..=1000).contains(&self.captures)
        {
            return Err(EngineError::Invalid(
                "Scenario probabilities, delay or batch size exceed their bounds.",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Plan {
    pub seed: u32,
    pub sequence: u16,
    pub delay_ms: u32,
    pub copies: u8,
    pub dropped: bool,
}
#[derive(Debug)]
struct Batch {
    config: Config,
    used: u16,
    random: u64,
}
#[derive(Debug, Default)]
pub(crate) struct Runtime(Mutex<Option<Batch>>);
#[derive(Debug, Serialize)]
pub(crate) struct View {
    config: Option<Config>,
    used: u16,
    remaining: u16,
}
impl Runtime {
    pub fn clear(&self) {
        *self.0.lock() = None;
    }
    pub fn view(&self) -> View {
        self.0.lock().as_ref().map_or(
            View {
                config: None,
                used: 0,
                remaining: 0,
            },
            |b| View {
                config: Some(b.config.clone()),
                used: b.used,
                remaining: b.config.captures - b.used,
            },
        )
    }
    pub fn next(&self) -> Option<Plan> {
        let mut guard = self.0.lock();
        let batch = guard.as_mut()?;
        if batch.used == batch.config.captures {
            return None;
        }
        // SplitMix64: fixed algorithm and draw order (loss, duplication, latency).
        let loss = draw(&mut batch.random) % 10_000;
        let duplicate = draw(&mut batch.random) % 10_000;
        let delay = draw(&mut batch.random) % (u64::from(batch.config.max_delay_ms) + 1);
        batch.used += 1;
        let dropped = loss < u64::from(batch.config.drop_bps);
        Some(Plan {
            seed: batch.config.seed,
            sequence: batch.used,
            delay_ms: u32::try_from(delay).unwrap_or(batch.config.max_delay_ms),
            copies: if dropped {
                0
            } else if duplicate < u64::from(batch.config.duplicate_bps) {
                2
            } else {
                1
            },
            dropped,
        })
    }
}
fn draw(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}
pub(crate) async fn get(State(state): State<AppState>) -> Json<View> {
    Json(state.inner.scenarios.view())
}
pub(crate) async fn put(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<View>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let config: Config = serde_json::from_value(serde_json::Value::Object(
        params
            .entries()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    ))
    .map_err(|_| GraphError::invalid(&trace, "Invalid callback scenario configuration."))?;
    state
        .mutate(|_, _| {
            state.ensure_running()?;
            if !state.inner.scheduler.manual() {
                return Err(EngineError::Invalid(
                    "Callback scenarios require manual business time.",
                ));
            }
            config.validate()?;
            let random = u64::from(config.seed);
            *state.inner.scenarios.0.lock() = Some(Batch {
                config,
                used: 0,
                random,
            });
            Ok(Json(state.inner.scenarios.view()))
        })
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn clear(State(state): State<AppState>) -> Json<View> {
    state.mutate(|_, _| state.inner.scenarios.clear());
    Json(state.inner.scenarios.view())
}
