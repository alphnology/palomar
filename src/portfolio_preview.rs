//! Hypothetical local allowance decisions from a copy of retained delivery receipts.
use crate::{
    engine::EngineError,
    errors::GraphError,
    model::Db,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Request, State},
};
use palomar_domain::{
    bsuid,
    messaging_limits::{Admission, Allowance, WINDOW_SECONDS},
};
use serde_json::{Value, json};

fn allowance(params: &Params) -> Result<Allowance, EngineError> {
    match params.value("allowance") {
        Some(Value::String(value)) if value == "unlimited" => Ok(Allowance::Unlimited),
        Some(value) => match crate::params::unsigned(value) {
            Some(250) => Ok(Allowance::Default250),
            Some(2000) => Ok(Allowance::TwoThousand),
            Some(10_000) => Ok(Allowance::TenThousand),
            Some(100_000) => Ok(Allowance::HundredThousand),
            _ => Err(EngineError::Invalid(
                "Local allowance must be 250, 2000, 10000, 100000 or unlimited.",
            )),
        },
        None => Err(EngineError::Invalid(
            "An explicit local allowance is required.",
        )),
    }
}
fn preview(db: &Db, params: &Params, now: u64) -> Result<Value, EngineError> {
    if params
        .entries()
        .any(|(key, _)| !matches!(key.as_str(), "phone_number_id" | "recipient" | "allowance"))
    {
        return Err(EngineError::Invalid("Unknown allowance preview parameter."));
    }
    let phone = params.required("phone_number_id")?;
    let waba = db.phone_waba(phone)?;
    let business = db.bsuid_scope(waba);
    let value = params.required("recipient")?;
    let recipient = if bsuid::is_bsuid(value) {
        db.resolve_user(waba, value)?
    } else {
        crate::params::wa_id(value)?.to_owned()
    };
    crate::users::validate(&recipient)?;
    let allowance = allowance(params)?;
    let outside = db
        .windows
        .get(&(phone.to_owned(), recipient.clone()))
        .is_none_or(|at| now.saturating_sub(*at) >= WINDOW_SECONDS);
    let result = db
        .portfolio_usage
        .preview(business, &recipient, allowance, outside, now)?;
    let admission = match result.admission {
        Admission::Exempt => "exempt",
        Admission::ExistingRecipient => "existing_recipient",
        Admission::Available => "available",
        Admission::Exhausted => "exhausted",
    };
    Ok(
        json!({"scope":"local_portfolio_allowance_preview","enforced":false,"business_id":business,"phone_number_id":phone,"observed_at":now,
        "allowance":allowance.recipients(),"unlimited":allowance==Allowance::Unlimited,"local_admission":admission,
        "observed_unique_recipients":result.usage,"complete_local_window":result.complete,"outside_service_window":outside,
        "window_seconds":WINDOW_SECONDS,"coverage":"retained_local_delivery_observations"}),
    )
}
pub(crate) async fn inspect(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    preview(&state.inner.db.read(), &params, state.now())
        .map(Json)
        .map_err(|error| GraphError::engine(&trace, error))
}
