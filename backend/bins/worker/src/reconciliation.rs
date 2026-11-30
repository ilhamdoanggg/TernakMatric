use chrono::{DateTime, NaiveDate, Utc};
use infra_db::{with_organization, AuditLogger, OutboxWriter};
use rust_decimal::Decimal;
use shared_kernel::{convert_mass_to_kg, OrganizationId};
use sqlx::{PgConnection, PgPool};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

#[derive(Debug, Default, Clone, Copy)]
pub struct ReconciliationReport {
    pub population_repaired: usize,
    pub population_negative_anomalies: usize,
    pub inventory_repaired: usize,
    pub inventory_negative_anomalies: usize,
}

#[derive(sqlx::FromRow)]
struct PopulationCheckRow {
    batch_id: Uuid,
    batch_code: String,
    ledger_qty: i64,
    balance_qty: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct InventoryLineLedgerRow {
    warehouse_id: Uuid,
    destination_warehouse_id: Option<Uuid>,
    feed_product_id: Uuid,
    lot_code: String,
    transaction_type: String,
    direction: String,
    quantity: Decimal,
    unit: String,
}

type InvBalanceKey = (Uuid, Uuid, String);

pub async fn run_ledger_reconciliation(pool: &PgPool) -> Result<ReconciliationReport, sqlx::Error> {
    let org_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM organizations WHERE status = 'active'")
            .fetch_all(pool)
            .await?;

    let mut total = ReconciliationReport::default();
    let today_utc = Utc::now().date_naive();

    for org_id in org_ids {
        let mut tx = pool.begin().await?;
        let org = OrganizationId(org_id);
        with_organization(&mut *tx, org).await?;

        reconcile_population_balances(&mut tx, org, today_utc, &mut total).await?;
        reconcile_inventory_balances(&mut tx, org, today_utc, &mut total).await?;

        tx.commit().await?;
    }

    Ok(total)
}

async fn reconcile_population_balances(
    conn: &mut PgConnection,
    org: OrganizationId,
    today_utc: NaiveDate,
    report: &mut ReconciliationReport,
) -> Result<(), sqlx::Error> {
    let rows: Vec<PopulationCheckRow> = sqlx::query_as(
        r#"
        SELECT b.id AS batch_id,
               b.batch_code,
               COALESCE((
                   SELECT SUM(
                       CASE WHEN sm.movement_type NOT IN ('egg_collection', 'milk_collection')
                            THEN sm.quantity_delta ELSE 0 END
                   )
                   FROM stock_movements sm
                   WHERE sm.organization_id = b.organization_id AND sm.batch_id = b.id
               ), 0)::bigint AS ledger_qty,
               pb.quantity AS balance_qty
        FROM production_batches b
        LEFT JOIN population_balances pb
          ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
        WHERE b.organization_id = $1
          AND (
              EXISTS (
                  SELECT 1 FROM stock_movements sm
                  WHERE sm.organization_id = b.organization_id AND sm.batch_id = b.id
              )
              OR pb.batch_id IS NOT NULL
          )
        "#,
    )
    .bind(org.0)
    .fetch_all(&mut *conn)
    .await?;

    for row in rows {
        if row.balance_qty.map(i64::from) == Some(row.ledger_qty) {
            continue;
        }

        // Lock existing projection row before repairing so concurrent writers serialize safely.
        let locked_bal: Option<i32> = sqlx::query_scalar(
            r#"
            SELECT quantity FROM population_balances
            WHERE organization_id = $1 AND batch_id = $2
            FOR UPDATE
            "#,
        )
        .bind(org.0)
        .bind(row.batch_id)
        .fetch_optional(&mut *conn)
        .await?;

        let exact_ledger: i64 = sqlx::query_scalar(
            r#"
            SELECT COALESCE(SUM(
                CASE WHEN movement_type NOT IN ('egg_collection', 'milk_collection')
                     THEN quantity_delta ELSE 0 END
            ), 0)::bigint
            FROM stock_movements
            WHERE organization_id = $1 AND batch_id = $2
            "#,
        )
        .bind(org.0)
        .bind(row.batch_id)
        .fetch_one(&mut *conn)
        .await?;

        if locked_bal.map(i64::from) == Some(exact_ledger) {
            continue;
        }

        if let Ok(repaired_qty) = i32::try_from(exact_ledger) {
            if repaired_qty >= 0 {
                sqlx::query(
                    r#"
                    INSERT INTO population_balances (organization_id, batch_id, quantity)
                    VALUES ($1, $2, $3)
                    ON CONFLICT (organization_id, batch_id)
                    DO UPDATE SET quantity = EXCLUDED.quantity,
                                  version = population_balances.version + 1
                    "#,
                )
                .bind(org.0)
                .bind(row.batch_id)
                .bind(repaired_qty)
                .execute(&mut *conn)
                .await?;

                AuditLogger::record(
                    conn,
                    org,
                    None,
                    "reconciliation.population_repaired",
                    "population_balances",
                    Some(row.batch_id),
                    Some(serde_json::json!({ "quantity": locked_bal })),
                    Some(serde_json::json!({ "quantity": repaired_qty, "batch_code": row.batch_code })),
                )
                .await
                .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;

                OutboxWriter::append_dedup(
                    conn,
                    org,
                    "population_balances",
                    row.batch_id,
                    "alert.reconciliation_population_repaired",
                    serde_json::json!({
                        "batch_id": row.batch_id,
                        "batch_code": row.batch_code,
                        "previous_balance": locked_bal,
                        "authoritative_ledger": repaired_qty,
                        "severity": "warning",
                    }),
                    &format!(
                        "recon:pop:repair:{}:{}:{}:{today_utc}",
                        row.batch_id,
                        locked_bal.unwrap_or(-1),
                        repaired_qty
                    ),
                )
                .await
                .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;

                report.population_repaired += 1;
                continue;
            }
        }

        tracing::error!(
            organization_id = %org.0,
            batch_id = %row.batch_id,
            ledger_qty = exact_ledger,
            balance_qty = ?locked_bal,
            "population ledger sum is out of valid range and cannot auto-repair"
        );
        OutboxWriter::append_dedup(
            conn,
            org,
            "population_balances",
            row.batch_id,
            "alert.reconciliation_population_mismatch",
            serde_json::json!({
                "batch_id": row.batch_id,
                "batch_code": row.batch_code,
                "previous_balance": locked_bal,
                "authoritative_ledger": exact_ledger,
                "severity": "critical",
            }),
            &format!(
                "recon:pop:anom:{}:{}:{today_utc}",
                row.batch_id, exact_ledger
            ),
        )
        .await
        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
        report.population_negative_anomalies += 1;
    }

    Ok(())
}

async fn reconcile_inventory_balances(
    conn: &mut PgConnection,
    org: OrganizationId,
    today_utc: NaiveDate,
    report: &mut ReconciliationReport,
) -> Result<(), sqlx::Error> {
    let conv_rows: Vec<(Uuid, String, Decimal)> = sqlx::query_as(
        r#"
        SELECT feed_product_id, from_unit, factor
        FROM feed_unit_conversions
        WHERE organization_id = $1 AND to_unit = 'kg'
        "#,
    )
    .bind(org.0)
    .fetch_all(&mut *conn)
    .await?;
    let mut conv_map: HashMap<(Uuid, String), Decimal> = HashMap::new();
    for (fp_id, unit, factor) in conv_rows {
        conv_map.insert((fp_id, unit.to_ascii_lowercase()), factor);
    }

    let lines: Vec<InventoryLineLedgerRow> = sqlx::query_as(
        r#"
        SELECT it.warehouse_id,
               itl.destination_warehouse_id,
               itl.feed_product_id,
               COALESCE(itl.lot_code, 'DEFAULT') AS lot_code,
               it.transaction_type,
               itl.direction,
               itl.quantity,
               itl.unit
        FROM inventory_transaction_lines itl
        JOIN inventory_transactions it
          ON it.id = itl.transaction_id
         AND it.organization_id = itl.organization_id
        WHERE it.organization_id = $1
          AND it.status = 'posted'
        "#,
    )
    .bind(org.0)
    .fetch_all(&mut *conn)
    .await?;

    let mut expected_by_key: BTreeMap<InvBalanceKey, Decimal> = BTreeMap::new();
    for line in lines {
        let factor = conv_map
            .get(&(line.feed_product_id, line.unit.to_ascii_lowercase()))
            .copied();
        let Ok(qty_kg) = convert_mass_to_kg(line.quantity, &line.unit, factor) else {
            tracing::warn!(
                organization_id = %org.0,
                feed_product_id = %line.feed_product_id,
                unit = %line.unit,
                "skipping inventory line reconciliation due to missing kg conversion"
            );
            continue;
        };
        match line.transaction_type.as_str() {
            "receipt" | "return" => {
                *expected_by_key
                    .entry((line.warehouse_id, line.feed_product_id, line.lot_code))
                    .or_insert(Decimal::ZERO) += qty_kg;
            }
            "issue" => {
                *expected_by_key
                    .entry((line.warehouse_id, line.feed_product_id, line.lot_code))
                    .or_insert(Decimal::ZERO) -= qty_kg;
            }
            "adjustment" => {
                let delta = if line.direction == "out" {
                    -qty_kg
                } else {
                    qty_kg
                };
                *expected_by_key
                    .entry((line.warehouse_id, line.feed_product_id, line.lot_code))
                    .or_insert(Decimal::ZERO) += delta;
            }
            "transfer" => {
                *expected_by_key
                    .entry((
                        line.warehouse_id,
                        line.feed_product_id,
                        line.lot_code.clone(),
                    ))
                    .or_insert(Decimal::ZERO) -= qty_kg;
                if let Some(dest_wh) = line.destination_warehouse_id {
                    *expected_by_key
                        .entry((dest_wh, line.feed_product_id, line.lot_code))
                        .or_insert(Decimal::ZERO) += qty_kg;
                }
            }
            _ => continue,
        };
    }

    let balances: Vec<(Uuid, Uuid, String, Decimal)> = sqlx::query_as(
        r#"
        SELECT warehouse_id, feed_product_id, lot_code, quantity
        FROM inventory_balances
        WHERE organization_id = $1
        FOR UPDATE
        "#,
    )
    .bind(org.0)
    .fetch_all(&mut *conn)
    .await?;

    let mut existing_by_key: HashMap<InvBalanceKey, Decimal> = HashMap::new();
    for (wh_id, fp_id, lot, qty) in balances {
        existing_by_key.insert((wh_id, fp_id, lot.clone()), qty);
        expected_by_key
            .entry((wh_id, fp_id, lot))
            .or_insert(Decimal::ZERO);
    }

    for ((wh_id, fp_id, lot), ledger_raw) in expected_by_key {
        let ledger_qty = ledger_raw.round_dp(3);
        let projected_opt = existing_by_key.get(&(wh_id, fp_id, lot.clone())).copied();
        let projected = projected_opt.unwrap_or(Decimal::ZERO).round_dp(3);

        if projected_opt.is_some() && projected == ledger_qty {
            continue;
        }
        if projected_opt.is_none() && ledger_qty == Decimal::ZERO {
            continue;
        }

        if ledger_qty >= Decimal::ZERO {
            sqlx::query(
                r#"
                INSERT INTO inventory_balances (organization_id, warehouse_id, feed_product_id, lot_code, quantity)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT (organization_id, warehouse_id, feed_product_id, lot_code)
                DO UPDATE SET quantity = EXCLUDED.quantity,
                              version = inventory_balances.version + 1
                "#,
            )
            .bind(org.0)
            .bind(wh_id)
            .bind(fp_id)
            .bind(&lot)
            .bind(ledger_qty)
            .execute(&mut *conn)
            .await?;

            AuditLogger::record(
                conn,
                org,
                None,
                "reconciliation.inventory_repaired",
                "inventory_balances",
                Some(fp_id),
                Some(serde_json::json!({
                    "warehouse_id": wh_id,
                    "lot_code": lot,
                    "quantity": projected_opt,
                })),
                Some(serde_json::json!({
                    "warehouse_id": wh_id,
                    "lot_code": lot,
                    "quantity": ledger_qty,
                })),
            )
            .await
            .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;

            OutboxWriter::append_dedup(
                conn,
                org,
                "inventory_balances",
                fp_id,
                "alert.reconciliation_inventory_repaired",
                serde_json::json!({
                    "warehouse_id": wh_id,
                    "feed_product_id": fp_id,
                    "lot_code": lot,
                    "previous_balance": projected_opt,
                    "authoritative_ledger": ledger_qty,
                    "severity": "warning",
                }),
                &format!("recon:inv:repair:{wh_id}:{fp_id}:{lot}:{ledger_qty}:{today_utc}"),
            )
            .await
            .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;

            report.inventory_repaired += 1;
        } else {
            tracing::error!(
                organization_id = %org.0,
                warehouse_id = %wh_id,
                feed_product_id = %fp_id,
                lot_code = %lot,
                ledger_qty = %ledger_qty,
                "inventory ledger sum is negative and cannot auto-repair"
            );
            OutboxWriter::append_dedup(
                conn,
                org,
                "inventory_balances",
                fp_id,
                "alert.reconciliation_inventory_mismatch",
                serde_json::json!({
                    "warehouse_id": wh_id,
                    "feed_product_id": fp_id,
                    "lot_code": lot,
                    "previous_balance": projected_opt,
                    "authoritative_ledger": ledger_qty,
                    "severity": "critical",
                }),
                &format!("recon:inv:anom:{wh_id}:{fp_id}:{lot}:{ledger_qty}:{today_utc}"),
            )
            .await
            .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
            report.inventory_negative_anomalies += 1;
        }
    }

    Ok(())
}

#[allow(dead_code)]
fn _timestamp_helper(_dt: DateTime<Utc>) {}
