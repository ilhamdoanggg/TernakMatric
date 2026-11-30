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

const DEV_FALLBACK_SECRET: &str = "ternakmatric-dev-secret-change-in-prod";

#[derive(Debug, Clone)]
pub struct JwtConfig {
    pub secret: String,
    pub refresh_secret: String,
    pub ttl_minutes: i64,
    pub refresh_ttl_days: i64,
}

impl JwtConfig {
    pub fn from_env() -> Result<Self, AppError> {
        let app_env = std::env::var("APP_ENV")
            .or_else(|_| std::env::var("TERNAKMATRIC_ENV"))
            .or_else(|_| std::env::var("RUST_ENV"))
            .ok();
        let jwt_secret = std::env::var("JWT_SECRET").ok();
        let refresh_secret = std::env::var("JWT_REFRESH_SECRET").ok();
        let ttl_minutes = std::env::var("JWT_TTL_MINUTES").ok();
        let refresh_ttl_days = std::env::var("JWT_REFRESH_TTL_DAYS").ok();
        Self::from_env_map(
            app_env.as_deref(),
            jwt_secret.as_deref(),
            refresh_secret.as_deref(),
            ttl_minutes.as_deref(),
            refresh_ttl_days.as_deref(),
        )
    }

    pub fn from_env_map(
        app_env: Option<&str>,
        jwt_secret: Option<&str>,
        jwt_refresh_secret: Option<&str>,
        ttl_minutes_raw: Option<&str>,
        refresh_ttl_days_raw: Option<&str>,
    ) -> Result<Self, AppError> {
        let env_normalized = app_env.map(str::trim).unwrap_or("").to_ascii_lowercase();
        let is_strict_env = !env_normalized.is_empty()
            && !matches!(
                env_normalized.as_str(),
                "dev" | "development" | "local" | "test"
            );

        let secret_trimmed = jwt_secret.map(str::trim).filter(|s| !s.is_empty());
        let secret = match secret_trimmed {
            Some(s) => {
                if is_strict_env && (s == DEV_FALLBACK_SECRET || s.len() < 32) {
                    return Err(AppError::Internal(
                        "JWT_SECRET in production/staging must be at least 32 characters and must not use the dev fallback secret".into(),
                    ));
                }
                s.to_string()
            }
            None => {
                if is_strict_env {
                    return Err(AppError::Internal(
                        "JWT_SECRET environment variable is required outside dev/local/test environments".into(),
                    ));
                }
                DEV_FALLBACK_SECRET.to_string()
            }
        };

        let refresh_trimmed = jwt_refresh_secret.map(str::trim).filter(|s| !s.is_empty());
        let refresh_secret = match refresh_trimmed {
            Some(r) => {
                if is_strict_env && (r == DEV_FALLBACK_SECRET || r.len() < 32) {
                    return Err(AppError::Internal(
                        "JWT_REFRESH_SECRET in production/staging must be at least 32 characters and must not use the dev fallback secret".into(),
                    ));
                }
                r.to_string()
            }
            None => format!("{secret}:refresh"),
        };

        let ttl_minutes = ttl_minutes_raw
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(60 * 24);
        let refresh_ttl_days = refresh_ttl_days_raw
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(30);
        Ok(Self {
            secret,
            refresh_secret,
            ttl_minutes,
            refresh_ttl_days,
        })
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

    #[test]
    fn test_jwt_config_rejects_missing_or_weak_secret_in_production() {
        assert!(JwtConfig::from_env_map(Some("dev"), None, None, None, None).is_ok());
        assert!(JwtConfig::from_env_map(None, None, None, None, None).is_ok());
        assert!(JwtConfig::from_env_map(Some("production"), None, None, None, None).is_err());
        assert!(JwtConfig::from_env_map(
            Some("production"),
            Some(DEV_FALLBACK_SECRET),
            None,
            None,
            None
        )
        .is_err());
        assert!(
            JwtConfig::from_env_map(Some("staging"), Some("too-short"), None, None, None).is_err()
        );
        let prod = JwtConfig::from_env_map(
            Some("production"),
            Some("a-very-strong-production-secret-at-least-32-chars"),
            None,
            Some("60"),
            Some("14"),
        )
        .unwrap();
        assert_eq!(prod.ttl_minutes, 60);
        assert_eq!(prod.refresh_ttl_days, 14);
    }
}
