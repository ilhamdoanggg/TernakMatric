use crate::pool::map_sqlx_err;
use serde_json::Value;
use shared_kernel::{AppError, OrganizationId};
use sqlx::PgConnection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaResource {
    Users,
    Farms,
    ProductionUnits,
}

impl QuotaResource {
    fn json_key(self) -> &'static str {
        match self {
            Self::Users => "users",
            Self::Farms => "farms",
            Self::ProductionUnits => "production_units",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Users => "active/invited users",
            Self::Farms => "active farms",
            Self::ProductionUnits => "active enclosures",
        }
    }
}

async fn resolve_org_plan_json(
    conn: &mut PgConnection,
    org_id: OrganizationId,
) -> Result<Option<(Value, Value)>, AppError> {
    let sub_plan: Option<(Value, Value)> = sqlx::query_as(
        r#"
        SELECT p.limits, p.features
        FROM subscriptions s
        JOIN plans p ON p.id = s.plan_id
        WHERE s.organization_id = $1
          AND s.status IN ('active', 'trialing')
          AND (s.ends_at IS NULL OR s.ends_at > now())
        ORDER BY s.starts_at DESC, s.created_at DESC
        LIMIT 1
        "#,
    )
    .bind(org_id.0)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    if sub_plan.is_some() {
        return Ok(sub_plan);
    }

    let free_fallback: Option<(Value, Value)> = sqlx::query_as(
        r#"
        SELECT limits, features
        FROM plans
        WHERE code = 'FREE' AND is_active = true
        LIMIT 1
        "#,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    Ok(free_fallback)
}

/// Checks whether adding 1 more unit of `resource` stays within the organization's subscription quota.
/// Serializes concurrent checks via `FOR UPDATE` on the parent organization row.
pub async fn enforce_org_quota(
    conn: &mut PgConnection,
    org_id: OrganizationId,
    resource: QuotaResource,
) -> Result<(), AppError> {
    let org_status: Option<String> =
        sqlx::query_scalar("SELECT status FROM organizations WHERE id = $1 FOR UPDATE")
            .bind(org_id.0)
            .fetch_optional(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

    if let Some(status) = org_status {
        if status != "active" {
            return Err(AppError::Forbidden(format!(
                "organization status is '{status}'; new resources cannot be created"
            )));
        }
    }

    let Some((limits, _features)) = resolve_org_plan_json(conn, org_id).await? else {
        return Ok(());
    };

    let Some(max_allowed) = limits.get(resource.json_key()).and_then(|v| v.as_i64()) else {
        return Ok(());
    };

    if max_allowed <= 0 {
        return Err(AppError::Forbidden(format!(
            "current subscription plan does not permit creating {}",
            resource.label()
        )));
    }

    let current_count: i64 = match resource {
        QuotaResource::Users => {
            sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM organization_members WHERE organization_id = $1 AND status IN ('active', 'invited')",
            )
            .bind(org_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?
        }
        QuotaResource::Farms => {
            sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM farms WHERE organization_id = $1 AND status = 'active'",
            )
            .bind(org_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?
        }
        QuotaResource::ProductionUnits => {
            sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM production_units WHERE organization_id = $1 AND status <> 'inactive'",
            )
            .bind(org_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?
        }
    };

    if current_count >= max_allowed {
        return Err(AppError::Forbidden(format!(
            "subscription quota exceeded for {} ({current_count}/{max_allowed}); upgrade plan to add more",
            resource.label()
        )));
    }

    Ok(())
}

/// Checks whether a boolean plan feature (e.g. `"iot"`) is enabled on the organization's active plan.
pub async fn enforce_org_feature(
    conn: &mut PgConnection,
    org_id: OrganizationId,
    feature_key: &str,
) -> Result<(), AppError> {
    let Some((_limits, features)) = resolve_org_plan_json(conn, org_id).await? else {
        return Ok(());
    };

    if features.get(feature_key).and_then(|v| v.as_bool()) == Some(false) {
        return Err(AppError::Forbidden(format!(
            "plan feature '{feature_key}' is disabled on current subscription; upgrade plan to enable"
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quota_resource_keys_match_seed_catalog() {
        assert_eq!(QuotaResource::Users.json_key(), "users");
        assert_eq!(QuotaResource::Farms.json_key(), "farms");
        assert_eq!(
            QuotaResource::ProductionUnits.json_key(),
            "production_units"
        );
    }
}
