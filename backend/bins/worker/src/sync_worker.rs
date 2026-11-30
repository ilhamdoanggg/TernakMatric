use infra_auth::{
    AuthPrincipal, SyncApplyFuture, SyncApplyOutcome, SyncCommand, SyncDomainApplier,
};
use mod_sync::{SyncQueueProcessReport, SyncService};
use shared_kernel::{AppError, OrganizationId};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

struct WorkerSyncApplier;

impl SyncDomainApplier for WorkerSyncApplier {
    fn apply_sync_command<'a>(
        &'a self,
        conn: &'a mut PgConnection,
        auth: &'a AuthPrincipal,
        cmd: &'a SyncCommand,
        force_overwrite_version: bool,
    ) -> SyncApplyFuture<'a> {
        Box::pin(async move {
            match cmd.entity_type.as_str() {
                "farms" => mod_tenant::apply_sync(conn, auth, cmd, force_overwrite_version).await,
                "production_units" => {
                    mod_enclosure::apply_sync(conn, auth, cmd, force_overwrite_version).await
                }
                "species"
                | "species_production_profiles"
                | "growth_stages"
                | "feeding_guidelines" => {
                    mod_species::apply_sync(conn, auth, cmd, force_overwrite_version).await
                }
                "production_batches"
                | "batch_unit_assignments"
                | "stock_movements"
                | "individual_tags"
                | "growth_samples"
                | "production_outputs" => {
                    mod_production::apply_sync(conn, auth, cmd, force_overwrite_version).await
                }
                "warehouses"
                | "feed_products"
                | "feed_unit_conversions"
                | "feeding_records"
                | "inventory_transactions" => mod_feeding::apply_sync(conn, auth, cmd).await,
                "environment_readings" => mod_environment::apply_sync(conn, auth, cmd).await,
                "mortality_records"
                | "health_records"
                | "vaccination_schedules"
                | "biosecurity_logs" => {
                    mod_health::apply_sync(conn, auth, cmd, force_overwrite_version).await
                }
                "expense_categories" | "expenses" | "sales" => {
                    mod_finance::apply_sync(conn, auth, cmd).await
                }
                "population_balances"
                | "inventory_balances"
                | "inventory_transaction_lines" => Ok(SyncApplyOutcome::Rejected {
                    message: format!(
                        "projection/line entity '{}' cannot be mutated directly; submit the parent ledger command",
                        cmd.entity_type
                    ),
                }),
                other => Ok(SyncApplyOutcome::Rejected {
                    message: format!("unsupported sync entity_type '{other}'"),
                }),
            }
        })
    }
}

pub async fn run_sync_queue(pool: &PgPool) -> Result<SyncQueueProcessReport, AppError> {
    let org_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM organizations WHERE status = 'active'")
            .fetch_all(pool)
            .await
            .map_err(infra_db::map_sqlx_err)?;

    let applier = WorkerSyncApplier;
    let mut totals = SyncQueueProcessReport::default();

    for org_id in org_ids {
        let rep = SyncService::process_pending_operations_for_org(
            pool,
            OrganizationId(org_id),
            &applier,
            100,
        )
        .await?;
        totals.applied += rep.applied;
        totals.conflicts += rep.conflicts;
        totals.rejected += rep.rejected;
    }

    Ok(totals)
}
