//! Axum HTTP routes for `/api/v1/auth/*`.

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{delete, get, post},
};

use crate::{
    AppState,
    domain::auth::{
        ActionStatusResponse, AuthTokenPair, LoginInput, LogoutInput, OtpDispatchedResponse,
        RefreshInput, RegisterInput, ResetPasswordInput, SendOtpInput, User, UserDeviceDto,
        VerifyOtpInput, VerifyOtpResponse,
    },
    modules::auth::usecase::{auth_flow, otp_flow},
    pkg::{
        error::AppResult,
        middleware::{auth_guard::AuthUserContext, correlation_id::CorrelationId},
        response::ApiResponse,
    },
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/register", post(register_handler))
        .route("/login", post(login_handler))
        .route("/send-otp", post(send_otp_handler))
        .route("/verify-otp", post(verify_otp_handler))
        .route("/refresh", post(refresh_handler))
        .route("/logout", post(logout_handler))
        .route("/reset-password", post(reset_password_handler))
        .route("/me", get(me_handler))
        .route("/devices", get(list_devices_handler))
        .route("/devices/{device_id}", delete(revoke_device_handler))
}

async fn register_handler(
    State(state): State<AppState>,
    correlation_id: CorrelationId,
    Json(input): Json<RegisterInput>,
) -> AppResult<ApiResponse<AuthTokenPair>> {
    let data = auth_flow::register(&state.auth_repo, &state.config.jwt, input).await?;
    Ok(ApiResponse::created(
        data,
        "Akun Yomiri berhasil didaftarkan",
        correlation_id.as_str(),
    ))
}

async fn login_handler(
    State(state): State<AppState>,
    correlation_id: CorrelationId,
    Json(input): Json<LoginInput>,
) -> AppResult<ApiResponse<AuthTokenPair>> {
    let data = auth_flow::login(&state.auth_repo, &state.config.jwt, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Berhasil masuk ke akun Yomiri",
        correlation_id.as_str(),
    ))
}

async fn send_otp_handler(
    State(state): State<AppState>,
    correlation_id: CorrelationId,
    Json(input): Json<SendOtpInput>,
) -> AppResult<ApiResponse<OtpDispatchedResponse>> {
    let data = otp_flow::send_otp(&state.cache, &state.mailer, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Kode verifikasi OTP telah dikirim ke email Anda",
        correlation_id.as_str(),
    ))
}

async fn verify_otp_handler(
    State(state): State<AppState>,
    correlation_id: CorrelationId,
    Json(input): Json<VerifyOtpInput>,
) -> AppResult<ApiResponse<VerifyOtpResponse>> {
    let data =
        auth_flow::verify_otp(&state.cache, &state.auth_repo, &state.config.jwt, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Kode verifikasi OTP berhasil dikonfirmasi",
        correlation_id.as_str(),
    ))
}

async fn refresh_handler(
    State(state): State<AppState>,
    correlation_id: CorrelationId,
    Json(input): Json<RefreshInput>,
) -> AppResult<ApiResponse<AuthTokenPair>> {
    let data = auth_flow::refresh_tokens(&state.auth_repo, &state.config.jwt, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Sesi token berhasil diperbarui",
        correlation_id.as_str(),
    ))
}

async fn logout_handler(
    State(state): State<AppState>,
    correlation_id: CorrelationId,
    Json(input): Json<LogoutInput>,
) -> AppResult<ApiResponse<ActionStatusResponse>> {
    let data = auth_flow::logout(&state.auth_repo, None, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Sesi berhasil dikeluarkan",
        correlation_id.as_str(),
    ))
}

async fn reset_password_handler(
    State(state): State<AppState>,
    correlation_id: CorrelationId,
    Json(input): Json<ResetPasswordInput>,
) -> AppResult<ApiResponse<ActionStatusResponse>> {
    let data = auth_flow::reset_password(&state.cache, &state.auth_repo, input).await?;
    Ok(ApiResponse::ok(
        data,
        "Kata sandi berhasil diperbarui",
        correlation_id.as_str(),
    ))
}

async fn me_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
) -> AppResult<ApiResponse<User>> {
    let data = auth_flow::get_me(&state.auth_repo, auth_user.user_id).await?;
    Ok(ApiResponse::ok(
        data,
        "Profil akun aktif",
        correlation_id.as_str(),
    ))
}

async fn list_devices_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
) -> AppResult<ApiResponse<Vec<UserDeviceDto>>> {
    let data = auth_flow::list_devices(
        &state.auth_repo,
        auth_user.user_id,
        auth_user.device_id.as_deref(),
    )
    .await?;
    Ok(ApiResponse::ok(
        data,
        "Daftar perangkat aktif",
        correlation_id.as_str(),
    ))
}

async fn revoke_device_handler(
    State(state): State<AppState>,
    auth_user: AuthUserContext,
    correlation_id: CorrelationId,
    Path(device_id): Path<String>,
) -> AppResult<ApiResponse<ActionStatusResponse>> {
    let data = auth_flow::revoke_device(&state.auth_repo, auth_user.user_id, &device_id).await?;
    Ok(ApiResponse::ok(
        data,
        "Sesi perangkat berhasil dicabut",
        correlation_id.as_str(),
    ))
}
