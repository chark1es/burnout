use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use burnout_api::{
    ApiError,
    ErrorCode::{self, *},
    ErrorResponse,
};
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub struct Error(pub ErrorCode, pub &'static str, pub Option<u32>);
impl Error {
    pub fn invalid() -> Self {
        Self(InvalidRequest, "Check the request and try again.", None)
    }
    pub fn internal() -> Self {
        Self(Internal, "Something went wrong. Please try again.", None)
    }
    pub fn signed_out() -> Self {
        Self(SignedOut, "Sign in again to continue.", None)
    }
    pub fn unavailable() -> Self {
        Self(
            EstimateUnavailable,
            "Estimates are unavailable. Try again later.",
            None,
        )
    }
    pub fn timeout() -> Self {
        Self(
            EstimateTimeout,
            "The estimate took too long. Try again.",
            None,
        )
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::internal()
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self.0 {
            EntitlementRequired => StatusCode::PAYMENT_REQUIRED,
            QuotaReached | RateLimited => StatusCode::TOO_MANY_REQUESTS,
            EstimateUnavailable | ResetUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            EstimateTimeout | Timeout => StatusCode::GATEWAY_TIMEOUT,
            InvalidImage | WeakPassword | InvalidCode => StatusCode::UNPROCESSABLE_ENTITY,
            EmailTaken => StatusCode::CONFLICT,
            BadCredentials | SignedOut => StatusCode::UNAUTHORIZED,
            ClientOutdated => StatusCode::UPGRADE_REQUIRED,
            NotFound => StatusCode::NOT_FOUND,
            MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            InvalidRequest => StatusCode::BAD_REQUEST,
            Forbidden => StatusCode::FORBIDDEN,
            TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Internal | Unknown => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let mut response = (
            status,
            Json(ErrorResponse {
                error: ApiError {
                    code: self.0,
                    message: self.1.into(),
                    retry_after_s: self.2,
                },
            }),
        )
            .into_response();
        if let Some(delay) = self.2 {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, delay.into());
        }
        response
    }
}
