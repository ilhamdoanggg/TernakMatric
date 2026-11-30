use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use shared_kernel::{AppError, UserId};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JwtTokenKind {
    Access,
    Refresh,
}

fn default_access_token_kind() -> JwtTokenKind {
    JwtTokenKind::Access
}

#[derive(Debug, Clone)]
pub struct JwtConfig {
    pub secret: String,
    pub refresh_secret: String,
    pub ttl_minutes: i64,
    pub refresh_ttl_days: i64,
}

impl JwtConfig {
    pub fn from_env() -> Self {
        let secret = std::env::var("JWT_SECRET")
            .unwrap_or_else(|_| "ternakmatric-dev-secret-change-in-prod".to_string());
        let refresh_secret = std::env::var("JWT_REFRESH_SECRET")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| format!("{secret}:refresh"));
        let ttl_minutes = std::env::var("JWT_TTL_MINUTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(60 * 24);
        let refresh_ttl_days = std::env::var("JWT_REFRESH_TTL_DAYS")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(30);
        Self {
            secret,
            refresh_secret,
            ttl_minutes,
            refresh_ttl_days,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JwtClaims {
    pub sub: Uuid,
    pub email: String,
    #[serde(default = "default_access_token_kind")]
    pub token_type: JwtTokenKind,
    #[serde(default = "Uuid::nil")]
    pub jti: Uuid,
    pub iat: i64,
    pub exp: i64,
}


#[derive(Debug, Clone)]
pub struct JwtService {
    cfg: JwtConfig,
}

impl JwtService {
    pub fn new(cfg: JwtConfig) -> Self {
        Self { cfg }
    }

    pub fn access_ttl_seconds(&self) -> i64 {
        self.cfg.ttl_minutes.saturating_mul(60)
    }

    pub fn refresh_ttl_seconds(&self) -> i64 {
        self.cfg.refresh_ttl_days.saturating_mul(86_400)
    }

    pub fn issue_token(&self, user_id: UserId, email: &str) -> Result<String, AppError> {
        let now = Utc::now();
        let exp = now + Duration::minutes(self.cfg.ttl_minutes);
        let claims = JwtClaims {
            sub: user_id.0,
            email: email.to_string(),
            token_type: JwtTokenKind::Access,
            jti: Uuid::new_v4(),
            iat: now.timestamp(),
            exp: exp.timestamp(),
        };
        encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(self.cfg.secret.as_bytes()),
        )
        .map_err(|e| AppError::Internal(format!("jwt encode failed: {e}")))
    }

    pub fn issue_refresh_token(&self, user_id: UserId, email: &str) -> Result<String, AppError> {
        let now = Utc::now();
        let exp = now + Duration::days(self.cfg.refresh_ttl_days);
        let claims = JwtClaims {
            sub: user_id.0,
            email: email.to_string(),
            token_type: JwtTokenKind::Refresh,
            jti: Uuid::new_v4(),
            iat: now.timestamp(),
            exp: exp.timestamp(),
        };
        encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(self.cfg.refresh_secret.as_bytes()),
        )
        .map_err(|e| AppError::Internal(format!("refresh jwt encode failed: {e}")))
    }

    pub fn verify_token(&self, token: &str) -> Result<JwtClaims, AppError> {
        let claims = decode::<JwtClaims>(
            token,
            &DecodingKey::from_secret(self.cfg.secret.as_bytes()),
            &Validation::default(),
        )
        .map(|data| data.claims)
        .map_err(|e| AppError::Unauthorized(format!("invalid token: {e}")))?;

        if claims.token_type != JwtTokenKind::Access {
            return Err(AppError::Unauthorized(
                "refresh token cannot be used as an access token".into(),
            ));
        }
        Ok(claims)
    }

    pub fn verify_refresh_token(&self, token: &str) -> Result<JwtClaims, AppError> {
        let claims = decode::<JwtClaims>(
            token,
            &DecodingKey::from_secret(self.cfg.refresh_secret.as_bytes()),
            &Validation::default(),
        )
        .map(|data| data.claims)
        .map_err(|e| AppError::Unauthorized(format!("invalid refresh token: {e}")))?;

        if claims.token_type != JwtTokenKind::Refresh {
            return Err(AppError::Unauthorized(
                "access token cannot be used as a refresh token".into(),
            ));
        }
        Ok(claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_service() -> JwtService {
        JwtService::new(JwtConfig {
            secret: "test-secret".into(),
            refresh_secret: "test-secret:refresh".into(),
            ttl_minutes: 60,
            refresh_ttl_days: 30,
        })
    }

    #[test]
    fn test_jwt_issue_and_verify_roundtrip() {
        let svc = test_service();
        let uid = UserId::new();
        let token = svc.issue_token(uid, "peternak@ternakmatric.id").unwrap();
        let claims = svc.verify_token(&token).unwrap();
        assert_eq!(claims.sub, uid.0);
        assert_eq!(claims.email, "peternak@ternakmatric.id");
        assert_eq!(claims.token_type, JwtTokenKind::Access);
        assert_ne!(claims.jti, Uuid::nil());
    }

    #[test]
    fn test_refresh_token_roundtrip_and_cross_use_rejected() {
        let svc = test_service();
        let uid = UserId::new();

        let access = svc.issue_token(uid, "operator@ternakmatric.id").unwrap();
        let refresh = svc
            .issue_refresh_token(uid, "operator@ternakmatric.id")
            .unwrap();

        let refresh_claims = svc.verify_refresh_token(&refresh).unwrap();
        assert_eq!(refresh_claims.sub, uid.0);
        assert_eq!(refresh_claims.email, "operator@ternakmatric.id");
        assert_eq!(refresh_claims.token_type, JwtTokenKind::Refresh);
        assert_ne!(refresh_claims.jti, Uuid::nil());

        // Cross-use must always fail with Unauthorized
        assert!(matches!(
            svc.verify_token(&refresh),
            Err(AppError::Unauthorized(_))
        ));
        assert!(matches!(
            svc.verify_refresh_token(&access),
            Err(AppError::Unauthorized(_))
        ));
    }
}
